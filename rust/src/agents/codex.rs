//! Codex sessions from its rollout files (`<codex-home>/sessions/**/rollout-*.jsonl`), polled every 2 s on a thread.

use super::hub::{normalize, Event, Kind};
use super::mapper::{parse_rollout, read_meta};
use super::server::now_ms;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

const POLL_EVERY: Duration = Duration::from_secs(2);
const FULL_SCAN_EVERY: u32 = 15;
const QUIET_MS: i64 = 15 * 60_000;
const TAIL_BYTES: u64 = 64 * 1024;
const MAX_META_BYTES: u64 = 1024 * 1024;
const MAX_CATCH_UP: u64 = 4 * 1024 * 1024;

struct FileState {
    offset: Option<u64>, // bytes consumed; None = not read yet, restore from the tail
    session: Option<String>,
    skip: bool,
    active_at: i64,
}

pub struct Watcher {
    root: PathBuf,
    files: HashMap<PathBuf, FileState>,
    started_at: i64,
    emit: Box<dyn FnMut(Event) + Send>,
    ignored: Vec<String>,
}

impl Watcher {
    pub fn new(codex_home: &Path, started_at: i64, emit: impl FnMut(Event) + Send + 'static) -> Self {
        Self { root: codex_home.join("sessions"), files: HashMap::new(), started_at, emit: Box::new(emit), ignored: Vec::new() }
    }

    /// Sessions in `dir` or below are never read (the island's own chat workspace).
    pub fn ignore_cwd(&mut self, dir: &str) {
        self.ignored.push(normalize(dir));
    }

    fn is_ignored(&self, cwd: &str) -> bool {
        let dir = normalize(cwd);
        self.ignored.iter().any(|d| dir == *d || dir.strip_prefix(d.as_str()).is_some_and(|rest| rest.starts_with('\\')))
    }

