//! The local hook server `127.0.0.1:<port>`: `POST /di-hook/{claude|codex}/<token>` and `POST /di-hook/app/<token>/show-settings`.

use super::hub::{Decision, Event, Kind, Permission, Provider};
use super::mapper;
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
    Ask { event: Event, permission: Permission, answer: Sender<Decision> },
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

/// `127.0.0.1:port`, minimal HTTP/1.1, one request per connection. False if the port is taken: the island then runs without hooks.
pub fn start(port: u16, token: String, link: Link, timeout: Duration) -> bool {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else { return false };
    serve_on(listener, token, link, timeout);
    true
}

/// Accepts on `listener` in a background thread (tests bind port 0).
pub fn serve_on(listener: TcpListener, token: String, link: Link, timeout: Duration) {
    let token: &'static str = Box::leak(token.into_boxed_str());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let link = link.clone();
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
    if event.kind != Kind::PermissionRequested {
        link.send(Inbound::Hook(event)); // queued before we answer: the hub sees events in arrival order
        return Ok((200, ""));
    }
    Ok((200, mapper::permission_response(ask(stream, event, link, timeout))))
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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_check_token_and_method() {
        assert_eq!(route("POST", "/di-hook/claude/tok", "tok"), (Some(Route::Hook(Provider::Claude)), 200));
        assert_eq!(route("POST", "/di-hook/codex/tok?x=1", "tok"), (Some(Route::Hook(Provider::Codex)), 200));
        assert_eq!(route("POST", "/di-hook/app/tok/show-settings", "tok"), (Some(Route::ShowSettings), 200));
        assert_eq!(route("POST", "/di-hook/app/bad/show-settings", "tok").1, 403);
        assert_eq!(route("POST", "/di-hook/claude/bad", "tok").1, 403);
        assert_eq!(route("GET", "/di-hook/claude/tok", "tok").1, 405);
        assert_eq!(route("POST", "/other", "tok").1, 404);
    }

    #[test]
    fn show_settings_route_reaches_the_ui_thread_on_an_ephemeral_port() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        serve_on(listener, "tok".into(), Link::new(move |m| _ = tx.lock().unwrap().send(matches!(m, Inbound::ShowSettings))), Duration::from_secs(1));
        let post = |path: &str| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            write!(s, "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n").unwrap();
            let mut reply = String::new();
            s.read_to_string(&mut reply).unwrap();
            reply
        };
        assert!(post("/di-hook/app/bad/show-settings").starts_with("HTTP/1.1 403"));
        assert!(rx.try_recv().is_err());
        assert!(post("/di-hook/app/tok/show-settings").starts_with("HTTP/1.1 200"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(true));
    }

}
