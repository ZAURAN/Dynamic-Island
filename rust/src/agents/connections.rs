//! «Подключить / Отключить» Claude Code and Codex — for the settings window, the onboarding card and `--connect-*` —
//! plus finding their CLIs (C# `AgentConnections`, `AgentsModule.Connect*`, `CliLocator`). UI thread only.
//! Paths come from `AppPaths`, so `--claude-settings` / `--codex-home` apply; a sandboxed run touches an agent's config
//! only when its path was given explicitly, a demo never.

use super::hooks;
use crate::app::log;
use crate::app::paths::AppPaths;
use crate::features::FeatureCtx;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn cli(self) -> &'static str {
        if self == Agent::Codex { "codex" } else { "claude" }
    }

    pub fn name(self) -> &'static str {
        if self == Agent::Codex { "Codex" } else { "Claude Code" }
    }

    /// The file our hooks go into: `~/.claude/settings.json` or `<codex-home>/hooks.json`.
    pub fn hooks_file(self, paths: &AppPaths) -> PathBuf {
        match self {
            Agent::Claude => paths.claude_settings.clone(),
            Agent::Codex => paths.codex_home.join("hooks.json"),
        }
    }

    /// The agent's own folder (`~/.claude`, `<codex-home>`): it exists once the agent ran here, whatever installed it.
    fn home(self, paths: &AppPaths) -> PathBuf {
        match self {
            Agent::Claude => paths.claude_settings.parent().map(Path::to_path_buf).unwrap_or_default(),
            Agent::Codex => paths.codex_home.clone(),
        }
    }
}

// ───────── finding the CLIs ─────────

/// Where an installed CLI can be: PATH, then the places installers put it that an old PATH (the Run key starts the
/// island with Explorer's) may miss — npm, the native installer, winget, scoop.
pub fn search_dirs_with(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = env("PATH").unwrap_or_default().split(';').map(|d| d.trim().trim_matches('"')).map(PathBuf::from).filter(|d| d.is_absolute()).collect(); // «.» and other relative entries would search the current folder
    let under = |var: &str, parts: &[&str]| env(var).filter(|v| !v.trim().is_empty()).map(|v| parts.iter().fold(PathBuf::from(v), |p, part| p.join(part)));
    dirs.extend(
        [
            under("APPDATA", &["npm"]),
            under("USERPROFILE", &[".local", "bin"]),
            under("LOCALAPPDATA", &["Programs", "claude"]),
            under("LOCALAPPDATA", &["Microsoft", "WinGet", "Links"]),
            under("USERPROFILE", &["scoop", "shims"]),
        ]
        .into_iter()
        .flatten(),
    );
    dirs
}

pub fn search_dirs() -> Vec<PathBuf> {
    search_dirs_with(|name| std::env::var(name).ok())
}

/// `name.exe` in any of `dirs`, else `name.cmd`.
pub fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    ["exe", "cmd"].iter().find_map(|ext| dirs.iter().map(|d| d.join(format!("{name}.{ext}"))).find(|p| p.is_file()))
}

/// Full path of an installed CLI (`claude`, `codex`), or None.
pub fn find_cli(name: &str) -> Option<PathBuf> {
    find_in(&search_dirs(), name)
}

// ───────── status ─────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// The CLI is installed, or the agent's folder exists (it ran here): «Подключить» makes sense.
    pub found: bool,
    /// Our hooks are in its file.
    pub connected: bool,
}

