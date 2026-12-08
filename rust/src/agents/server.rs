//! The local hook server `127.0.0.1:<port>`: `POST /di-hook/{claude|codex}/<token>` and `POST /di-hook/app/<token>/show-settings`.

use super::hub::{Decision, Event, Kind, Permission, Provider};
use super::mapper;
use crate::app::log;
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_PORT: u16 = 47823;
const MAX_BODY: usize = 1024 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const READ_LIMIT: Duration = Duration::from_secs(10);

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// What the server hands to the UI thread.
pub enum Inbound {
    Hook(Event),
    File(Event),
    /// A PermissionRequest: buttons until `deadline` (the server answers «terminal» then, whatever the UI thread does).
    Ask { event: Event, permission: Permission, answer: Sender<Decision>, deadline: Instant },
    Cancel(u64),
    ShowSettings,
}

/// Marshals worker-thread news to the UI thread (in the app: `Poster`; in tests: a channel).
#[derive(Clone)]
pub struct Link(Arc<dyn Fn(Inbound) + Send + Sync>);

impl Link {
    pub fn new(send: impl Fn(Inbound) + Send + Sync + 'static) -> Self {
        Self(Arc::new(send))
    }

    pub fn send(&self, m: Inbound) {
        (self.0)(m)
    }

    pub fn send_file(&self, e: Event) {
        self.send(Inbound::File(e));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Hook(Provider),
    ShowSettings,
}

/// Seconds a PermissionRequest waits for the island; read on every request, so a settings change applies to the next one.
pub type Timeout = Arc<AtomicU64>;

/// `127.0.0.1:port`, minimal HTTP/1.1, one request per connection. False if the port is taken: the island then runs without hooks.
pub fn start(port: u16, token: String, link: Link, timeout: Timeout) -> bool {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else { return false };
    serve_on(listener, token, link, timeout);
    true
}

/// Accepts on `listener` in a background thread (tests bind port 0).
pub fn serve_on(listener: TcpListener, token: String, link: Link, timeout: Timeout) {
    let token: &'static str = Box::leak(token.into_boxed_str());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (link, timeout) = (link.clone(), Duration::from_secs(timeout.load(Ordering::Relaxed)));
            thread::spawn(move || serve(stream, token, link, timeout));
        }
    });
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

