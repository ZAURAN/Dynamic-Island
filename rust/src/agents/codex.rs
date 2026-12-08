//! Codex sessions from its rollout files (`<codex-home>/sessions/**/rollout-*.jsonl`), polled every 2 s on a thread.

use super::hub::{Event, Kind};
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
}

impl Watcher {
    pub fn new(codex_home: &Path, started_at: i64, emit: impl FnMut(Event) + Send + 'static) -> Self {
        Self { root: codex_home.join("sessions"), files: HashMap::new(), started_at, emit: Box::new(emit) }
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
            st.session = Some(path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            return Ok(Some(0));
        };
        st.session = Some(meta.id.clone());
        if meta.subagent {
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
    use serde_json::{json, Value};
    use std::io::Write;
    use std::sync::Mutex;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("di-rust-{name}-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn line(ts: &str, t: &str, p: Value) -> String {
        json!({"timestamp": ts, "type": t, "payload": p}).to_string() + "\n"
    }

    fn collecting(home: &Path, started: i64) -> (Watcher, Arc<Mutex<Vec<Event>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        (Watcher::new(home, started, move |e| sink.lock().unwrap().push(e)), seen)
    }

    #[test]
    fn watcher_restores_an_open_turn_then_reads_appended_lines() {
        let home = temp("codex");
        let dir = home.join("sessions").join("2026").join("11").join("08");
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("rollout-x.jsonl");
        let meta = line("2026-01-01T00:00:00Z", "session_meta", json!({"id":"sid","cwd":"C:\\p"}));
        let open = line("2026-01-01T00:00:01Z", "event_msg", json!({"type":"task_started"}));
        fs::write(&f, format!("{meta}{open}")).unwrap();
        let (mut w, seen) = collecting(&home, now_ms());
        w.poll(true);
        let kinds: Vec<Kind> = seen.lock().unwrap().iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [Kind::SessionStart, Kind::PromptSubmitted]);

        let done = line("2026-01-01T00:00:02Z", "event_msg", json!({"type":"task_complete","last_agent_message":"ok"}));
        let partial = "{\"timestamp\":\"2026";
        let mut h = fs::OpenOptions::new().append(true).open(&f).unwrap();
        write!(h, "{done}{partial}").unwrap();
        drop(h);
        w.poll(false);
        let all = seen.lock().unwrap();
        assert_eq!(all.last().unwrap().kind, Kind::Stopped);
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn watcher_does_not_replay_a_turn_closed_before_start_and_skips_subagents() {
        let home = temp("codex2");
        let dir = home.join("sessions");
        fs::create_dir_all(&dir).unwrap();
        let closed = format!(
            "{}{}{}",
            line("2026-01-01T00:00:00Z", "session_meta", json!({"id":"a"})),
            line("2026-01-01T00:00:01Z", "event_msg", json!({"type":"task_started"})),
            line("2026-01-01T00:00:02Z", "event_msg", json!({"type":"task_complete","last_agent_message":"ok"}))
        );
        fs::write(dir.join("rollout-a.jsonl"), closed).unwrap();
        fs::write(dir.join("rollout-b.jsonl"), line("2026-01-01T00:00:00Z", "session_meta", json!({"id":"b","source":{"subagent":{}}}))).unwrap();
        let (mut w, seen) = collecting(&home, now_ms());
        w.poll(true);
        let all = seen.lock().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].kind, all[0].session.as_str()), (Kind::SessionStart, "a"));
    }
}
