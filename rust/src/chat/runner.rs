//! Runs one chat turn on the installed `claude` / `codex` CLI (the user's subscription, no API keys) — C# `ChatRunner`
//! and `CliLocator`. The question goes through stdin (UTF-8, no BOM), never argv; cwd = `chat-workspace`; hooks are
//! off, so the island's own chat never shows up as an agent. The CLI runs in a job object: Stop and the idle timeout
//! kill the whole tree. Blocking: call `run` from a worker thread.

use super::{parsers, provider_name, ChatEvent, ChatProvider};
use crate::app::log;
use crate::app::paths::AppPaths;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::TerminateProcess;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Finds installed CLIs (`connections::search_dirs`).
#[derive(Clone, Debug)]
pub struct CliLocator {
    dirs: Vec<PathBuf>,
}

impl CliLocator {
    /// Searches only `dirs` (tests).
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self { dirs }
    }

    /// The folders the settings window searches (`connections::search_dirs`): a CLI it calls «Найден» is one the chat runs.
    pub fn default_dirs() -> Vec<PathBuf> {
        crate::agents::connections::search_dirs()
    }

    /// Full path of `name.exe` in any search dir, else `name.cmd`; None if not installed. Probes the disk each call.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        ["exe", "cmd"].iter().flat_map(|ext| self.dirs.iter().map(move |d| d.join(format!("{name}.{ext}")))).find(|p| p.is_file())
    }
}

/// A hidden start of `path`. A `.cmd` goes through `cmd.exe /d /s /c` with every argument quoted; arguments are ours
/// (never user text — that goes through stdin), and ones cmd.exe would reinterpret even inside quotes (`"`, `%`, line
/// breaks) are refused.
pub fn command(path: &Path, args: &[String]) -> Result<Command, String> {
    let p = path.to_string_lossy();
    let lower = p.to_lowercase();
    if !lower.ends_with(".cmd") && !lower.ends_with(".bat") {
        let mut c = Command::new(path);
        c.args(args).creation_flags(CREATE_NO_WINDOW);
        return Ok(c);
    }
    let quote = |a: &str| {
        if a.contains(['"', '%', '\r', '\n']) {
            Err(format!("argument can't pass through cmd.exe safely: {a}"))
        } else {
            Ok(format!("\"{a}\""))
        }
    };
    let mut line = format!("/d /s /c \"{}", quote(&p)?);
    for a in args {
        line.push(' ');
        line.push_str(&quote(a)?);
    }
    line.push('"');
    let cmd = std::env::var("ComSpec")
        .ok()
        .filter(|c| c.to_lowercase().ends_with("cmd.exe"))
        .unwrap_or_else(|| format!("{}\\System32\\cmd.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())));
    let mut c = Command::new(cmd);
    c.raw_arg(line).creation_flags(CREATE_NO_WINDOW);
    Ok(c)
}

pub fn install_hint(p: ChatProvider) -> &'static str {
    match p {
        ChatProvider::Claude => "Claude Code не установлен. Установите: npm i -g @anthropic-ai/claude-code — и войдите командой «claude».",
        ChatProvider::Codex => "Codex не установлен. Установите: npm i -g @openai/codex — и войдите командой «codex login».",
    }
}

fn exe_name(p: ChatProvider) -> &'static str {
    match p {
        ChatProvider::Claude => "claude",
        ChatProvider::Codex => "codex",
    }
}

pub struct Runner {
    cli: CliLocator,
    workspace: PathBuf,
    local_dir: PathBuf,
    /// No stdout/stderr output for this long → kill the tree, `Failed("Нет ответа 5 минут")`.
    pub idle_timeout: Duration,
}

/// The CLI's process tree: a job object (kill-on-close), or the bare process if the job could not be made.
struct Tree {
    job: Option<HANDLE>,
    process: HANDLE,
}

// SAFETY: plain kernel handles; the process handle outlives every use (the `Child` is dropped after the watchdog joins).
unsafe impl Send for Tree {}
unsafe impl Sync for Tree {}