fn route(method: &str, target: &str, token: &str) -> (Option<Route>, u16) {
    let path = target.split('?').next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').collect();
    let (route, given) = match parts.as_slice() {
        ["", "di-hook", "claude", t] => (Route::Hook(Provider::Claude), *t),
        ["", "di-hook", "codex", t] => (Route::Hook(Provider::Codex), *t),
        ["", "di-hook", "app", t, "show-settings"] => (Route::ShowSettings, *t),
        _ => return (None, 404),
    };
    if !same_token(given.as_bytes(), token.as_bytes()) {
        return (None, 403);
    }
    if method != "POST" {
        return (None, 405);
    }
    (Some(route), 200)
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
    let (route, status) = route(method, target, token);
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
    let provider = match route {
        None => return Ok((status, "")),
        Some(Route::ShowSettings) => {
            link.send(Inbound::ShowSettings);
            return Ok((200, ""));
        }
        Some(Route::Hook(p)) => p,
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else { return Ok((400, "")) };
    if !payload.is_object() {
        return Ok((400, ""));
    }
    let Some(event) = mapper::map_hook(provider, &payload, now_ms()) else { return Ok((200, "")) };
    if !matches!(event.kind, Kind::ToolStarted | Kind::ToolFinished) {
        log::info(format!("hook {} {:?} session={}", provider.name(), event.kind, event.session.chars().take(8).collect::<String>()));
    }
    if event.kind != Kind::PermissionRequested {
        link.send(Inbound::Hook(event)); // queued before we answer: the hub sees events in arrival order
        return Ok((200, ""));
    }
    let tool = event.tool.clone().unwrap_or_default();
    let decision = ask(stream, event, link, timeout);
    log::info(format!("permission {} {tool} → {decision:?}", provider.name()));
    Ok((200, mapper::permission_response(decision)))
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
    let deadline = Instant::now() + timeout;
    link.send(Inbound::Ask { event, permission, answer, deadline });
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::{run_shell, TOKEN};
    use crate::agents::hooks::codex_hooks;
    use crate::agents::hub::{AgentPeek, Hub, PeekOp, State};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::Mutex;

    /// The hub on its own «UI» thread, fed by the server like the app's feature (`Hub::receive`).
    struct Ui {
        port: u16,
        hub: Arc<Mutex<Hub>>,
        can_show: Arc<AtomicBool>,
        hang: Arc<Mutex<()>>,
        raised: Arc<Mutex<Vec<u64>>>,
        terminal_like: Arc<AtomicUsize>,
        settings_shown: Arc<AtomicUsize>,
    }

    fn ui(timeout: Duration) -> Ui {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel::<Inbound>();
        serve_on(listener, TOKEN.into(), Link::new(move |m| _ = tx.send(m)), Arc::new(AtomicU64::new(timeout.as_secs())));
        let u = Ui {
            port,
            hub: Arc::default(),
            can_show: Arc::new(AtomicBool::new(true)),
            hang: Arc::default(),
            raised: Arc::default(),
            terminal_like: Arc::default(),
            settings_shown: Arc::default(),
        };
        let (hub, can_show, hang, raised, terminal_like, shown) = (u.hub.clone(), u.can_show.clone(), u.hang.clone(), u.raised.clone(), u.terminal_like.clone(), u.settings_shown.clone());
        thread::spawn(move || {
            for m in rx {
                let _busy = hang.lock().unwrap();
                if matches!(m, Inbound::ShowSettings) {
                    shown.fetch_add(1, Ordering::SeqCst);
                    continue;
                }
                let mut h = hub.lock().unwrap();
                h.receive(m, can_show.load(Ordering::SeqCst));
                if h.sessions().iter().any(|s| s.state == State::WaitingPermission && s.pending.is_none()) {
                    terminal_like.fetch_add(1, Ordering::SeqCst);
                }
                for op in h.drain_peeks() {
                    if let PeekOp::Show { payload: AgentPeek::Permission(p), .. } = op {
                        raised.lock().unwrap().push(p.request_id);
                    }
                }
            }
        });
        u
    }

    impl Ui {
        fn url(&self, provider: &str, token: &str) -> String {
            format!("/di-hook/{provider}/{token}")
        }

        fn connect(&self, path: &str, body: &str) -> TcpStream {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).unwrap();
            write!(s, "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            s
        }

        /// (status code, body)
        fn post(&self, path: &str, body: &str) -> (u16, String) {
            reply(self.connect(path, body))
        }

        /// Waits up to 5 s for `f` on the hub to say yes.
        fn until(&self, f: impl Fn(&Hub) -> bool) -> bool {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(5) {
                if f(&self.hub.lock().unwrap()) {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        }

        fn next_raised(&self) -> u64 {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(5) {
                if let Some(id) = self.raised.lock().unwrap().first() {
                    return *id;
                }
                thread::sleep(Duration::from_millis(20));
            }
            panic!("no permission raised");
        }
    }

    fn reply(mut s: TcpStream) -> (u16, String) {
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        (status, text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
    }

    fn event(name: &str, extra: &str) -> String {
        format!(r#"{{"session_id":"s-1","cwd":"C:\\dev\\app","hook_event_name":"{name}"{extra}}}"#)
    }

    const PERMISSION: &str = r#","tool_name":"Bash","tool_input":{"command":"npm test"}"#;

    // ───────── HookServerTests ─────────

    #[test]
    fn event_answers_200_with_empty_body_at_once_and_reaches_the_hub() {
        let u = ui(Duration::from_secs(60));
        let started = Instant::now();
        let r = u.post(&u.url("claude", TOKEN), &event("PreToolUse", r#","tool_name":"Edit","tool_input":{"file_path":"C:\\a\\App.cs"}"#));
        assert_eq!(r, (200, String::new()));
        assert!(started.elapsed() < Duration::from_millis(1500), "{:?}", started.elapsed());
        assert!(u.until(|h| h.sessions().first().and_then(|s| s.action.as_deref()) == Some("Правит App.cs")));
    }

    #[test]
    fn codex_route_is_accepted_too() {
        let u = ui(Duration::from_secs(60));
        assert_eq!(u.post(&u.url("codex", TOKEN), &event("SessionStart", "")).0, 200);
        assert!(u.until(|h| h.sessions().first().map(|s| s.provider) == Some(Provider::Codex)));
    }

    #[test]
    fn permission_waits_for_the_island_and_returns_the_decision() {
        for (decision, behavior) in [(Decision::Allow, "allow"), (Decision::Deny, "deny")] {
            let u = ui(Duration::from_secs(60));
            let s = u.connect(&u.url("claude", TOKEN), &event("PermissionRequest", PERMISSION));
            let id = u.next_raised();
            assert_eq!(u.hub.lock().unwrap().sessions()[0].action.as_deref(), Some("Запускает npm test"));
            thread::sleep(Duration::from_millis(200));
            s.set_nonblocking(true).unwrap();
            assert!((&s).read(&mut [0u8; 1]).is_err(), "answered before the user decided");
            s.set_nonblocking(false).unwrap();
            u.hub.lock().unwrap().resolve(id, decision);
            let (status, body) = reply(s);
            let v: Value = serde_json::from_str(&body).unwrap();
            assert_eq!((status, v["hookSpecificOutput"]["hookEventName"].as_str(), v["hookSpecificOutput"]["decision"]["behavior"].as_str()), (200, Some("PermissionRequest"), Some(behavior)));
        }
    }

    #[test]
    fn permission_answered_in_the_island_never_looks_like_waiting_in_the_terminal() {
        let u = ui(Duration::from_secs(60));
        let s = u.connect(&u.url("claude", TOKEN), &event("PermissionRequest", PERMISSION));
        let id = u.next_raised();
        u.hub.lock().unwrap().resolve(id, Decision::Allow);
        reply(s);
        assert_eq!(u.terminal_like.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn permission_with_island_answers_off_or_a_hidden_island_returns_empty_at_once() {
        let u = ui(Duration::from_secs(60));
        u.can_show.store(false, Ordering::SeqCst);
        let started = Instant::now();
        assert_eq!(u.post(&u.url("claude", TOKEN), &event("PermissionRequest", PERMISSION)), (200, String::new()));
        assert!(started.elapsed() < Duration::from_millis(1500), "{:?}", started.elapsed());
        assert!(u.until(|h| h.sessions().first().map(|s| s.state) == Some(State::WaitingPermission)), "still shown as «waiting in the terminal»");
        assert!(u.raised.lock().unwrap().is_empty());
    }

    #[test]
    fn permission_is_answered_by_the_deadline_even_when_the_ui_thread_hangs() {
        let u = ui(Duration::from_secs(1)); // the app clamps to 15..300 s; the rule is the same
        let started = Instant::now();
        let (status, body) = {
            let _hang = u.hang.lock().unwrap(); // UI thread stuck
            u.post(&u.url("claude", TOKEN), &event("PermissionRequest", PERMISSION))
        };
        assert_eq!((status, body.as_str()), (200, ""), "empty = the agent's own terminal dialog");
        assert!(started.elapsed() >= Duration::from_secs(1), "cut the approval window short: {:?}", started.elapsed());
        assert!(u.until(|h| h.sessions().first().map(|s| s.state) == Some(State::WaitingPermission)));
        thread::sleep(Duration::from_millis(100));
        assert!(u.raised.lock().unwrap().is_empty(), "late UI work shows «waiting in the terminal», never buttons nobody waits for");
    }

    #[test]
    fn hook_giving_up_releases_the_island_request() {
        let u = ui(Duration::from_secs(60));
        let s = u.connect(&u.url("claude", TOKEN), &event("PermissionRequest", PERMISSION));
        u.next_raised();
        drop(s); // curl killed by the hook timeout / Esc
        assert!(u.until(|h| h.sessions().first().is_some_and(|s| s.pending.is_none())));
    }

    #[test]
    fn wrong_token_is_403_and_garbage_is_400_with_empty_bodies() {
        let u = ui(Duration::from_secs(60));
        assert_eq!(u.post(&u.url("claude", "ffffffffffffffffffffffffffffffff"), &event("Stop", "")), (403, String::new()));
        assert_eq!(u.post(&u.url("claude", TOKEN), "{not json"), (400, String::new()));
        assert_eq!(u.post("/elsewhere", "{}").0, 404);
        thread::sleep(Duration::from_millis(100));
        assert!(u.hub.lock().unwrap().is_empty());
    }

    #[test]
    fn show_settings_route_calls_back() {
        let u = ui(Duration::from_secs(60));
        assert_eq!(u.post(&format!("/di-hook/app/{TOKEN}/show-settings"), "").0, 200);
        assert_eq!(u.post("/di-hook/app/bad/show-settings", "").0, 403);
        let started = Instant::now();
        while u.settings_shown.load(Ordering::SeqCst) == 0 && started.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(u.settings_shown.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn expect_100_continue_is_answered_so_curl_does_not_stall() {
        let u = ui(Duration::from_secs(60));
        let body = event("PostToolUse", &format!(r#","tool_name":"Write","tool_input":{{"content":"{}"}}"#, "x".repeat(4000)));
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, u.port)).unwrap();
        write!(s, "POST /di-hook/claude/{TOKEN} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nExpect: 100-continue\r\n\r\n", body.len()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut first = [0u8; 25];
        s.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"HTTP/1.1 100 Continue\r\n\r\n");
        s.write_all(body.as_bytes()).unwrap();
        assert_eq!(reply(s).0, 200);
    }

    #[test]
    fn busy_port_makes_start_return_false() {
        let u = ui(Duration::from_secs(60));
        assert!(!start(u.port, TOKEN.into(), Link::new(|_| {}), Arc::default()));
    }

    #[test]
    fn route_table_checks_token_and_method() {
        assert_eq!(route("POST", "/di-hook/claude/tok", "tok"), (Some(Route::Hook(Provider::Claude)), 200));
        assert_eq!(route("POST", "/di-hook/codex/tok?x=1", "tok"), (Some(Route::Hook(Provider::Codex)), 200));
        assert_eq!(route("POST", "/di-hook/app/tok/show-settings", "tok"), (Some(Route::ShowSettings), 200));
        assert_eq!(route("GET", "/di-hook/claude/tok", "tok").1, 405);
    }

    // ───────── CodexHooksTests: the real command against the real server ─────────

    #[test]
    fn codex_permission_through_the_hook_server_gets_the_island_answer_only_after_a_click() {
        const PAYLOAD: &str = r#"{"session_id":"019a0000-0000-7000-8000-00000000c0de","turn_id":"t-1","transcript_path":null,"cwd":"C:\\Проекты\\billing","hook_event_name":"PermissionRequest","model":"gpt-5.5","permission_mode":"default","tool_name":"Bash","tool_input":{"command":"cargo test","description":"run the tests"}}"#;
        for click in [true, false] {
            let u = ui(Duration::from_secs(60));
            u.can_show.store(click, Ordering::SeqCst); // no click possible (island hidden): the server must not wait
            let command = codex_hooks(u.port, TOKEN)[0].command_windows.clone().unwrap();
            let run = thread::spawn(move || run_shell("powershell", &command, PAYLOAD));
            if click {
                let id = u.next_raised();
                {
                    let h = u.hub.lock().unwrap();
                    let s = &h.sessions()[0];
                    assert_eq!((s.provider, s.action.as_deref(), s.project().as_str()), (Provider::Codex, Some("Запускает cargo test"), "billing"));
                }
                thread::sleep(Duration::from_millis(300));
                assert!(!run.is_finished(), "answered before the click");
                u.hub.lock().unwrap().resolve(id, Decision::Allow); // what a full click on «Разрешить» does
            }
            let (exit, stdout) = run.join().unwrap();
            assert_eq!(exit, 0);
            if click {
                let v: Value = serde_json::from_str(&stdout).unwrap();
                assert_eq!((v["hookSpecificOutput"]["hookEventName"].as_str(), v["hookSpecificOutput"]["decision"]["behavior"].as_str()), (Some("PermissionRequest"), Some("allow")));
            } else {
                assert_eq!(stdout.trim(), "");
            }
        }
    }
}
