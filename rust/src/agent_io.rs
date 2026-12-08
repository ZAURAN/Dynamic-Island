//! The agents' outside world: shared settings, the local hook server, Codex rollout files, hook entries in the agents' configs.

use crate::agents::{self, Decision, Event, Kind, Permission, Provider};
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_AGENTS: u32 = WM_APP + 2;
pub const CODEX_TRUST_HINT: &str = "В Codex один раз выполните /hooks и доверьте хук Dynamic Island.";

const MARKER: &str = "/di-hook/";
const MAX_BODY: usize = 1024 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const READ_LIMIT: Duration = Duration::from_secs(10);
const PERMISSION_CURL_SEC: u32 = 320;
const PERMISSION_TIMEOUT_SEC: u32 = 330;
const DEFAULT_PORT: u16 = 47823;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Marshals worker-thread news to the UI thread.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Inbound>,
    hwnd: isize,
}

impl Link {
    pub fn new(tx: Sender<Inbound>, hwnd: HWND) -> Self {
        Self { tx, hwnd: hwnd.0 as isize }
    }

    pub fn send_file(&self, e: Event) {
        self.send(Inbound::File(e));
    }

    fn send(&self, m: Inbound) {
        if self.tx.send(m).is_ok() {
            unsafe { _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_AGENTS, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub enum Inbound {
    Hook(Event),
    File(Event),
    Ask { event: Event, permission: Permission, answer: Sender<Decision> },
    Cancel(u64),
}

// ───────── paths and settings (the same files the C# version uses) ─────────

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub data_dir: Option<PathBuf>,
    pub claude_settings: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub port: Option<u16>,
    pub connect_claude: bool,
    pub connect_codex: bool,
    pub disconnect_all: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Self {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--data-dir" => o.data_dir = it.next().map(PathBuf::from),
                "--claude-settings" => o.claude_settings = it.next().map(PathBuf::from),
                "--codex-home" => o.codex_home = it.next().map(PathBuf::from),
                "--port" => o.port = it.next().and_then(|p| p.parse().ok()),
                "--connect-claude" => o.connect_claude = true,
                "--connect-codex" => o.connect_codex = true,
                "--disconnect-all" => o.disconnect_all = true,
                _ => {}
            }
        }
        o
    }

    fn sandboxed(&self) -> bool {
        self.data_dir.is_some()
    }

    fn home() -> PathBuf {
        PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
    }

    fn settings_file(&self) -> PathBuf {
        let dir = self.data_dir.clone().unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DynamicIsland"));
        dir.join("settings.json")
    }

    pub fn claude_settings_path(&self) -> PathBuf {
        self.claude_settings.clone().unwrap_or_else(|| Self::home().join(".claude").join("settings.json"))
    }

    pub fn codex_home_path(&self) -> PathBuf {
        self.codex_home.clone().or_else(|| std::env::var_os("CODEX_HOME").map(PathBuf::from)).unwrap_or_else(|| Self::home().join(".codex"))
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub token: String,
    pub port: u16,
    pub approvals_in_island: bool,
    pub approval_timeout: Duration,
    pub agents_on: bool,
}

fn is_token(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn new_token() -> String {
    let mut bytes = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().expect("system RNG");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_settings(path: &Path) -> Option<Map<String, Value>> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).ok(),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(Map::new()),
        Err(_) => None,
    }
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("dynamic-island.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        _ = fs::remove_file(&tmp);
    })
}

fn update_settings(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) {
    // an unreadable settings file is never overwritten
    if let Some(mut map) = read_settings(path) {
        change(&mut map);
        if let Ok(text) = serde_json::to_string_pretty(&map) {
            _ = write_atomic(path, &text);
        }
    }
}

/// Reads the shared settings; a missing token is generated and saved, as the C# version does on first load.
pub fn load_config(o: &Options) -> Config {
    let file = o.settings_file();
    let map = read_settings(&file).unwrap_or_default();
    let token = match map.get("hookToken").and_then(Value::as_str).filter(|t| is_token(t)) {
        Some(t) => t.to_string(),
        None => {
            let t = new_token();
            let saved = t.clone();
            update_settings(&file, move |m| {
                m.insert("hookToken".into(), Value::String(saved));
            });
            t
        }
    };
    let saved_port = map.get("hookPort").and_then(Value::as_u64).filter(|p| (1024..=65535).contains(p)).map_or(DEFAULT_PORT, |p| p as u16);
    Config {
        token,
        port: o.port.unwrap_or(saved_port),
        approvals_in_island: map.get("approvalsInIsland").and_then(Value::as_bool).unwrap_or(true),
        approval_timeout: Duration::from_secs(map.get("approvalTimeoutSec").and_then(Value::as_u64).unwrap_or(60).clamp(15, 300)),
        agents_on: map.get("features").and_then(|f| f.get("agents")).and_then(Value::as_bool).unwrap_or(true),
    }
}