impl Status {
    /// The settings row's caption, as in C#.
    pub fn text(&self, can_touch: bool) -> &'static str {
        match (can_touch, self.connected, self.found) {
            (false, _, _) => "Недоступно в тестовом запуске",
            (true, true, true) => "Подключено",
            (true, true, false) => "Подключено · программа не найдена",
            (true, false, true) => "Найден, не подключён",
            (true, false, false) => "Не найден",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Statuses {
    pub claude: Status,
    pub codex: Status,
}

/// Found and connected for both agents (reads their hook files; a broken file counts as not connected).
pub fn status(paths: &AppPaths) -> Statuses {
    status_with(paths, |name| find_cli(name).is_some())
}

pub fn status_with(paths: &AppPaths, cli_exists: impl Fn(&str) -> bool) -> Statuses {
    let one = |a: Agent| Status { found: found_with(paths, a, &cli_exists), connected: connected(paths, a) };
    Statuses { claude: one(Agent::Claude), codex: one(Agent::Codex) }
}

/// For the first run's onboarding: the CLI or the agent's folder.
pub fn found(paths: &AppPaths, agent: Agent) -> bool {
    found_with(paths, agent, |name| find_cli(name).is_some())
}

fn found_with(paths: &AppPaths, agent: Agent, cli_exists: impl Fn(&str) -> bool) -> bool {
    cli_exists(agent.cli()) || agent.home(paths).is_dir()
}

pub fn connected(paths: &AppPaths, agent: Agent) -> bool {
    hooks::is_installed(&agent.hooks_file(paths)).unwrap_or(false) // a broken file is reported when the user connects
}

// ───────── connect / disconnect ─────────

/// The hook port: `--port` wins over the settings (as the second-instance call).
pub fn port(ctx: &FeatureCtx) -> u16 {
    ctx.args().port.unwrap_or(ctx.settings().port())
}

/// Demo never; a sandboxed run only with the override path of that agent.
pub fn can_touch(ctx: &FeatureCtx, agent: Agent) -> bool {
    let explicit = match agent {
        Agent::Claude => ctx.args().claude_settings.is_some(),
        Agent::Codex => ctx.args().codex_home.is_some(),
    };
    !ctx.is_demo() && (!ctx.paths().sandboxed || explicit)
}

/// Installs our hooks and marks the agent connected in the settings. A refusal (broken file…) is Russian text for the UI,
/// also logged with the file's path.
pub fn connect(ctx: &FeatureCtx, agent: Agent) -> Result<(), String> {
    change(ctx, agent, true)
}

/// Removes only our entries.
pub fn disconnect(ctx: &FeatureCtx, agent: Agent) -> Result<(), String> {
    change(ctx, agent, false)
}

fn change(ctx: &FeatureCtx, agent: Agent, on: bool) -> Result<(), String> {
    if !can_touch(ctx, agent) {
        let flag = if agent == Agent::Claude { "--claude-settings" } else { "--codex-home" };
        log::warn(format!("sandboxed run without {flag}: the real {} config is left alone", agent.name()));
        return Ok(());
    }
    let path = agent.hooks_file(ctx.paths());
    let token = ctx.settings().hook_token;
    let done = if !on {
        hooks::uninstall_hooks(&path)
    } else if agent == Agent::Claude {
        hooks::install_hooks(&path, &hooks::claude_hooks(port(ctx), &token))
    } else {
        hooks::install_hooks(&path, &hooks::codex_hooks(port(ctx), &token))
    };
    if let Err(e) = &done {
        log::warn(format!("{} hooks not {} {}: {e}", agent.cli(), if on { "installed into" } else { "removed from" }, path.display()));
        return done;
    }
    log::info(format!("{} hooks {} {}", agent.cli(), if on { "installed into" } else { "removed from" }, path.display()));
    if on && agent == Agent::Codex {
        log::info(hooks::CODEX_TRUST_HINT);
    }
    let s = ctx.settings();
    if (agent == Agent::Claude && s.claude_connected != on) || (agent == Agent::Codex && s.codex_approvals_connected != on) {
        ctx.update_settings(|s| match agent {
            Agent::Claude => s.claude_connected = on,
            Agent::Codex => s.codex_approvals_connected = on,
        });
    }
    Ok(())
}

/// The state the settings window and the onboarding card share: the last failure, the Codex «/hooks» hint, whether the
/// hook server got its port. One per app: `Connections::get(ctx)`.
#[derive(Default)]
pub struct Connections {
    error: RefCell<Option<String>>,
    codex_hint: Cell<bool>,
    last_port: Cell<Option<u16>>,
    server: Cell<Option<(u16, bool)>>,
    serial: Cell<u64>,
}

impl Connections {
    pub fn get(ctx: &FeatureCtx) -> Rc<Self> {
        ctx.service(Self::default)
    }

    /// Connects a disconnected agent, disconnects a connected one; a failure becomes `error()`.
    pub fn toggle(&self, ctx: &FeatureCtx, agent: Agent) {
        self.set(ctx, agent, !connected(ctx.paths(), agent));
    }

    /// Connects (never disconnects: the onboarding card's «Подключить»); a failure becomes `error()`.
    pub fn connect(&self, ctx: &FeatureCtx, agent: Agent) {
        self.set(ctx, agent, true);
    }

    fn set(&self, ctx: &FeatureCtx, agent: Agent, on: bool) {
        if !can_touch(ctx, agent) {
            return;
        }
        let done = change(ctx, agent, on);
        if agent == Agent::Codex && done.is_ok() {
            self.codex_hint.set(on);
        }
        *self.error.borrow_mut() = done.err();
        self.bump();
    }

    /// Russian text of the last failure; None when the last action worked.
    pub fn error(&self) -> Option<String> {
        self.error.borrow().clone()
    }

    /// After connecting Codex: «/hooks» must be trusted there — shown until it is disconnected.
    pub fn show_codex_hint(&self) -> bool {
        self.codex_hint.get()
    }

    /// Bumped on every toggle and reinstall: redraw what shows the connections.
    pub fn serial(&self) -> u64 {
        self.serial.get()
    }

    fn bump(&self) {
        self.serial.set(self.serial.get() + 1);
    }

    /// The hook server's port and whether it got it (false = busy: agents can't reach the island).
    pub fn server(&self) -> Option<(u16, bool)> {
        self.server.get()
    }

    pub fn set_server(&self, port: u16, listening: bool) {
        self.server.set(Some((port, listening)));
        self.bump();
    }

    /// The hook port changed in the settings: connected agents get their hooks again with the new port.
    pub fn sync_port(&self, ctx: &FeatureCtx) {
        let now = port(ctx);
        let Some(last) = self.last_port.replace(Some(now)) else { return };
        if last == now {
            return;
        }
        *self.error.borrow_mut() = None;
        for agent in [Agent::Claude, Agent::Codex] {
            if can_touch(ctx, agent) && connected(ctx.paths(), agent) {
                if let Err(e) = connect(ctx, agent) {
                    *self.error.borrow_mut() = Some(e);
                }
            }
        }
        self.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::temp;
    use crate::app::args::AppArgs;
    use crate::app::settings::SettingsStore;
    use crate::app::ui_thread::Poster;
    use std::fs;

    fn ctx_for(args: &[&str]) -> FeatureCtx {
        let args = AppArgs::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let paths = AppPaths::new(args.data_dir.as_deref(), args.claude_settings.as_deref(), args.codex_home.as_deref());
        let store = SettingsStore::new(paths.settings_file.clone());
        let settings = store.load();
        let (poster, _rx) = Poster::channel();
        FeatureCtx::new(paths, args, settings, store, poster)
    }

    struct Sandbox {
        dir: PathBuf,
        claude: PathBuf,
        codex: PathBuf,
        ctx: FeatureCtx,
    }

    fn sandbox(name: &str) -> Sandbox {
        let dir = temp(name);
        let (claude, codex) = (dir.join("claude").join("settings.json"), dir.join("codex"));
        let ctx = ctx_for(&["--data-dir", &dir.join("data").to_string_lossy(), "--claude-settings", &claude.to_string_lossy(), "--codex-home", &codex.to_string_lossy()]);
        Sandbox { dir, claude, codex, ctx }
    }

    // ───────── AgentConnectionsTests ─────────

    #[test]
    fn claude_connects_into_the_overridden_file_and_disconnects_leaving_the_rest() {
        let sb = sandbox("conn-claude");
        fs::create_dir_all(sb.claude.parent().unwrap()).unwrap();
        fs::write(&sb.claude, "{\"theme\":\"dark\"}").unwrap();
        let c = Connections::default();
        let st = status_with(sb.ctx.paths(), |_| true);
        assert!(st.claude.found && !st.claude.connected);

        c.toggle(&sb.ctx, Agent::Claude);
        assert!(connected(sb.ctx.paths(), Agent::Claude));
        assert_eq!(hooks::is_installed(&sb.claude), Ok(true));
        assert!(sb.ctx.settings().claude_connected);
        assert!(SettingsStore::new(sb.ctx.paths().settings_file.clone()).load().claude_connected, "saved");

        c.toggle(&sb.ctx, Agent::Claude);
        assert!(!connected(sb.ctx.paths(), Agent::Claude));
        assert!(fs::read_to_string(&sb.claude).unwrap().contains("\"theme\""));
        assert!(!sb.ctx.settings().claude_connected);
        assert_eq!(c.error(), None);
    }

    #[test]
    fn a_broken_config_gives_a_russian_error_text_and_the_file_is_untouched() {
        let sb = sandbox("conn-broken");
        fs::create_dir_all(sb.claude.parent().unwrap()).unwrap();
        fs::write(&sb.claude, "{ not json").unwrap();
        let c = Connections::default();
        let before = c.serial();
        c.toggle(&sb.ctx, Agent::Claude);
        assert!(!connected(sb.ctx.paths(), Agent::Claude));
        let err = c.error().unwrap();
        assert!(err.chars().any(|ch| ('А'..='я').contains(&ch)), "{err}");
        assert!(err.contains(&sb.claude.display().to_string()), "the file is named: {err}");
        assert_eq!(fs::read_to_string(&sb.claude).unwrap(), "{ not json");
        assert!(c.serial() > before);
        assert!(!sb.ctx.settings().claude_connected);
    }

    #[test]
    fn codex_connect_shows_the_trust_hint_until_it_is_disconnected() {
        let sb = sandbox("conn-codex");
        let c = Connections::default();
        assert!(!c.show_codex_hint());
        c.toggle(&sb.ctx, Agent::Codex);
        assert!(connected(sb.ctx.paths(), Agent::Codex) && c.show_codex_hint());
        assert!(sb.codex.join("hooks.json").is_file());
        assert!(hooks::CODEX_TRUST_HINT.contains("/hooks"));
        assert!(sb.ctx.settings().codex_approvals_connected);
        c.toggle(&sb.ctx, Agent::Codex);
        assert!(!connected(sb.ctx.paths(), Agent::Codex) && !c.show_codex_hint());
    }

    #[test]
    fn changing_the_hook_port_reinstalls_the_connected_hooks_with_the_new_port() {
        let sb = sandbox("conn-port");
        let c = Connections::default();
        c.sync_port(&sb.ctx);
        c.toggle(&sb.ctx, Agent::Claude);
        c.toggle(&sb.ctx, Agent::Codex);
        assert!(fs::read_to_string(&sb.claude).unwrap().contains(":47823/"));
        sb.ctx.update_settings(|s| s.hook_port = 47900);
        c.sync_port(&sb.ctx);
        let claude = fs::read_to_string(&sb.claude).unwrap();
        assert!(claude.contains(":47900/") && !claude.contains(":47823/"));
        assert!(fs::read_to_string(sb.codex.join("hooks.json")).unwrap().contains(":47900/"));
    }

    #[test]
    fn changing_the_port_leaves_a_disconnected_agent_alone() {
        let sb = sandbox("conn-port-off");
        let c = Connections::default();
        c.sync_port(&sb.ctx);
        sb.ctx.update_settings(|s| s.hook_port = 47901);
        c.sync_port(&sb.ctx);
        assert!(!sb.claude.exists() && !sb.codex.join("hooks.json").exists());
    }

    #[test]
    fn without_override_paths_a_sandboxed_run_may_not_touch_the_agent_configs() {
        let dir = temp("conn-sandbox");
        let ctx = ctx_for(&["--data-dir", &dir.join("d2").to_string_lossy()]);
        // only the guard is checked: its paths are the real ~/.claude and ~/.codex, never called on them here
        assert!(!can_touch(&ctx, Agent::Claude) && !can_touch(&ctx, Agent::Codex));
    }

    // ───────── CodexHooksTests: install into <codex-home> ─────────

    const CODEX_FOREIGN: &str = r#"{
  "description": "мои хуки",
  "hooks": {
    "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "python guard.py", "commandWindows": "py guard.py", "timeout": 9 } ] } ],
    "PermissionRequest": [ { "matcher": "apply_patch", "hooks": [ { "type": "command", "command": "echo «свой»", "statusMessage": "проверяю" } ] } ],
    "Stop": []
  }
}"#;
    const CONFIG: &str = "model = \"gpt-5\"\nnotify = [\"powershell.exe\", \"-File\", \"C:\\\\notify.ps1\"]\n\n[features]\nhooks = true\n";

    fn codex_ctx(dir: &Path, extra: &[&str]) -> FeatureCtx {
        let data = dir.join("data");
        let store = SettingsStore::new(data.join("settings.json"));
        let mut s = store.load();
        s.hook_token = hooks::tests::TOKEN.into();
        s.hook_port = 51234;
        store.save(&mut s).unwrap();
        let mut args = vec!["--data-dir".to_string(), data.to_string_lossy().into_owned()];
        args.extend(extra.iter().map(|a| a.to_string()));
        ctx_for(&args.iter().map(String::as_str).collect::<Vec<_>>())
    }

    #[test]
    fn connect_codex_adds_our_hook_keeps_foreign_ones_and_never_writes_config_toml() {
        let dir = temp("codex-connect");
        let home = dir.join("codex-home");
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("hooks.json"), CODEX_FOREIGN).unwrap();
        fs::write(home.join("config.toml"), CONFIG).unwrap();
        let config_time = fs::metadata(home.join("config.toml")).unwrap().modified().unwrap();
        let ctx = codex_ctx(&dir, &["--codex-home", &home.to_string_lossy()]);
        connect(&ctx, Agent::Codex).unwrap();

        let root: serde_json::Value = serde_json::from_str(&fs::read_to_string(home.join("hooks.json")).unwrap()).unwrap();
        assert_eq!(root["description"], "мои хуки");
        assert_eq!(hooks::tests::commands(&root, "PreToolUse"), ["python guard.py"]);
        assert_eq!(root["hooks"]["PreToolUse"][0]["hooks"][0]["commandWindows"], "py guard.py");
        let permission = hooks::tests::commands(&root, "PermissionRequest");
        assert_eq!(permission[0], "echo «свой»");
        assert!(permission[1].contains(&format!("/di-hook/codex/{}", hooks::tests::TOKEN)));
        let ours = &root["hooks"]["PermissionRequest"][1]["hooks"][0];
        assert_eq!(ours["commandWindows"].as_str(), hooks::codex_hooks(51234, hooks::tests::TOKEN)[0].command_windows.as_deref());
        assert_eq!(ours["timeout"], 330);
        assert!(root["hooks"]["Stop"].is_array(), "untouched empty event stays");
        let names: Vec<String> = fs::read_dir(&home).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.iter().filter(|n| n.starts_with("hooks.json.dynamic-island-") && n.ends_with(".bak")).count(), 1);
        assert_eq!(fs::read_to_string(home.join("config.toml")).unwrap(), CONFIG);
        assert_eq!(fs::metadata(home.join("config.toml")).unwrap().modified().unwrap(), config_time);
        assert_eq!(names.iter().filter(|n| n.starts_with("config.toml")).count(), 1, "no backup or temp file of it either");
        assert!(ctx.settings().codex_approvals_connected);
    }