impl Tree {
    fn new(child: &Child) -> Self {
        let process = HANDLE(child.as_raw_handle());
        // ponytail: a grandchild started before the assignment escapes the job; CREATE_SUSPENDED if that ever shows up.
        let job = unsafe {
            CreateJobObjectW(None, None).ok().filter(|&job| {
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of_val(&info) as u32).is_ok()
                    && AssignProcessToJobObject(job, process).is_ok();
                if !ok {
                    log::warn("chat: no job object — Stop kills only the CLI itself");
                    _ = CloseHandle(job);
                }
                ok
            })
        };
        Self { job, process }
    }

    fn kill(&self) {
        unsafe {
            match self.job {
                Some(job) => _ = TerminateJobObject(job, 1),
                None => _ = TerminateProcess(self.process, 1),
            }
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(job) = self.job {
            unsafe { _ = CloseHandle(job) }; // kill-on-close: whatever the CLI left behind goes too
        }
    }
}

fn wait_exit(child: &mut Child, timeout: Duration) -> Option<i32> {
    let until = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(-1)),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(30)),
            _ => return None,
        }
    }
}

fn lossy_lines(r: impl Read) -> impl Iterator<Item = String> {
    let mut r = BufReader::new(r);
    std::iter::from_fn(move || {
        let mut buf = Vec::new();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string()),
        }
    })
}

impl Runner {
    pub fn new(cli: CliLocator, paths: &AppPaths) -> Self {
        Self { cli, workspace: paths.chat_workspace.clone(), local_dir: paths.local_dir.clone(), idle_timeout: Duration::from_secs(300) }
    }

    pub fn is_available(&self, p: ChatProvider) -> bool {
        self.cli.find(exe_name(p)).is_some()
    }

    // ponytail: --strict-mcp-config + --disable-slash-commands keep the user's MCP servers and skills out of a chat
    // question (measured in C#: ~435k cache tokens for «да» with them); drop them only if the chat needs those again.
    fn args(&self, p: ChatProvider, resume: Option<&str>) -> std::io::Result<Vec<String>> {
        let ws = self.workspace.to_string_lossy().to_string();
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Ok(match (p, resume) {
            (ChatProvider::Claude, _) => {
                let settings = self.local_dir.join("chat-settings.json");
                std::fs::create_dir_all(&self.local_dir)?;
                std::fs::write(&settings, r#"{"disableAllHooks":true}"#)?;
                let mut a = v(&["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--tools", "", "--strict-mcp-config", "--disable-slash-commands", "--settings"]);
                a.push(settings.to_string_lossy().into());
                if let Some(r) = resume {
                    a.extend(v(&["--resume", r]));
                }
                a
            }
            // `exec resume` rejects -s/-C (codex 0.160.0): the sandbox goes through -c, the cwd through the working dir.
            (ChatProvider::Codex, None) => v(&["exec", "--json", "--skip-git-repo-check", "-s", "read-only", "--disable", "hooks", "-C", &ws, "-"]),
            (ChatProvider::Codex, Some(r)) => v(&["exec", "resume", r, "--json", "--skip-git-repo-check", "--disable", "hooks", "-c", "sandbox_mode=read-only", "-"]),
        })
    }

    fn start(&self, exe: &Path, p: ChatProvider, resume: Option<&str>) -> Result<Child, String> {
        std::fs::create_dir_all(&self.workspace).map_err(|e| e.to_string())?;
        let mut c = command(exe, &self.args(p, resume).map_err(|e| e.to_string())?)?;
        c.current_dir(&self.workspace).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c.spawn().map_err(|e| e.to_string())
    }

    /// One turn; `on_event` is called on this thread. `cancel` set → the tree is killed and nothing more is reported.
    pub fn run(&self, p: ChatProvider, prompt: &str, resume: Option<&str>, cancel: &AtomicBool, on_event: &mut dyn FnMut(ChatEvent)) {
        let (name, display) = (exe_name(p), provider_name(p));
        let Some(exe) = self.cli.find(name) else { return on_event(ChatEvent::Failed(install_hint(p).into())) };
        let mut child = match self.start(&exe, p, resume) {
            Ok(c) => c,
            Err(e) => {
                log::error(format!("chat: start {name}: {e}"));
                return on_event(ChatEvent::Failed(format!("Не удалось запустить {display}: {e}")));
            }
        };
        let tree = Tree::new(&child);
        let started = Instant::now();
        let last = Arc::new(Mutex::new(Instant::now()));
        let touch = |last: &Mutex<Instant>| *last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        let (timed_out, done) = (AtomicBool::new(false), AtomicBool::new(false));
        let mut finished = false;
        let mut last_err = None;

        std::thread::scope(|scope| {
            if let Some(mut stdin) = child.stdin.take() {
                let prompt = prompt.to_string();
                // the CLI may exit before reading the question; its exit code / stderr tell the user why
                std::thread::spawn(move || _ = stdin.write_all(prompt.as_bytes()));
            }
            let (err_tx, err_rx) = mpsc::channel();
            if let Some(stderr) = child.stderr.take() {
                let last = last.clone();
                // detached: an orphan may hold stderr open
                std::thread::spawn(move || {
                    let mut last_line = None;
                    for l in lossy_lines(stderr) {
                        touch(&last);
                        if !l.trim().is_empty() {
                            last_line = Some(l.trim().to_string());
                        }
                    }
                    _ = err_tx.send(last_line);
                });
            }
            scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(50));
                    let idle = last.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= self.idle_timeout;
                    if cancel.load(Ordering::Acquire) || idle {
                        timed_out.store(idle && !cancel.load(Ordering::Acquire), Ordering::Release);
                        tree.kill();
                        break;
                    }
                }
            });