// ───────── hook server ─────────

/// `127.0.0.1:port`, minimal HTTP/1.1, one request per connection. False if the port is taken: the island then runs without hooks.
pub fn start_server(port: u16, token: String, link: Link, timeout: Duration) -> bool {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else { return false };
    let token: &'static str = Box::leak(token.into_boxed_str());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let link = link.clone();
            thread::spawn(move || serve(stream, token, link, timeout));
        }
    });
    true
}

fn serve(mut stream: TcpStream, token: &str, link: Link, timeout: Duration) {
    _ = stream.set_read_timeout(Some(READ_LIMIT));
    if let Ok((status, body)) = handle(&mut stream, token, &link, timeout) {
        _ = respond(&mut stream, status, body);
    }
}

fn respond(stream: &mut TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let kind = if body.is_empty() { "" } else { "Content-Type: application/json; charset=utf-8\r\n" };
    stream.write_all(format!("HTTP/1.1 {status} {reason}\r\n{kind}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())?;
    stream.flush()
}

fn blank_line(b: &[u8]) -> Option<usize> {
    b.windows(4).position(|w| w == b"\r\n\r\n")
}

fn same_token(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn route(method: &str, target: &str, token: &str) -> (Option<Provider>, u16) {
    let path = target.split('?').next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').collect();
    let provider = match parts.as_slice() {
        ["", "di-hook", "claude", _] => Provider::Claude,
        ["", "di-hook", "codex", _] => Provider::Codex,
        _ => return (None, 404),
    };
    if !same_token(parts[3].as_bytes(), token.as_bytes()) {
        return (None, 403);
    }
    if method != "POST" {
        return (None, 405);
    }
    (Some(provider), 200)
}

fn handle(stream: &mut TcpStream, token: &str, link: &Link, timeout: Duration) -> std::io::Result<(u16, &'static str)> {
    let started = Instant::now();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = blank_line(&buf) {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Ok((431, ""));
        }
        if started.elapsed() > READ_LIMIT {
            return Err(ErrorKind::TimedOut.into());
        }
        match stream.read(&mut chunk)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let start: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    let [method, target, version] = start.as_slice() else { return Ok((400, "")) };
    if !version.starts_with("HTTP/1.") {
        return Ok((400, ""));
    }
    let (mut length, mut expect, mut chunked) = (0usize, false, false);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        if name.trim().eq_ignore_ascii_case("content-length") {
            let Ok(n) = value.parse() else { return Ok((400, "")) };
            length = n;
        } else if name.trim().eq_ignore_ascii_case("expect") {
            expect = value.eq_ignore_ascii_case("100-continue");
        } else if name.trim().eq_ignore_ascii_case("transfer-encoding") {
            chunked = true;
        }
    }
    if chunked {
        return Ok((400, ""));
    }
    if length > MAX_BODY {
        return Ok((413, ""));
    }
    let (provider, status) = route(method, target, token);
    if status != 200 && expect {
        return Ok((status, ""));
    }
    if expect {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = buf[head_end + 4..].to_vec();
    body.truncate(length);
    while body.len() < length {
        if started.elapsed() > READ_LIMIT {
            return Err(ErrorKind::TimedOut.into());
        }
        let want = (length - body.len()).min(chunk.len());
        match stream.read(&mut chunk[..want])? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => body.extend_from_slice(&chunk[..n]),
        }
    }
    let Some(provider) = provider else { return Ok((status, "")) };
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else { return Ok((400, "")) };
    if !payload.is_object() {
        return Ok((400, ""));
    }
    let Some(event) = agents::map_hook(provider, &payload, now_ms()) else { return Ok((200, "")) };
    if event.kind != Kind::PermissionRequested {
        link.send(Inbound::Hook(event)); // queued before we answer: the hub sees events in arrival order
        return Ok((200, ""));
    }
    Ok((200, agents::permission_response(ask(stream, event, link, timeout))))
}

/// Waits for the user. The hook gives up (timeout, Esc) by closing the connection: then the island stops asking too.
fn ask(stream: &mut TcpStream, event: Event, link: &Link, timeout: Duration) -> Decision {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let tool = event.tool.clone().unwrap_or_default();
    let permission = Permission {
        request_id: id,
        provider: event.provider,
        session: event.session.clone(),
        action: event.action.clone().unwrap_or_else(|| tool.clone()),
        tool,
        at: event.at,
        cwd: event.cwd.clone(),
    };
    let (answer, rx) = mpsc::channel();
    link.send(Inbound::Ask { event, permission, answer });
    let deadline = Instant::now() + timeout;
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(d) => return d,
            Err(RecvTimeoutError::Disconnected) => return Decision::Terminal,
            Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline || closed(stream) => {
                link.send(Inbound::Cancel(id));
                return Decision::Terminal;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn closed(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return true;
    }
    let gone = match stream.peek(&mut [0u8; 1]) {
        Ok(0) => true,
        Ok(_) => false,
        Err(e) => e.kind() != ErrorKind::WouldBlock,
    };
    _ = stream.set_nonblocking(false);
    gone
}

// ───────── hook entries in the agents' configs ─────────

pub struct HookEntry {
    event: &'static str,
    matcher: Option<&'static str>,
    command: String,
    command_windows: Option<String>,
    timeout: u32,
}

/// curl posts the hook's stdin JSON to the island; `; exit 0` keeps the agent unaffected when the island is off.
/// `drop_reply` keeps stdout empty, so whoever holds the port while the island is off cannot answer for the user.
fn hook_command(port: u16, token: &str, provider: &str, max_sec: u32, drop_reply: bool) -> String {
    let out = if drop_reply { "-o NUL " } else { "" };
    format!("curl.exe -s {out}--connect-timeout 1 -m {max_sec} --data-binary \"@-\" http://127.0.0.1:{port}/di-hook/{provider}/{token} ; exit 0")
}

pub fn claude_hooks(port: u16, token: &str) -> Vec<HookEntry> {
    let quick = |event, matcher| HookEntry { event, matcher, command: hook_command(port, token, "claude", 2, true), command_windows: None, timeout: 5 };
    vec![
        quick("SessionStart", None),
        quick("UserPromptSubmit", None),
        quick("PreToolUse", Some("*")),
        quick("PostToolUse", Some("*")),
        quick("Notification", None),
        quick("Stop", None),
        quick("SessionEnd", None),
        HookEntry { event: "PermissionRequest", matcher: Some("*"), command: hook_command(port, token, "claude", PERMISSION_CURL_SEC, false), command_windows: None, timeout: PERMISSION_TIMEOUT_SEC },
    ]
}

/// Only PermissionRequest: Codex activity comes from rollout files. The Windows form goes through cmd so the exit is always 0.
pub fn codex_hooks(port: u16, token: &str) -> Vec<HookEntry> {
    let url = format!("http://127.0.0.1:{port}/di-hook/codex/{token}");
    let windows = format!("cmd.exe /d /c \"curl.exe -s --connect-timeout 1 -m {PERMISSION_CURL_SEC} --data-binary @- {url} & exit /b 0\"");
    vec![HookEntry { event: "PermissionRequest", matcher: Some("*"), command: hook_command(port, token, "codex", PERMISSION_CURL_SEC, false), command_windows: Some(windows), timeout: PERMISSION_TIMEOUT_SEC }]
}

/// Walks the document and fails on a repeated object key, which a plain parse would silently collapse and a rewrite would lose.
struct NoDuplicates;

impl<'de> DeserializeSeed<'de> for NoDuplicates {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(NoDuplicates)
    }
}

impl<'de> Visitor<'de> for NoDuplicates {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        while a.next_element_seed(NoDuplicates)?.is_some() {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut keys = HashSet::new();
        while let Some(k) = a.next_key::<String>()? {
            if !keys.insert(k.clone()) {
                return Err(serde::de::Error::custom(format!("повторяется ключ «{k}»")));
            }
            a.next_value_seed(NoDuplicates)?;
        }
        Ok(())
    }
}

/// None = no file. An error means the file must not be overwritten.
fn read_hooks_file(path: &Path) -> Result<Option<Map<String, Value>>, String> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Не удалось прочитать {}: {e}", path.display())),
    };
    let text = String::from_utf8(bytes).map_err(|_| format!("Файл {} — не UTF-8; файл не изменён.", path.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    let bad = |e: serde_json::Error| format!("Файл {} — не корректный JSON (строка {}): {e}. Исправьте его; файл не изменён.", path.display(), e.line());
    NoDuplicates.deserialize(&mut serde_json::Deserializer::from_str(text)).map_err(bad)?;
    let Value::Object(root) = serde_json::from_str(text).map_err(bad)? else {
        return Err(format!("Файл {} должен содержать JSON-объект; файл не изменён.", path.display()));
    };
    if root.get("hooks").is_some_and(|h| !h.is_object()) {
        return Err(format!("В файле {} поле «hooks» имеет неожиданный вид; файл не изменён.", path.display()));
    }
    Ok(Some(root))
}

fn is_ours(v: &Value) -> bool {
    ["command", "commandWindows"].iter().any(|k| v.get(k).and_then(Value::as_str).is_some_and(|s| s.contains(MARKER)))
}

/// Drops our commands and the groups they leave empty; returns the events it changed.
fn remove_ours(hooks: &mut Map<String, Value>) -> Vec<String> {
    let mut touched = Vec::new();
    for (event, value) in hooks.iter_mut() {
        let Some(groups) = value.as_array_mut() else { continue };
        let mut changed = false;
        groups.retain_mut(|g| {
            let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let n = list.len();
            list.retain(|h| !is_ours(h));
            changed |= list.len() != n;
            list.len() == n || !list.is_empty()
        });
        if changed {
            touched.push(event.clone());
        }
    }
    touched
}

fn prune(root: &mut Map<String, Value>, touched: &[String]) {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    for event in touched {
        if hooks.get(event).and_then(Value::as_array).is_some_and(Vec::is_empty) {
            hooks.shift_remove(event); // shift keeps the user's key order
        }
    }
    if hooks.is_empty() {
        root.shift_remove("hooks");
    }
}

fn backup_path(full: &Path) -> PathBuf {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let name = full.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut bak = full.with_file_name(format!("{name}.dynamic-island-{stamp}.bak"));
    let mut i = 2;
    while bak.exists() {
        bak = full.with_file_name(format!("{name}.dynamic-island-{stamp}-{i}.bak"));
        i += 1;
    }
    bak
}

fn write_hooks_file(path: &Path, root: &Map<String, Value>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Не удалось записать {}: {e}", path.display());
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    // a symlinked config (dotfiles) stays a link: back up and replace the file it points to
    let full = if is_link { fs::canonicalize(path).map_err(failed)? } else { path.to_path_buf() };
    if full.exists() {
        fs::copy(&full, backup_path(&full)).map_err(failed)?;
    }
    let text = serde_json::to_string_pretty(root).map_err(|e| e.to_string())? + "\n";
    write_atomic(&full, &text).map_err(failed)
}

/// Replaces our entries with `entries`, leaving everything else in the file as it was.
pub fn install_hooks(path: &Path, entries: &[HookEntry]) -> Result<(), String> {
    let mut root = read_hooks_file(path)?.unwrap_or_default();
    let hooks = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut().expect("checked by read_hooks_file");
    let touched = remove_ours(hooks);
    for e in entries {
        let groups = hooks.entry(e.event).or_insert_with(|| json!([])).as_array_mut().ok_or_else(|| format!("В {} раздел hooks.{} имеет неожиданный вид — исправьте его вручную.", path.display(), e.event))?;
        let mut command = Map::new();
        command.insert("type".into(), json!("command"));
        command.insert("command".into(), json!(e.command));
        if let Some(w) = &e.command_windows {
            command.insert("commandWindows".into(), json!(w));
        }
        command.insert("timeout".into(), json!(e.timeout));
        let mut group = Map::new();
        if let Some(m) = e.matcher {
            group.insert("matcher".into(), json!(m));
        }
        group.insert("hooks".into(), json!([command]));
        groups.push(Value::Object(group));
    }
    prune(&mut root, &touched);
    write_hooks_file(path, &root)
}

/// Removes only our entries. No file or none of ours: no write.
pub fn uninstall_hooks(path: &Path) -> Result<(), String> {
    let Some(mut root) = read_hooks_file(path)? else { return Ok(()) };
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else { return Ok(()) };
    let touched = remove_ours(hooks);
    if touched.is_empty() {
        return Ok(());
    }
    prune(&mut root, &touched);
    write_hooks_file(path, &root)
}

/// `--connect-*` / `--disconnect-all`. Without an explicit path a sandboxed run leaves the real agent configs alone.
pub fn apply_command_line(o: &Options, c: &Config) -> Vec<String> {
    let mut problems = Vec::new();
    let file = o.settings_file();
    let flag = |name: &'static str, on: bool| update_settings(&file, move |m| {
        m.insert(name.into(), Value::Bool(on));
    });
    let codex_file = o.codex_home_path().join("hooks.json");
    if !o.sandboxed() || o.claude_settings.is_some() {
        let path = o.claude_settings_path();
        if o.disconnect_all {
            match uninstall_hooks(&path) {
                Ok(()) => flag("claudeConnected", false),
                Err(e) => problems.push(e),
            }
        } else if o.connect_claude {
            match install_hooks(&path, &claude_hooks(c.port, &c.token)) {
                Ok(()) => flag("claudeConnected", true),
                Err(e) => problems.push(e),
            }
        }
    }
    if !o.sandboxed() || o.codex_home.is_some() {
        if o.disconnect_all {
            match uninstall_hooks(&codex_file) {
                Ok(()) => flag("codexApprovalsConnected", false),
                Err(e) => problems.push(e),
            }
        } else if o.connect_codex {
            match install_hooks(&codex_file, &codex_hooks(c.port, &c.token)) {
                Ok(()) => flag("codexApprovalsConnected", true),
                Err(e) => problems.push(e),
            }
        }
    }
    problems
}