    #[test]
    fn connect_twice_keeps_one_entry_and_disconnect_restores_the_foreign_file_in_meaning() {
        let dir = temp("codex-twice");
        let home = dir.join("codex-home");
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("hooks.json"), CODEX_FOREIGN).unwrap();
        let ctx = codex_ctx(&dir, &["--codex-home", &home.to_string_lossy()]);
        connect(&ctx, Agent::Codex).unwrap();
        connect(&ctx, Agent::Codex).unwrap();
        let root: serde_json::Value = serde_json::from_str(&fs::read_to_string(home.join("hooks.json")).unwrap()).unwrap();
        assert_eq!(hooks::tests::commands(&root, "PermissionRequest").iter().filter(|c| c.contains(hooks::MARKER)).count(), 1);
        disconnect(&ctx, Agent::Codex).unwrap();
        let back: serde_json::Value = serde_json::from_str(&fs::read_to_string(home.join("hooks.json")).unwrap()).unwrap();
        assert_eq!(back, serde_json::from_str::<serde_json::Value>(CODEX_FOREIGN).unwrap());
        assert!(!ctx.settings().codex_approvals_connected);
    }

    #[test]
    fn connect_creates_a_missing_hooks_json_and_disconnect_leaves_no_trace_of_ours() {
        let dir = temp("codex-new");
        let home = dir.join("codex-home");
        let ctx = codex_ctx(&dir, &["--codex-home", &home.to_string_lossy()]);
        connect(&ctx, Agent::Codex).unwrap();
        assert!(connected(ctx.paths(), Agent::Codex) && !home.join("config.toml").exists());
        disconnect(&ctx, Agent::Codex).unwrap();
        assert!(!connected(ctx.paths(), Agent::Codex) && !home.join("config.toml").exists());
    }

    #[test]
    fn sandboxed_run_without_codex_home_flag_never_writes() {
        let dir = temp("codex-sandbox");
        let ctx = codex_ctx(&dir, &[]);
        // its codex home is the real one: only the guard is checked, nothing is called on it
        assert!(!can_touch(&ctx, Agent::Codex) && can_touch(&codex_ctx(&dir, &["--codex-home", &dir.join("h").to_string_lossy()]), Agent::Codex));
    }

    #[test]
    fn broken_hooks_json_is_left_as_is() {
        let dir = temp("codex-broken");
        let home = dir.join("codex-home");
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("hooks.json"), "{ \"hooks\": { ").unwrap();
        let ctx = codex_ctx(&dir, &["--codex-home", &home.to_string_lossy()]);
        let err = connect(&ctx, Agent::Codex).unwrap_err();
        assert!(err.contains("hooks.json"), "{err}");
        assert_eq!(fs::read_to_string(home.join("hooks.json")).unwrap(), "{ \"hooks\": { ");
    }

    // ───────── G02: finding the CLI however it was installed ─────────

    #[test]
    fn cli_is_found_in_path_npm_local_bin_and_programs_exe_before_cmd() {
        let dir = temp("cli-find");
        let mk = |rel: &str| {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "").unwrap();
            p
        };
        let env = |name: &str| -> Option<String> {
            Some(match name {
                "PATH" => format!("\"{}\";;.;bin/rel;{}", dir.join("onpath").display(), dir.join("nothing").display()),
                "APPDATA" => dir.join("roaming").display().to_string(),
                "USERPROFILE" => dir.join("home").display().to_string(),
                "LOCALAPPDATA" => dir.join("local").display().to_string(),
                _ => return None,
            })
        };
        let dirs = search_dirs_with(env);
        assert_eq!(dirs[0], dir.join("onpath"), "quotes trimmed, empty entries dropped");
        assert!(dirs.iter().all(|d| d.is_absolute()), "«.» and relative entries skipped: {dirs:?}");
        assert_eq!(dirs[1], dir.join("nothing"));
        for d in [dir.join("roaming").join("npm"), dir.join("home").join(".local").join("bin"), dir.join("local").join("Programs").join("claude")] {
            assert!(dirs.contains(&d), "{}", d.display());
        }
        assert_eq!(find_in(&dirs, "claude"), None);
        let cmd = mk("roaming/npm/claude.cmd");
        assert_eq!(find_in(&dirs, "claude"), Some(cmd.clone()), "npm puts a .cmd shim");
        let native = mk("home/.local/bin/claude.exe");
        assert_eq!(find_in(&dirs, "claude"), Some(native.clone()), ".exe wins over .cmd");
        let programs = mk("local/Programs/claude/claude.exe");
        fs::remove_file(&native).unwrap();
        assert_eq!(find_in(&dirs, "claude"), Some(programs));
        let codex = mk("onpath/codex.exe");
        assert_eq!(find_in(&dirs, "codex"), Some(codex));
    }

    #[test]
    fn without_the_cli_an_existing_claude_folder_still_counts_as_found_and_connects() {
        let sb = sandbox("cli-folder");
        let none = |_: &str| false;
        assert_eq!(status_with(sb.ctx.paths(), none).claude, Status { found: false, connected: false });
        assert_eq!(status_with(sb.ctx.paths(), none).claude.text(true), "Не найден");
        fs::create_dir_all(sb.claude.parent().unwrap()).unwrap(); // ~/.claude exists: Claude Code ran here
        let st = status_with(sb.ctx.paths(), none).claude;
        assert_eq!((st, st.text(true)), (Status { found: true, connected: false }, "Найден, не подключён"));
        connect(&sb.ctx, Agent::Claude).unwrap();
        let st = status_with(sb.ctx.paths(), none);
        assert_eq!(st.claude.text(true), "Подключено");
        assert_eq!(st.codex.text(true), "Не найден");
        assert_eq!(st.codex.text(false), "Недоступно в тестовом запуске");
        fs::remove_dir_all(sb.dir.join("codex")).ok();
        assert!(Status { found: false, connected: true }.text(true).contains("программа не найдена"));
    }

    #[test]
    fn a_failed_connect_is_logged_with_the_file_path() {
        let sb = sandbox("conn-log");
        crate::app::log::init(&sb.dir.join("logs"));
        fs::create_dir_all(sb.claude.parent().unwrap()).unwrap();
        fs::write(&sb.claude, "[1]").unwrap();
        let err = connect(&sb.ctx, Agent::Claude).unwrap_err();
        assert!(err.contains("JSON-объект"), "{err}");
        let logged = crate::app::log::path().map(|p| fs::read_to_string(p).unwrap_or_default()).unwrap_or_default();
        assert!(logged.contains(&format!("claude hooks not installed into {}", sb.claude.display())), "{logged}");
    }
}