    /// Polls until the returned flag is set.
    pub fn spawn(mut self) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::spawn(move || {
            let mut tick = 0u32;
            while !flag.load(Ordering::Relaxed) {
                self.poll(tick % FULL_SCAN_EVERY == 0);
                tick = tick.wrapping_add(1);
                thread::sleep(POLL_EVERY);
            }
        });
        stop
    }

    fn list(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                Self::list(&e.path(), out);
            } else {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                    out.push(e.path());
                }
            }
        }
    }

    /// One pass. Asks each file itself only when it is new or recently active: a directory listing shows stale sizes
    /// while Codex holds a file open, and opening every old file every 2 s would be the costliest thing the island does.
    /// `full` also rechecks the quiet ones (`codex resume` appends to an old file), so a resumed session shows within 30 s.
    pub fn poll(&mut self, full: bool) {
        let mut paths = Vec::new();
        Self::list(&self.root, &mut paths);
        let now = now_ms();
        for path in paths {
            if full || self.files.get(&path).is_none_or(|f| !f.skip && now - f.active_at < QUIET_MS) {
                self.process(&path, now);
            }
        }
    }

    fn process(&mut self, path: &Path, now: i64) {
        let Ok(meta) = fs::metadata(path) else {
            self.files.remove(path);
            return;
        };
        let mut length = meta.len();
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        if let Some(st) = self.files.get(path) {
            if st.skip || Some(length) == st.offset {
                return;
            }
            if st.offset.is_some_and(|o| length < o) {
                self.files.remove(path); // rewritten: start over
            }
        }
        if !self.files.contains_key(path) {
            let quiet = now - modified > QUIET_MS;
            self.files.insert(path.to_path_buf(), FileState { offset: quiet.then_some(length), session: None, skip: false, active_at: modified });
            if quiet {
                return; // wait for growth
            }
        }
        let Ok(mut file) = fs::File::open(path) else { return }; // locked for a moment or gone; the next poll tries again
        length = file.metadata().map_or(length, |m| m.len());
        let mut st = self.files.remove(path).expect("inserted above");
        st.active_at = now.max(modified);
        let result = self.read_new(path, &mut file, &mut st, length, modified, now);
        self.files.insert(path.to_path_buf(), st);
        _ = result;
    }

    fn read_new(&mut self, path: &Path, file: &mut fs::File, st: &mut FileState, length: u64, modified: i64, now: i64) -> std::io::Result<()> {
        let mut meta_end = 0;
        if st.session.is_none() {
            match self.read_head(path, file, st, length, modified, now)? {
                Some(end) => meta_end = end,
                None => return Ok(()),
            }
        }
        if st.skip {
            return Ok(());
        }
        let session = st.session.clone().expect("set by read_head");
        let mut restore = st.offset.is_none();
        let mut from = st.offset.unwrap_or(meta_end.max(length.saturating_sub(TAIL_BYTES)));
        if !restore && length - from.min(length) > MAX_CATCH_UP {
            from = length - TAIL_BYTES;
            restore = true;
        }
        let drop_first = from > meta_end && (restore || Some(from) != st.offset);
        let (lines, consumed) = read_lines(file, from, length, drop_first)?;
        st.offset = Some(consumed);
        let events: Vec<Event> = lines.iter().filter_map(|l| parse_rollout(l, &session, now)).collect();
        let out = if restore { restore_events(events, self.started_at) } else { events };
        out.into_iter().for_each(&mut self.emit);
        Ok(())
    }

    /// Line 1 gives id, folder and skip. Some(end of line 1), or None while line 1 is still incomplete.
    fn read_head(&mut self, path: &Path, file: &mut fs::File, st: &mut FileState, length: u64, modified: i64, now: i64) -> std::io::Result<Option<u64>> {
        let n = length.min(MAX_META_BYTES) as usize;
        let mut head = vec![0u8; n];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut head)?;
        let Some(nl) = head.iter().position(|b| *b == b'\n') else {
            if (n as u64) < MAX_META_BYTES {
                return Ok(None);
            }
            st.skip = true;
            return Ok(Some(0));
        };
        let line = String::from_utf8_lossy(&head[..nl]);
        let line = line.trim_end_matches('\r');
        let Some(meta) = read_meta(line) else {
            // not a session_meta first line: id from the file name, read everything
            st.session = Some(id_from_name(path));
            return Ok(Some(0));
        };
        st.session = Some(meta.id.clone());
        if meta.subagent || meta.cwd.as_deref().is_some_and(|c| self.is_ignored(c)) {
            st.skip = true;
            return Ok(Some(nl as u64 + 1));
        }
        if let Some(mut start) = parse_rollout(line, &meta.id, now) {
            start.at = modified; // «seen now»: the hub's sweep counts from here
            (self.emit)(start);
        }
        Ok(Some((nl as u64 + 1).max(st.offset.unwrap_or(0))))
    }
}

/// The thread id at the end of `rollout-<time>-<uuid>.jsonl`, else the file name.
fn id_from_name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let tail = stem.len().checked_sub(36).and_then(|i| stem.get(i..)).unwrap_or("");
    let uuid = tail.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && tail.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
    if uuid { tail.to_string() } else { stem }
}

/// Complete lines of [from, to); the bytes after the last newline wait for next time.
fn read_lines(file: &mut fs::File, from: u64, to: u64, drop_first: bool) -> std::io::Result<(Vec<String>, u64)> {
    if to <= from {
        return Ok((Vec::new(), from));
    }
    let mut bytes = vec![0u8; (to - from) as usize];
    file.seek(SeekFrom::Start(from))?;
    file.read_exact(&mut bytes)?;
    let mut start = 0;
    if drop_first {
        match bytes.iter().position(|b| *b == b'\n') {
            Some(i) => start = i + 1,
            None => return Ok((Vec::new(), from)),
        }
    }
    let mut lines = Vec::new();
    let mut last = start;
    for i in start..bytes.len() {
        if bytes[i] == b'\n' {
            let line = String::from_utf8_lossy(&bytes[last..i]);
            let line = line.trim_end_matches('\r');
            if !line.is_empty() {
                lines.push(line.to_string());
            }
            last = i + 1;
        }
    }
    Ok((lines, from + last as u64))
}