// ───────── Codex rollout files ─────────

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

    pub fn spawn(mut self) {
        thread::spawn(move || {
            let mut tick = 0u32;
            loop {
                self.poll(tick % FULL_SCAN_EVERY == 0);
                tick = tick.wrapping_add(1);
                thread::sleep(POLL_EVERY);
            }
        });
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
        let events: Vec<Event> = lines.iter().filter_map(|l| agents::parse_rollout(l, &session, now)).collect();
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
        let Some(meta) = agents::read_meta(line) else {
            // not a session_meta first line: id from the file name, read everything
            st.session = Some(path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            return Ok(Some(0));
        };
        st.session = Some(meta.id.clone());
        if meta.subagent {
            st.skip = true;
            return Ok(Some(nl as u64 + 1));
        }
        if let Some(mut start) = agents::parse_rollout(line, &meta.id, now) {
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
    use std::sync::{Arc, Mutex};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("di-rust-{name}-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_keeps_foreign_content_and_order_and_uninstall_restores_it() {
        let d = temp("hooks");
        let f = d.join("settings.json");
        let original = r#"{"zeta":1,"hooks":{"Stop":[{"hooks":[{"type":"command","command":"mine"}]}]},"alpha":"Привет"}"#;
        fs::write(&f, original).unwrap();
        install_hooks(&f, &claude_hooks(47823, "abc")).unwrap();
        let text = fs::read_to_string(&f).unwrap();
        assert!(text.find("zeta").unwrap() < text.find("alpha").unwrap());
        assert!(text.contains("Привет") && text.contains("mine") && text.contains("/di-hook/claude/abc"));
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"].as_object().unwrap().len(), 8);

        install_hooks(&f, &claude_hooks(47823, "new")).unwrap();
        let again: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(again["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert!(!again.to_string().contains("/di-hook/claude/abc"));

        uninstall_hooks(&f).unwrap();
        let back: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(original).unwrap());
        let keys: Vec<&String> = back.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["zeta", "hooks", "alpha"]);
        assert!(fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".bak")));
    }

    #[test]
    fn broken_and_duplicate_key_files_are_refused_untouched() {
        let d = temp("bad");
        for (name, body) in [("a.json", "{not json"), ("b.json", r#"{"a":1,"a":2}"#), ("c.json", r#"{"x":{"k":1,"k":2}}"#), ("d.json", "[1]"), ("e.json", r#"{"hooks":3}"#)] {
            let f = d.join(name);
            fs::write(&f, body).unwrap();
            assert!(install_hooks(&f, &claude_hooks(1, "t")).is_err(), "{name}");
            assert_eq!(fs::read_to_string(&f).unwrap(), body);
        }
    }

    #[test]
    fn hook_commands_match_the_installed_form() {
        let c = claude_hooks(47823, "T");
        assert_eq!(c[0].command, "curl.exe -s -o NUL --connect-timeout 1 -m 2 --data-binary \"@-\" http://127.0.0.1:47823/di-hook/claude/T ; exit 0");
        let p = c.iter().find(|e| e.event == "PermissionRequest").unwrap();
        assert!(!p.command.contains("-o NUL"));
        assert!(codex_hooks(1, "T")[0].command_windows.as_ref().unwrap().ends_with("& exit /b 0\""));
    }

    #[test]
    fn routes_check_token_and_method() {
        assert_eq!(route("POST", "/di-hook/claude/tok", "tok"), (Some(Provider::Claude), 200));
        assert_eq!(route("POST", "/di-hook/codex/tok?x=1", "tok"), (Some(Provider::Codex), 200));
        assert_eq!(route("POST", "/di-hook/claude/bad", "tok").1, 403);
        assert_eq!(route("GET", "/di-hook/claude/tok", "tok").1, 405);
        assert_eq!(route("POST", "/other", "tok").1, 404);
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