            if let Some(stdout) = child.stdout.take() {
                for line in lossy_lines(stdout) {
                    touch(&last);
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let events = if p == ChatProvider::Claude { parsers::claude(&line) } else { parsers::codex(&line) };
                    for e in events {
                        let end = matches!(e, ChatEvent::Completed(_) | ChatEvent::Failed(_));
                        on_event(e);
                        if end {
                            finished = true;
                            break;
                        }
                    }
                    if finished {
                        break;
                    }
                }
            }
            // the answer is in: give the CLI a moment to exit on its own, then clean up whatever is left
            if wait_exit(&mut child, Duration::from_secs(if finished { 5 } else { 2 })).is_none() {
                tree.kill();
            }
            done.store(true, Ordering::Release);
            last_err = err_rx.recv_timeout(Duration::from_secs(2)).ok().flatten();
        });

        let code = wait_exit(&mut child, Duration::from_secs(5));
        let cancelled = cancel.load(Ordering::Acquire);
        let timed_out = timed_out.load(Ordering::Acquire);
        let outcome = if finished {
            "answered"
        } else if cancelled {
            "stopped"
        } else if timed_out {
            "timed out"
        } else {
            "no result"
        };
        log::info(format!("chat: {name} resume={} exit={} {outcome} in {} ms", resume.is_some(), code.map_or("?".into(), |c| c.to_string()), started.elapsed().as_millis()));
        drop(tree);
        if finished || cancelled {
            return;
        }
        on_event(if timed_out {
            ChatEvent::Failed("Нет ответа 5 минут".into())
        } else if let Some(c) = code.filter(|&c| c != 0) {
            ChatEvent::Failed(match last_err {
                Some(err) => format!("{display} завершился с ошибкой: {err}"),
                None => format!("{display} завершился с ошибкой (код {c})."),
            })
        } else {
            ChatEvent::Completed(None)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("di-chat-{tag}-{}", std::process::id()));
        _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn args(c: &Command) -> Vec<String> {
        c.get_args().map(|a| a.to_string_lossy().into()).collect()
    }

    #[test]
    fn prefers_exe_over_cmd_and_returns_none_when_missing() {
        let (a, b) = (temp("loc-a"), temp("loc-b"));
        fs::write(a.join("tool.cmd"), "@echo off").unwrap();
        fs::write(b.join("tool.exe"), "").unwrap();
        fs::write(a.join("only.cmd"), "@echo off").unwrap();
        let cli = CliLocator::new(vec![a.clone(), b.clone()]);
        assert_eq!(cli.find("tool"), Some(b.join("tool.exe")));
        assert_eq!(cli.find("only"), Some(a.join("only.cmd")));
        assert_eq!(cli.find("absent"), None);
    }

    #[test]
    fn default_search_covers_path_and_the_npm_folder() {
        let dirs = CliLocator::default_dirs();
        let has = |want: &Path| dirs.iter().any(|d| d.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(&want.to_string_lossy()));
        assert!(has(&Path::new(&std::env::var("APPDATA").unwrap()).join("npm")));
        assert!(has(&Path::new(&std::env::var("SystemRoot").unwrap()).join("system32")));
    }

    #[test]
    fn chat_searches_the_folders_settings_search() {
        assert!(CliLocator::default_dirs() == crate::agents::connections::search_dirs(), "the chat and the settings search different folders");
        let f = Fake::new("home-bin");
        let home = f.root.join("home");
        fs::create_dir_all(home.join(".local").join("bin")).unwrap();
        fs::write(home.join(".local").join("bin").join("claude.exe"), "").unwrap();
        let env = |name: &str| match name {
            "USERPROFILE" => Some(home.to_string_lossy().into_owned()),
            "PATH" => Some(format!("bin;.;{}", f.root.join("bin").display())),
            _ => None,
        };
        let dirs = crate::agents::connections::search_dirs_with(env);
        assert!(dirs.iter().all(|d| d.is_absolute()), "a relative PATH entry searches the current folder: {dirs:?}");
        let r = Runner::new(CliLocator::new(dirs), &f.paths);
        assert!(r.is_available(ChatProvider::Claude), "claude.exe in <USERPROFILE>\\.local\\bin");
        assert!(!r.is_available(ChatProvider::Codex));
    }

    #[test]
    fn cmd_runs_through_cmd_exe_with_every_argument_quoted() {
        let c = command(Path::new(r"C:\npm\claude.cmd"), &["-p".into(), "--tools".into(), "".into(), r"C:\a b\s.json".into()]).unwrap();
        assert!(c.get_program().to_string_lossy().to_lowercase().ends_with("cmd.exe"));
        assert_eq!(args(&c), [r#"/d /s /c ""C:\npm\claude.cmd" "-p" "--tools" "" "C:\a b\s.json"""#]);
    }

    #[test]
    fn exe_runs_directly_with_an_argument_list() {
        let c = command(Path::new(r"C:\bin\claude.exe"), &["-p".into(), "".into()]).unwrap();
        assert_eq!(c.get_program(), r"C:\bin\claude.exe");
        assert_eq!(args(&c), ["-p", ""]);
    }

    #[test]
    fn cmd_refuses_arguments_cmd_exe_would_reinterpret() {
        for a in ["say \"hi\"", "%PATH%", "a\nb"] {
            assert!(command(Path::new(r"C:\npm\claude.cmd"), &[a.into()]).is_err(), "{a}");
        }
    }

    /// A runner over fake `claude.cmd` / `codex.cmd` in `<root>\bin`.
    struct Fake {
        root: PathBuf,
        paths: AppPaths,
    }

    impl Fake {
        fn new(tag: &str) -> Self {
            let root = temp(tag);
            fs::create_dir_all(root.join("bin")).unwrap();
            let data = root.join("data");
            let paths = AppPaths::new(Some(&data), Some(&data.join("claude.json")), Some(&data.join("codex")));
            Self { root, paths }
        }

        fn bin(&self, f: &str) -> PathBuf {
            self.root.join("bin").join(f)
        }

        fn script(&self, name: &str, lines: &[&str]) {
            fs::write(self.bin(&format!("{name}.cmd")), format!("@echo off\r\n{}\r\n", lines.join("\r\n"))).unwrap();
        }

        fn runner(&self) -> Runner {
            Runner::new(CliLocator::new(vec![self.root.join("bin")]), &self.paths)
        }

        fn run(&self, r: &Runner, p: ChatProvider, prompt: &str, resume: Option<&str>, cancel: &AtomicBool) -> Vec<ChatEvent> {
            let mut events = Vec::new();
            r.run(p, prompt, resume, cancel, &mut |e| events.push(e));
            events
        }

        fn read(&self, f: &str) -> String {
            fs::read_to_string(self.bin(f)).unwrap()
        }
    }

    const RECORD: &str = r#"findstr "^" > "%~dp0stdin.txt""#;
    const RECORD_ARGS: &str = r#"echo %*> "%~dp0args.txt""#;
    const RECORD_CWD: &str = r#"cd > "%~dp0cwd.txt""#;

    #[test]
    fn question_goes_through_stdin_unchanged_and_is_never_executed() {
        let f = Fake::new("stdin");
        let marker = f.bin("pwned.txt");
        let prompt = format!("Скажи \"да\" & echo pwned > \"{}\" | more ^ %PATH% !x! <тест>", marker.display());
        f.script(
            "claude",
            &[RECORD, RECORD_ARGS, RECORD_CWD, r#"echo {"type":"system","subtype":"init","session_id":"S1"}"#, r#"echo {"type":"result","subtype":"success","is_error":false,"result":"ok"}"#],
        );
        let e = f.run(&f.runner(), ChatProvider::Claude, &prompt, None, &AtomicBool::new(false));
        assert_eq!(e, [ChatEvent::SessionStarted("S1".into()), ChatEvent::Completed(Some("ok".into()))]);
        assert_eq!(f.read("stdin.txt").trim_end_matches(['\r', '\n']), prompt);
        assert!(!marker.exists());
        let a = f.read("args.txt");
        assert!(!a.contains("Скажи") && !a.contains("--resume"), "{a}");
        assert_eq!(f.read("cwd.txt").trim(), f.paths.chat_workspace.to_string_lossy());
    }

    #[test]
    fn claude_runs_with_stream_json_no_tools_no_hooks_and_resumes_by_id() {
        let f = Fake::new("claude-args");
        f.script("claude", &[RECORD_ARGS, r#"echo {"type":"result","is_error":false,"result":"ok"}"#]);
        f.run(&f.runner(), ChatProvider::Claude, "q", Some("S1"), &AtomicBool::new(false));
        let a = f.read("args.txt");
        let settings = f.paths.local_dir.join("chat-settings.json");
        assert!(a.contains(r#""-p" "--output-format" "stream-json" "--verbose" "--include-partial-messages" "--tools" """#), "{a}");
        assert!(a.contains(&format!("\"--settings\" \"{}\"", settings.display())), "{a}");
        assert!(a.contains(r#""--resume" "S1""#), "{a}");
        assert!(fs::read_to_string(settings).unwrap().replace(' ', "").contains(r#""disableAllHooks":true"#));
    }

    #[test]
    fn codex_runs_exec_json_read_only_and_resumes_by_thread_id() {
        let f = Fake::new("codex-args");
        f.script(
            "codex",
            &[
                RECORD_ARGS,
                RECORD,
                r#"echo {"type":"thread.started","thread_id":"T1"}"#,
                r#"echo {"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"ok"}}"#,
                r#"echo {"type":"turn.completed"}"#,
            ],
        );
        let r = f.runner();
        let e = f.run(&r, ChatProvider::Codex, "вопрос", None, &AtomicBool::new(false));
        assert_eq!(e, [ChatEvent::SessionStarted("T1".into()), ChatEvent::TextReplace("ok".into()), ChatEvent::Completed(None)]);
        let ws = f.paths.chat_workspace.display();
        assert_eq!(f.read("args.txt").trim(), format!(r#""exec" "--json" "--skip-git-repo-check" "-s" "read-only" "--disable" "hooks" "-C" "{ws}" "-""#));
        assert_eq!(f.read("stdin.txt").trim_end_matches(['\r', '\n']), "вопрос");

        f.run(&r, ChatProvider::Codex, "ещё", Some("T1"), &AtomicBool::new(false));
        let a = f.read("args.txt");
        let a = a.trim();
        assert!(a.starts_with(r#""exec" "resume" "T1" "--json" "--skip-git-repo-check""#), "{a}");
        assert!(a.contains(r#""sandbox_mode=read-only""#) && a.ends_with(r#""-""#), "{a}");
    }

    #[test]
    fn nonzero_exit_without_a_result_fails_with_the_last_stderr_line() {
        let f = Fake::new("stderr");
        f.script("claude", &["echo first line 1>&2", "echo Error: boom 1>&2", "exit /b 3"]);
        let e = f.run(&f.runner(), ChatProvider::Claude, "q", None, &AtomicBool::new(false));
        let [ChatEvent::Failed(m)] = e.as_slice() else { panic!("{e:?}") };
        assert!(m.contains("Error: boom") && !m.contains("first line"), "{m}");
    }

    #[test]
    fn missing_cli_is_unavailable_and_fails_with_an_install_hint() {
        for (p, hint, name) in [(ChatProvider::Claude, "npm i -g @anthropic-ai/claude-code", "claude"), (ChatProvider::Codex, "npm i -g @openai/codex", "codex")] {
            let f = Fake::new(&format!("missing-{name}"));
            let r = f.runner();
            assert!(!r.is_available(p));
            let e = f.run(&r, p, "q", None, &AtomicBool::new(false));
            assert!(matches!(e.as_slice(), [ChatEvent::Failed(m)] if m.contains(hint)), "{e:?}");
            f.script(name, &["exit /b 0"]);
            assert!(r.is_available(p));
        }
    }

    /// Manual: `cargo test … real_cli -- --ignored` (one real question on the user's subscription;
    /// `DI_REAL_CLI=codex` asks Codex instead of Claude Code).
    #[test]
    #[ignore = "runs the installed CLI"]
    fn real_cli_answers() {
        let f = Fake::new("real");
        let r = Runner::new(CliLocator::new(CliLocator::default_dirs()), &f.paths);
        let p = if std::env::var("DI_REAL_CLI").as_deref() == Ok("codex") { ChatProvider::Codex } else { ChatProvider::Claude };
        let e = f.run(&r, p, "Ответь одним словом: да", None, &AtomicBool::new(false));
        println!("{e:?}");
        assert!(matches!(e.first(), Some(ChatEvent::SessionStarted(_))), "{e:?}");
        assert!(matches!(e.last(), Some(ChatEvent::Completed(_))), "{e:?}");
    }

    // A grandchild (ping) holds ping.txt open: once it can be opened exclusively, the whole tree is gone.
    const HANG: &str = r#"ping -n 30 127.0.0.1 > "%~dp0ping.txt""#;

    fn locked(p: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        p.exists() && fs::OpenOptions::new().read(true).write(true).share_mode(0).open(p).is_err()
    }

    fn until(seconds: f64, cond: impl Fn() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < seconds {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        cond()
    }

    #[test]
    fn stop_kills_the_whole_process_tree() {
        let f = Arc::new(Fake::new("stop"));
        f.script("claude", &[r#"echo {"type":"system","subtype":"init","session_id":"S1"}"#, HANG]);
        let cancel = Arc::new(AtomicBool::new(false));
        let (f2, c2) = (f.clone(), cancel.clone());
        let run = std::thread::spawn(move || f2.run(&f2.runner(), ChatProvider::Claude, "q", None, &c2));
        assert!(until(10.0, || locked(&f.bin("ping.txt"))), "fake CLI did not start its child");
        cancel.store(true, Ordering::Release);
        assert!(until(10.0, || run.is_finished()), "run did not return after Stop");
        assert!(until(5.0, || !locked(&f.bin("ping.txt"))), "child process survived Stop");
        let e = run.join().unwrap();
        assert!(!e.iter().any(|e| matches!(e, ChatEvent::Failed(_) | ChatEvent::Completed(_))), "{e:?}");
    }

    #[test]
    fn silence_longer_than_the_timeout_kills_the_tree_and_fails() {
        let f = Fake::new("idle");
        f.script("claude", &[r#"echo {"type":"system","subtype":"init","session_id":"S1"}"#, HANG]);
        let mut r = f.runner();
        r.idle_timeout = Duration::from_millis(1500);
        let t = Instant::now();
        let e = f.run(&r, ChatProvider::Claude, "q", None, &AtomicBool::new(false));
        assert!(t.elapsed() < Duration::from_secs(15));
        assert_eq!(e.last(), Some(&ChatEvent::Failed("Нет ответа 5 минут".into())));
        assert!(until(5.0, || !locked(&f.bin("ping.txt"))), "child process survived the timeout");
    }
}