/// Events read on discovery: those after start are news; the older ones only say whether a turn is still open.
fn restore_events(events: Vec<Event>, started_at: i64) -> Vec<Event> {
    let (old, new): (Vec<Event>, Vec<Event>) = events.into_iter().partition(|e| e.at < started_at);
    let boundary = old.iter().rposition(|e| matches!(e.kind, Kind::PromptSubmitted | Kind::Stopped | Kind::Failed | Kind::TurnAborted));
    let mut out = Vec::new();
    if boundary.is_none_or(|b| old[b].kind == Kind::PromptSubmitted) {
        let after = boundary.map_or(0, |b| b + 1);
        if let Some(b) = boundary {
            out.push(old[b].clone());
        }
        if let Some(tool) = old[after..].iter().rev().find(|e| matches!(e.kind, Kind::ToolStarted | Kind::ToolFinished)) {
            out.push(tool.clone());
        }
    }
    out.extend(new);
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::temp;
    use crate::agents::hub::{Hub, Provider, State};
    use serde_json::{json, Value};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::time::{Instant, SystemTime};

    /// `yyyy-MM-ddTHH:mm:ss.fffZ` for ms since the epoch (the inverse of `parse_utc_ms`).
    fn iso(ms: i64) -> String {
        let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
    }

    fn meta(id: &str, cwd: &str, at: i64, source: Value) -> String {
        json!({"timestamp": iso(at), "ordinal": 0, "type": "session_meta", "payload": {"id": id, "session_id": id, "cwd": cwd, "originator": "codex_cli_rs", "cli_version": "0.160.0", "source": source, "base_instructions": {"text": "synthetic"}}}).to_string()
    }

    fn event(kind: &str, at: i64, extra: Value) -> String {
        let mut payload = json!({"type": kind});
        if let (Some(p), Some(e)) = (payload.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        json!({"timestamp": iso(at), "ordinal": 1, "type": "event_msg", "payload": payload}).to_string()
    }

    fn call(cmd: &str, at: i64) -> String {
        json!({"timestamp": iso(at), "ordinal": 2, "type": "response_item", "payload": {"type": "function_call", "name": "exec_command", "arguments": json!({"cmd": cmd}).to_string(), "call_id": "c1"}}).to_string()
    }

    fn filler(at: i64) -> String {
        json!({"timestamp": iso(at), "ordinal": 3, "type": "event_msg", "payload": {"type": "token_count", "info": {"pad": "x".repeat(900)}}}).to_string()
    }

    struct Home {
        home: PathBuf,
        day: PathBuf,
        seen: Arc<Mutex<Vec<Event>>>,
    }

    impl Home {
        fn new(name: &str) -> Self {
            let home = temp(name);
            let day = home.join("sessions").join("2026").join("11").join("07");
            fs::create_dir_all(&day).unwrap();
            Self { home, day, seen: Arc::new(Mutex::new(Vec::new())) }
        }

        fn path(&self, id: &str) -> PathBuf {
            self.day.join(format!("rollout-2026-11-07T10-00-00-{id}.jsonl"))
        }

        fn watcher(&self) -> Watcher {
            let sink = self.seen.clone();
            Watcher::new(&self.home, now_ms(), move |e| sink.lock().unwrap().push(e))
        }

        fn drain(&self) -> Vec<Event> {
            std::mem::take(&mut *self.seen.lock().unwrap())
        }
    }

    /// Codex keeps the rollout open and appends to it.
    fn append(f: &mut fs::File, text: &str) {
        f.write_all(text.as_bytes()).unwrap();
        f.flush().unwrap();
    }

    fn open(path: &Path) -> fs::File {
        fs::OpenOptions::new().create(true).append(true).open(path).unwrap()
    }

    fn kinds(events: &[Event]) -> Vec<Kind> {
        events.iter().map(|e| e.kind).collect()
    }

    // ───────── CodexRolloutWatcherTests ─────────

    #[test]
    fn a_new_file_is_picked_up_live_with_its_folder() {
        let h = Home::new("cw-live");
        let stop = h.watcher().spawn();
        let id = "0193a1b2-0000-7000-8000-000000000001";
        let mut f = open(&h.path(id));
        let now = now_ms();
        append(&mut f, &(meta(id, "C:\\Projects\\Ракета", now, json!("cli")) + "\n"));
        append(&mut f, &(event("task_started", now, json!({"turn_id": "t1"})) + "\n"));
        let started = Instant::now();
        let mut got = Vec::new();
        while got.len() < 2 && started.elapsed() < Duration::from_secs(6) {
            got.extend(h.drain());
            thread::sleep(Duration::from_millis(25));
        }
        stop.store(true, Ordering::Relaxed);
        assert_eq!(kinds(&got), [Kind::SessionStart, Kind::PromptSubmitted]);
        assert!(got.iter().all(|e| e.session == id && e.provider == Provider::Codex));
        assert_eq!(got[0].cwd.as_deref(), Some("C:\\Projects\\Ракета"));
    }

    #[test]
    fn appended_lines_come_one_by_one_and_a_partial_line_waits_for_its_end() {
        let h = Home::new("cw-partial");
        let now = now_ms();
        let mut f = open(&h.path("s-partial"));
        append(&mut f, &(meta("s-partial", "C:\\p", now, json!("cli")) + "\n"));
        let mut w = h.watcher();
        w.poll(true);
        assert_eq!(kinds(&h.drain()), [Kind::SessionStart]);
        append(&mut f, &(event("task_started", now, json!({})) + "\n"));
        w.poll(false);
        assert_eq!(kinds(&h.drain()), [Kind::PromptSubmitted]);
        let c = call("dotnet test", now);
        append(&mut f, &c[..40]);
        w.poll(false);
        assert!(h.drain().is_empty());
        append(&mut f, &format!("{}\n{}", &c[40..], event("task_complete", now, json!({"last_agent_message": "Готово «да»"}))));
        w.poll(false);
        let tool = h.drain();
        assert_eq!((kinds(&tool), tool[0].action.as_deref()), (vec![Kind::ToolStarted], Some("Запускает dotnet test")));
        append(&mut f, "\n");
        w.poll(false);
        let stop = h.drain();
        assert_eq!((kinds(&stop), stop[0].message.as_deref()), (vec![Kind::Stopped], Some("Готово «да»")));
    }

    #[test]
    fn subagents_and_ignored_folders_are_never_shown() {
        let h = Home::new("cw-skip");
        let now = now_ms();
        let mut sub = open(&h.path("s-sub"));
        append(&mut sub, &format!("{}\n{}\n", meta("s-sub", "C:\\p", now, json!({"subagent": {"thread_spawn": {"parent_thread_id": "s-main", "depth": 1}}})), event("task_started", now, json!({}))));
        let mut chat = open(&h.path("s-chat"));
        append(&mut chat, &format!("{}\n{}\n", meta("s-chat", "C:\\Island\\local\\chat-workspace\\sub", now, json!("cli")), event("task_started", now, json!({}))));
        let mut w = h.watcher();
        w.ignore_cwd("C:\\Island\\local\\chat-workspace");
        w.poll(true);
        append(&mut sub, &(event("task_complete", now, json!({})) + "\n"));
        append(&mut chat, &(event("task_complete", now, json!({})) + "\n"));
        w.poll(true);
        assert!(h.drain().is_empty());
    }

    #[test]
    fn a_file_quiet_for_15_minutes_is_ignored_until_it_grows_again() {
        let h = Home::new("cw-quiet");
        let old = now_ms() - 40 * 60_000;
        let p = h.path("s-old");
        fs::write(&p, format!("{}\n{}\n{}\n", meta("s-old", "C:\\old", old, json!("cli")), event("task_started", old, json!({})), event("task_complete", old, json!({})))).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(39 * 60)).unwrap();
        let mut w = h.watcher();
        w.poll(true);
        assert!(h.drain().is_empty());
        let mut f = open(&p); // `codex resume` appends to the same file
        append(&mut f, &(event("task_started", now_ms(), json!({})) + "\n"));
        w.poll(true); // the full pass (every 30 s) notices a quiet file that grew
        let got = h.drain();
        assert_eq!(kinds(&got), [Kind::SessionStart, Kind::PromptSubmitted]);
        assert_eq!(got[0].cwd.as_deref(), Some("C:\\old"));
    }

    #[test]
    fn a_running_session_found_at_start_is_restored_from_the_64_kb_tail_without_old_completions() {
        let h = Home::new("cw-tail");
        let t = now_ms() - 6 * 60_000;
        let mut text = format!("{}\n{}\n{}\n", meta("s-run", "C:\\Projects\\Ракета", t, json!("cli")), event("task_started", t + 1000, json!({})), event("task_complete", t + 2000, json!({"last_agent_message": "old"})));
        for _ in 0..120 {
            text += &(filler(t + 3000) + "\n"); // ~110 KB: the start is out of the tail
        }
        text += &format!("{}\n{}\n", event("task_started", t + 4000, json!({})), call("npm test", t + 5000));
        fs::write(h.path("s-run"), text).unwrap();
        let mut w = h.watcher();
        w.poll(true);
        let got = h.drain();
        assert_eq!(kinds(&got), [Kind::SessionStart, Kind::PromptSubmitted, Kind::ToolStarted]);
        assert_eq!(got[0].cwd.as_deref(), Some("C:\\Projects\\Ракета"));
        assert_eq!(got[1].at, t + 4000, "elapsed counts from the real turn start");
        let mut hub = Hub::default();
        got.into_iter().for_each(|e| hub.apply(e));
        let s = hub.sessions()[0].clone();
        assert_eq!((hub.sessions().len(), s.state, s.action.as_deref(), s.project().as_str()), (1, State::RunningTool, Some("Запускает npm test"), "Ракета"));
    }

    #[test]
    fn a_finished_session_found_at_start_shows_up_idle_without_a_done_peek() {
        let h = Home::new("cw-idle");
        let t = now_ms() - 3 * 60_000;
        fs::write(h.path("s-idle"), format!("{}\n{}\n{}\n{}\n", meta("s-idle", "C:\\p", t, json!("cli")), event("task_started", t, json!({})), call("ls", t), event("task_complete", t, json!({"last_agent_message": "x"})))).unwrap();
        let mut w = h.watcher();
        w.poll(true);
        assert_eq!(kinds(&h.drain()), [Kind::SessionStart]);
    }

    #[test]
    fn a_rewritten_file_is_read_again_from_the_start() {
        let h = Home::new("cw-rewrite");
        let now = now_ms();
        fs::write(h.path("s-re"), format!("{}\n{}\n{}\n", meta("s-re", "C:\\p", now, json!("cli")), event("task_started", now, json!({})), filler(now))).unwrap();
        let mut w = h.watcher();
        w.poll(true);
        assert_eq!(kinds(&h.drain()), [Kind::SessionStart, Kind::PromptSubmitted]);
        fs::write(h.path("s-re"), meta("s-re", "C:\\q", now, json!("cli")) + "\n").unwrap();
        w.poll(true);
        let e = h.drain();
        assert_eq!((kinds(&e), e[0].cwd.as_deref()), (vec![Kind::SessionStart], Some("C:\\q")));
    }

    #[test]
    fn a_missing_sessions_folder_is_fine_and_is_found_when_codex_creates_it() {
        let h = Home::new("cw-absent");
        let absent = h.home.join("absent");
        let sink = h.seen.clone();
        let mut w = Watcher::new(&absent, now_ms(), move |e| sink.lock().unwrap().push(e));
        w.poll(true);
        let dir = absent.join("sessions").join("2026").join("11").join("07");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("rollout-2026-11-07T10-00-00-s-late.jsonl"), meta("s-late", "C:\\p", now_ms(), json!("cli")) + "\n").unwrap();
        w.poll(false);
        assert_eq!(kinds(&h.drain()), [Kind::SessionStart]);
    }

    #[test]
    fn a_file_without_session_meta_takes_the_thread_id_from_its_name() {
        let h = Home::new("cw-name");
        let id = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
        fs::write(h.path(id), event("task_started", now_ms(), json!({})) + "\n").unwrap();
        fs::write(h.path("odd"), event("task_started", now_ms(), json!({})) + "\n").unwrap();
        let mut w = h.watcher();
        w.poll(true);
        let mut ids: Vec<String> = h.drain().into_iter().map(|e| e.session).collect();
        ids.sort();
        assert_eq!(ids, [id, "rollout-2026-11-07T10-00-00-odd"]);
    }
}
