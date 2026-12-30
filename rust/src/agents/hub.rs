//! Claude Code / Codex sessions as the island tracks them: pure logic, UI thread only. Port of `Core/Agents`.

use std::collections::{HashMap, HashSet};
use super::server::Inbound;
use std::sync::mpsc::Sender;
use std::time::Instant;

pub const PRIORITY_PERMISSION: i32 = 100;
pub const PRIORITY_WORKING: i32 = 70;
pub const PRIORITY_DONE: i32 = 40;

const SILENT_LIMIT_MS: i64 = 15 * 60_000;
const DONE_LIMIT_MS: i64 = 5 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Claude,
    Codex,
}

impl Provider {
    pub fn name(self) -> &'static str {
        if self == Provider::Codex { "Codex" } else { "Claude" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Thinking,
    RunningTool,
    WaitingPermission,
    WaitingInput,
    Done,
    Error,
}

impl State {
    pub fn working(self) -> bool {
        matches!(self, State::Thinking | State::RunningTool)
    }

    fn rank(self) -> u8 {
        match self {
            State::WaitingPermission => 0,
            State::Thinking | State::RunningTool => 1,
            State::WaitingInput | State::Starting => 2,
            _ => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SessionStart,
    PromptSubmitted,
    ToolStarted,
    ToolFinished,
    PermissionRequested,
    NeedsPermissionInTerminal,
    WaitingInput,
    Stopped,
    Failed,
    TurnAborted,
    SessionEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub provider: Provider,
    pub session: String,
    pub kind: Kind,
    pub at: i64,
    pub cwd: Option<String>,
    pub tool: Option<String>,
    pub action: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Permission {
    pub request_id: u64,
    pub provider: Provider,
    pub session: String,
    pub tool: String,
    pub action: String,
    pub at: i64,
    pub cwd: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    Terminal,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub provider: Provider,
    pub cwd: Option<String>,
    pub state: State,
    pub action: Option<String>,
    pub turn_started: i64,
    pub last_event: i64,
    pub last_message: Option<String>,
    pub pending: Option<Permission>,
}

impl Session {
    /// Folder name of the working directory, else «Сессия».
    pub fn project(&self) -> String {
        let name = self.cwd.as_deref().and_then(file_name);
        name.unwrap_or("Сессия").to_string()
    }

    pub fn has_message(&self) -> bool {
        matches!(self.state, State::Done | State::Error) && self.last_message.as_deref().is_some_and(|m| !m.trim().is_empty())
    }
}

pub fn file_name(path: &str) -> Option<&str> {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    let name = trimmed.rsplit(['\\', '/']).next()?;
    (!name.is_empty()).then_some(name)
}

/// What the island should pop up, with everything it needs to draw it.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentPeek {
    Permission(Permission),
    Done { project: String, subtitle: String },
    Notice { provider: Provider, title: String, subtitle: String, warning: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PeekOp {
    Show { key: String, payload: AgentPeek, sticky: bool, priority: i32 },
    Dismiss(String),
}

struct Waiting {
    request: Permission,
    key: (Provider, String),
    answer: Sender<Decision>,
}

#[derive(Default)]
pub struct Hub {
    sessions: Vec<Session>,
    waiting: Vec<Waiting>,
    completed: Vec<(Provider, String)>,
    raised: Vec<Permission>,
    seen: HashMap<(Provider, String), State>,
    permission_peeks: HashSet<String>,
    // one Codex session reaches the hub from rollout files and from the hook; these join the two
    file_cwd: HashMap<String, Option<String>>,
    alias: HashMap<String, String>,
    // the island's own chat workspace: its sessions never show
    ignored_dirs: Vec<String>,
    ignored: HashSet<(Provider, String)>,
}

impl Hub {
    /// Waiting for permission, working, waiting for input, done; stable within a group.
    pub fn sessions(&self) -> Vec<&Session> {
        let mut v: Vec<&Session> = self.sessions.iter().collect();
        v.sort_by_key(|s| s.state.rank());
        v
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn any_working(&self) -> bool {
        self.sessions.iter().any(|s| s.state.working())
    }

    pub fn primary(&self) -> Option<&Session> {
        self.sessions().into_iter().next()
    }

    pub fn presence(&self) -> i32 {
        let any = |f: fn(State) -> bool| self.sessions.iter().any(|s| f(s.state));
        if any(|s| s == State::WaitingPermission) {
            PRIORITY_PERMISSION
        } else if any(State::working) {
            PRIORITY_WORKING
        } else if any(|s| matches!(s, State::WaitingInput | State::Done | State::Error)) {
            PRIORITY_DONE
        } else {
            0
        }
    }

    fn find(&self, provider: Provider, id: &str) -> Option<usize> {
        self.sessions.iter().position(|s| s.provider == provider && s.id == id)
    }

    fn insert(&mut self, provider: Provider, id: &str, state: State, at: i64) -> usize {
        self.sessions.push(Session { id: id.to_string(), provider, cwd: None, state, action: None, turn_started: at, last_event: 0, last_message: None, pending: None });
        self.sessions.len() - 1
    }

    pub fn apply(&mut self, e: Event) {
        self.apply_inner(e);
        self.fold_duplicates();
    }

    fn apply_inner(&mut self, e: Event) {
        if e.session.is_empty() || self.ignored.contains(&(e.provider, e.session.clone())) {
            return;
        }
        let found = self.find(e.provider, &e.session);
        if e.cwd.as_deref().is_some_and(|c| self.is_ignored_dir(c)) {
            self.ignored.insert((e.provider, e.session.clone()));
            if let Some(i) = found {
                self.remove(i);
            }
            return;
        }
        if e.kind == Kind::SessionEnd {
            if let Some(i) = found {
                self.remove(i);
            }
            return;
        }
        let i = found.unwrap_or_else(|| self.insert(e.provider, &e.session, State::Starting, e.at));
        if e.cwd.is_some() {
            self.sessions[i].cwd = e.cwd.clone();
        }
        let s = &mut self.sessions[i];
        s.last_event = s.last_event.max(e.at);
        let new_turn = !s.state.working() && s.state != State::WaitingPermission;
        let key = (e.provider, e.session.clone());
        match e.kind {
            Kind::PromptSubmitted => {
                self.release(&key);
                let s = &mut self.sessions[i];
                (s.state, s.turn_started, s.action, s.last_message) = (State::Thinking, e.at, None, None);
            }
            Kind::ToolStarted => {
                if new_turn {
                    s.turn_started = e.at;
                }
                if s.pending.is_none() {
                    s.state = State::RunningTool;
                }
                s.action = e.action.or(e.tool).or(s.action.take());
            }
            Kind::ToolFinished => {
                if new_turn {
                    s.turn_started = e.at;
                }
                // The tool ran, so its request was answered elsewhere (app, terminal) while the hook still waits.
                // ponytail: matched by tool name; a parallel call of the same tool may release it early.
                let answered: Vec<u64> = self.waiting.iter()
                    .filter(|w| w.key == key && e.tool.as_deref() == Some(w.request.tool.as_str()))
                    .map(|w| w.request.request_id).collect();
                for id in answered {
                    self.resolve(id, Decision::Terminal);
                }
                let s = &mut self.sessions[i];
                if s.pending.is_none() {
                    s.state = State::Thinking;
                }
            }
            Kind::PermissionRequested | Kind::NeedsPermissionInTerminal => {
                if new_turn {
                    s.turn_started = e.at;
                }
                s.state = State::WaitingPermission;
                if e.action.is_some() {
                    s.action = e.action;
                }
            }
            Kind::WaitingInput => {
                if s.pending.is_none() {
                    s.state = State::WaitingInput;
                }
            }
            Kind::Stopped => {
                self.release(&key);
                let s = &mut self.sessions[i];
                (s.state, s.action, s.last_message) = (State::Done, None, e.message);
                self.completed.push(key);
            }
            Kind::Failed => {
                self.release(&key);
                let s = &mut self.sessions[i];
                s.state = State::Error;
                s.action = None;
                if e.message.is_some() {
                    s.last_message = e.message;
                }
            }
            Kind::TurnAborted => {
                self.release(&key);
                let s = &mut self.sessions[i];
                (s.state, s.action) = (State::WaitingInput, Some("Прервано".to_string()));
            }
            Kind::SessionStart | Kind::SessionEnd => {}
        }
    }

    /// Shows the request; `answer` gets the decision. A second request of a session waits until the first is answered.
    pub fn request_permission(&mut self, p: Permission, answer: Sender<Decision>) {
        let key = (p.provider, p.session.clone());
        if self.ignored.contains(&key) {
            _ = answer.send(Decision::Terminal);
            return;
        }
        let i = self.find(p.provider, &p.session).unwrap_or_else(|| self.insert(p.provider, &p.session, State::Starting, p.at));
        let s = &mut self.sessions[i];
        if s.cwd.is_none() {
            s.cwd = p.cwd.clone();
        }
        s.last_event = s.last_event.max(p.at);
        let show = s.pending.is_none();
        self.waiting.push(Waiting { request: p.clone(), key, answer });
        if show {
            self.show(i, p);
        }
        self.fold_duplicates();
    }

    fn show(&mut self, i: usize, p: Permission) {
        let s = &mut self.sessions[i];
        s.state = State::WaitingPermission;
        s.action = Some(p.action.clone());
        s.pending = Some(p.clone());
        self.raised.push(p);
    }

    /// Answers one request: a click answers exactly the request that was on screen, never a later one.
    pub fn resolve(&mut self, request_id: u64, d: Decision) {
        let Some(n) = self.waiting.iter().position(|w| w.request.request_id == request_id) else { return };
        let w = self.waiting.remove(n);
        _ = w.answer.send(d);
        let Some(i) = self.find(w.key.0, &w.key.1) else { return };
        if self.sessions[i].pending.as_ref().map(|p| p.request_id) != Some(request_id) {
            return; // a queued one ended: what is on screen stays
        }
        let s = &mut self.sessions[i];
        s.pending = None;
        if s.state == State::WaitingPermission {
            match d {
                Decision::Allow => s.state = State::RunningTool,
                Decision::Deny => s.state = State::Thinking,
                Decision::Terminal => {} // the agent now asks in its terminal
            }
        }
        if let Some(next) = self.waiting.iter().find(|x| x.key == w.key).map(|x| x.request.clone()) {
            self.show(i, next);
        }
    }

    /// Sessions in `cwd` or below never show (the island's own chat workspace); ones already there leave.
    pub fn ignore_cwd(&mut self, cwd: &str) {
        let dir = normalize(cwd);
        if dir.is_empty() || self.ignored_dirs.contains(&dir) {
            return;
        }
        self.ignored_dirs.push(dir);
        let gone: Vec<(Provider, String)> = self.sessions.iter().filter(|s| s.cwd.as_deref().is_some_and(|c| self.is_ignored_dir(c))).map(|s| (s.provider, s.id.clone())).collect();
        for key in gone {
            if let Some(i) = self.find(key.0, &key.1) {
                self.remove(i);
            }
            self.ignored.insert(key);
        }
    }

    fn is_ignored_dir(&self, cwd: &str) -> bool {
        let dir = normalize(cwd);
        self.ignored_dirs.iter().any(|d| dir == *d || dir.strip_prefix(d.as_str()).is_some_and(|rest| rest.starts_with('\\')))
    }

    /// The hook server's news, on the UI thread. A permission gets buttons only when `can_show` (the island is on screen and
    /// answers in the island are on) and the hook still waits; else the agent asks in its terminal and the row says so.
    pub fn receive(&mut self, m: Inbound, can_show: bool) {
        match m {
            Inbound::Ask { event, permission, answer, deadline } => {
                if can_show && Instant::now() < deadline {
                    self.request_permission(permission, answer);
                } else {
                    self.apply(event);
                    _ = answer.send(Decision::Terminal);
                }
            }
            Inbound::Hook(e) => self.apply(e),
            Inbound::File(e) => self.apply_from_file(e),
            Inbound::Cancel(id) => self.resolve(id, Decision::Terminal),
            Inbound::ShowSettings => {}
        }
    }

    /// Working or waiting with no event for 15 min: crashed without Stop. Done or failed: 5 min.
    pub fn sweep(&mut self, now: i64) -> bool {
        let before = self.sessions.len();
        let gone: Vec<(Provider, String)> = self
            .sessions
            .iter()
            .filter(|s| s.pending.is_none() && now - s.last_event >= if matches!(s.state, State::Done | State::Error) { DONE_LIMIT_MS } else { SILENT_LIMIT_MS })
            .map(|s| (s.provider, s.id.clone()))
            .collect();
        for (p, id) in gone {
            if let Some(i) = self.find(p, &id) {
                self.remove(i);
            }
        }
        self.sessions.len() != before
    }

    fn release(&mut self, key: &(Provider, String)) {
        self.waiting.retain(|w| {
            if w.key == *key {
                _ = w.answer.send(Decision::Terminal);
                return false;
            }
            true
        });
        if let Some(i) = self.find(key.0, &key.1) {
            self.sessions[i].pending = None;
        }
    }

    fn remove(&mut self, i: usize) {
        let key = (self.sessions[i].provider, self.sessions[i].id.clone());
        self.release(&key);
        if let Some(i) = self.find(key.0, &key.1) {
            self.sessions.remove(i);
        }
    }

    // ───────── Codex: one session, two sources ─────────

    /// A rollout event, under the id of the session it belongs to.
    pub fn apply_from_file(&mut self, mut e: Event) {
        if e.cwd.is_some() || !self.file_cwd.contains_key(&e.session) {
            let known = self.file_cwd.get(&e.session).cloned().flatten();
            self.file_cwd.insert(e.session.clone(), e.cwd.clone().or(known));
        }
        e.session = self.target(&e.session);
        self.apply(e);
    }

    fn target(&mut self, file_id: &str) -> String {
        if let Some(joined) = self.alias.get(file_id) {
            return joined.clone();
        }
        if self.find(Provider::Codex, file_id).is_some() {
            return file_id.to_string();
        }
        let cwd = self.file_cwd.get(file_id).cloned().flatten();
        let hook: Vec<String> = self.hook_born().into_iter().filter(|s| same_dir(s.cwd.as_deref(), cwd.as_deref())).map(|s| s.id.clone()).collect();
        if let [only] = hook.as_slice() {
            self.alias.insert(file_id.to_string(), only.clone());
            return only.clone();
        }
        file_id.to_string()
    }

    // ponytail: «hook-born» = an id no rollout event used yet; a hook that beats its own file's discovery (under 2 s) could fold another session of the same folder
    fn hook_born(&self) -> Vec<&Session> {
        self.sessions
            .iter()
            .filter(|s| s.provider == Provider::Codex && s.cwd.is_some() && !self.file_cwd.contains_key(&s.id) && !self.alias.values().any(|v| *v == s.id))
            .collect()
    }

    /// A hook-born session appeared next to a file session of its folder: the file session folds into it.
    fn fold_duplicates(&mut self) {
        let mut folded = Vec::new();
        for hook in self.hook_born() {
            let twins: Vec<&Session> = self
                .sessions
                .iter()
                .filter(|s| s.provider == Provider::Codex && self.file_cwd.contains_key(&s.id) && !self.alias.contains_key(&s.id) && same_dir(s.cwd.as_deref(), hook.cwd.as_deref()))
                .collect();
            if let [twin] = twins.as_slice() {
                folded.push((twin.id.clone(), hook.id.clone()));
            }
        }
        for (id, hook) in folded {
            self.alias.insert(id.clone(), hook);
            if let Some(i) = self.find(Provider::Codex, &id) {
                self.remove(i);
            }
        }
    }

    // ───────── what to pop up ─────────

    /// Everything that should appear or leave after the changes since the last call.
    pub fn drain_peeks(&mut self) -> Vec<PeekOp> {
        let mut ops = Vec::new();
        let mut seen = HashMap::new();
        for s in self.sessions() {
            let key = (s.provider, s.id.clone());
            let was = self.seen.get(&key).copied();
            seen.insert(key, s.state);
            if was == Some(s.state) {
                continue;
            }
            let id = format!("{}:{}", s.provider.name(), s.id);
            if s.state == State::WaitingInput {
                let subtitle = if s.action.as_deref() == Some("Прервано") { "Ход прерван".to_string() } else { format!("{} ждёт ответа", s.provider.name()) };
                ops.push(notice(s, format!("agents-input:{id}"), format!("Ждёт тебя · {}", s.project()), subtitle, false));
            } else if s.state == State::WaitingPermission && s.pending.is_none() {
                let subtitle = format!("Ответьте в терминале{}", s.action.as_deref().map(|a| format!(": {a}")).unwrap_or_default());
                ops.push(notice(s, format!("agents-terminal:{id}"), format!("Нужно разрешение · {}", s.project()), subtitle, true));
            }
        }
        self.seen = seen;

        let live: HashSet<String> = self.sessions.iter().filter_map(|s| s.pending.as_ref()).map(permission_key).collect();
        let gone: Vec<String> = self.permission_peeks.iter().filter(|k| !live.contains(*k)).cloned().collect();
        for key in gone {
            self.permission_peeks.remove(&key);
            ops.push(PeekOp::Dismiss(key));
        }
        for (provider, id) in std::mem::take(&mut self.completed) {
            if let Some(s) = self.sessions.iter().find(|s| s.provider == provider && s.id == id) {
                let subtitle = s.last_message.as_deref().and_then(first_line).unwrap_or_else(|| format!("{} закончил", provider.name()));
                ops.push(PeekOp::Show {
                    key: format!("agents-done:{}:{id}", provider.name()),
                    payload: AgentPeek::Done { project: s.project(), subtitle },
                    sticky: false,
                    priority: PRIORITY_DONE,
                });
            }
        }
        for p in std::mem::take(&mut self.raised) {
            let key = permission_key(&p);
            if live.contains(&key) && self.permission_peeks.insert(key.clone()) {
                ops.push(PeekOp::Show { key, payload: AgentPeek::Permission(p), sticky: true, priority: PRIORITY_PERMISSION });
            }
        }
        ops
    }
}

fn notice(s: &Session, key: String, title: String, subtitle: String, warning: bool) -> PeekOp {
    PeekOp::Show {
        key,
        payload: AgentPeek::Notice { provider: s.provider, title, subtitle, warning },
        sticky: false,
        priority: if warning { PRIORITY_PERMISSION } else { PRIORITY_DONE },
    }
}

fn permission_key(p: &Permission) -> String {
    format!("agents-perm:{}", p.request_id)
}

fn first_line(text: &str) -> Option<String> {
    text.split('\n').map(|l| l.trim().trim_start_matches(['#', '*', '>', '-', ' '])).find(|l| !l.is_empty()).map(str::to_string)
}

/// Absolute, backslashes, no trailing one, lower case (Windows paths compare case-insensitively).
pub(crate) fn normalize(path: &str) -> String {
    let p = path.trim();
    if p.is_empty() {
        return String::new();
    }
    let full = std::path::absolute(p).map_or_else(|_| p.to_string(), |a| a.to_string_lossy().into_owned());
    full.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn same_dir(a: Option<&str>, b: Option<&str>) -> bool {
    let norm = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    matches!((a, b), (Some(a), Some(b)) if norm(a) == norm(b))
}



#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};

    const T0: i64 = 1_794_052_800_000; // 2026-11-07 12:00 UTC
    const MIN: i64 = 60_000;

    fn ev(id: &str, kind: Kind, at_sec: f64, cwd: Option<&str>) -> Event {
        Event { provider: Provider::Claude, session: id.into(), kind, at: T0 + (at_sec * 1000.0) as i64, cwd: cwd.map(Into::into), tool: None, action: None, message: None }
    }

    fn send(h: &mut Hub, id: &str, kind: Kind, at_sec: f64) {
        h.apply(ev(id, kind, at_sec, Some("C:\\dev\\app")));
    }

    fn perm(session: &str, request: u64) -> Permission {
        Permission { request_id: request, provider: Provider::Claude, session: session.into(), tool: "Bash".into(), action: "Запускает npm test".into(), at: T0, cwd: None }
    }

    fn ask(h: &mut Hub, p: Permission) -> Receiver<Decision> {
        let (tx, rx) = mpsc::channel();
        h.request_permission(p, tx);
        rx
    }

    fn only(h: &Hub) -> &Session {
        let all = h.sessions();
        assert_eq!(all.len(), 1, "one session");
        all[0]
    }

    /// The permission peeks raised since the last call (C# `PermissionRaised`).
    fn raised(h: &mut Hub) -> Vec<u64> {
        h.drain_peeks().into_iter().filter_map(|op| match op {
            PeekOp::Show { payload: AgentPeek::Permission(p), .. } => Some(p.request_id),
            _ => None,
        }).collect()
    }

    // ───────── AgentHubTests ─────────

    #[test]
    fn a_turn_moves_through_the_states() {
        let mut h = Hub::default();
        send(&mut h, "a", Kind::SessionStart, 0.0);
        assert_eq!((only(&h).state, only(&h).project()), (State::Starting, "app".to_string()));
        send(&mut h, "a", Kind::PromptSubmitted, 5.0);
        assert_eq!((only(&h).state, only(&h).turn_started), (State::Thinking, T0 + 5000));
        h.apply(Event { action: Some("Правит App.cs".into()), ..ev("a", Kind::ToolStarted, 6.0, Some("C:\\dev\\app")) });
        assert_eq!((only(&h).state, only(&h).action.as_deref()), (State::RunningTool, Some("Правит App.cs")));
        send(&mut h, "a", Kind::ToolFinished, 7.0);
        assert_eq!(only(&h).state, State::Thinking);
        h.drain_peeks();
        h.apply(Event { message: Some("Готово, всё зелёное".into()), ..ev("a", Kind::Stopped, 9.0, Some("C:\\dev\\app")) });
        assert_eq!((only(&h).state, only(&h).last_message.as_deref()), (State::Done, Some("Готово, всё зелёное")));
        let done: Vec<PeekOp> = h.drain_peeks();
        assert!(matches!(done.as_slice(), [PeekOp::Show { payload: AgentPeek::Done { project, subtitle }, .. }] if project == "app" && subtitle == "Готово, всё зелёное"), "{done:?}");
        send(&mut h, "a", Kind::WaitingInput, 70.0);
        assert_eq!((only(&h).state, only(&h).last_event), (State::WaitingInput, T0 + 70_000));
        send(&mut h, "a", Kind::SessionEnd, 80.0);
        assert!(h.is_empty());
    }

    #[test]
    fn sessions_are_ordered_permission_working_input_done_and_drive_presence() {
        let mut h = Hub::default();
        send(&mut h, "done", Kind::Stopped, 1.0);
        assert_eq!(h.presence(), PRIORITY_DONE);
        h.apply(ev("input", Kind::WaitingInput, 2.0, Some("C:\\dev\\b")));
        h.apply(ev("work", Kind::ToolStarted, 3.0, Some("C:\\dev\\c")));
        assert_eq!(h.presence(), PRIORITY_WORKING);
        h.apply(ev("perm", Kind::NeedsPermissionInTerminal, 4.0, Some("C:\\dev\\d")));
        let ids: Vec<&str> = h.sessions().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["perm", "work", "input", "done"]);
        assert_eq!(h.presence(), PRIORITY_PERMISSION);
        assert_eq!(h.sessions()[0].state, State::WaitingPermission);
    }

    #[test]
    fn no_sessions_no_presence() {
        assert_eq!(Hub::default().presence(), 0);
    }

    #[test]
    fn permission_resolved_by_the_user_reaches_the_caller() {
        let mut h = Hub::default();
        send(&mut h, "a", Kind::ToolStarted, 1.0);
        h.drain_peeks();
        let rx = ask(&mut h, perm("a", 1));
        assert!(rx.try_recv().is_err());
        assert_eq!(raised(&mut h), [1]);
        assert_eq!((only(&h).state, only(&h).pending.as_ref().map(|p| p.request_id)), (State::WaitingPermission, Some(1)));
        h.resolve(1, Decision::Allow);
        assert_eq!(rx.try_recv(), Ok(Decision::Allow));
        assert_eq!((only(&h).state, only(&h).pending.is_none()), (State::RunningTool, true));
    }

    #[test]
    fn a_second_request_of_the_same_session_waits_and_shows_only_after_the_first_is_answered() {
        let mut h = Hub::default();
        send(&mut h, "a", Kind::ToolStarted, 1.0);
        h.drain_peeks();
        let a = ask(&mut h, perm("a", 1));
        let b = ask(&mut h, Permission { action: "Правит B.cs".into(), ..perm("a", 2) });
        assert_eq!(only(&h).pending.as_ref().map(|p| p.request_id), Some(1), "B never replaces what the user is reading");
        assert_eq!(only(&h).action.as_deref(), Some("Запускает npm test"));
        assert_eq!(raised(&mut h), [1]);
        h.resolve(1, Decision::Allow);
        assert_eq!(a.try_recv(), Ok(Decision::Allow));
        assert!(b.try_recv().is_err());
        assert_eq!(only(&h).pending.as_ref().map(|p| p.request_id), Some(2), "now B, raised anew");
        assert_eq!((only(&h).state, only(&h).action.as_deref()), (State::WaitingPermission, Some("Правит B.cs")));
        assert_eq!(raised(&mut h), [2]);
        h.resolve(2, Decision::Deny);
        assert_eq!(b.try_recv(), Ok(Decision::Deny));
        assert!(only(&h).pending.is_none());
    }

    #[test]
    fn a_queued_request_that_times_out_goes_to_the_terminal_without_touching_the_shown_one() {
        let mut h = Hub::default();
        let a = ask(&mut h, perm("a", 1));
        let b = ask(&mut h, perm("a", 2));
        h.resolve(2, Decision::Terminal); // the server's deadline for B: Inbound::Cancel
        assert_eq!(b.try_recv(), Ok(Decision::Terminal));
        assert_eq!(only(&h).pending.as_ref().map(|p| p.request_id), Some(1));
        h.resolve(1, Decision::Allow);
        assert_eq!(a.try_recv(), Ok(Decision::Allow));
        assert!(only(&h).pending.is_none(), "B is gone, nothing to show");
    }

    #[test]
    fn permission_falls_back_to_terminal_on_timeout() {
        let mut h = Hub::default();
        let rx = ask(&mut h, perm("a", 1));
        h.resolve(1, Decision::Terminal); // timeout
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal));
        assert!(only(&h).pending.is_none());
        assert_eq!(only(&h).state, State::WaitingPermission, "the agent now asks in its terminal");
        h.resolve(1, Decision::Allow); // too late: ignored
        assert!(only(&h).pending.is_none());
        assert_eq!(only(&h).state, State::WaitingPermission);
    }

    #[test]
    fn permission_falls_back_to_terminal_on_cancel() {
        let mut h = Hub::default();
        let rx = ask(&mut h, perm("a", 1));
        h.receive(Inbound::Cancel(1), true); // the hook gave up (connection closed)
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal));
    }

    #[test]
    fn stop_while_waiting_releases_the_request() {
        let mut h = Hub::default();
        let rx = ask(&mut h, perm("a", 1));
        send(&mut h, "a", Kind::Stopped, 2.0);
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal));
        assert_eq!((only(&h).state, only(&h).pending.is_none()), (State::Done, true));
    }

    #[test]
    fn tool_finished_releases_a_request_answered_outside_the_island() {
        let mut h = Hub::default();
        let rx = ask(&mut h, perm("a", 1));
        h.apply(Event { tool: Some("Read".into()), ..ev("a", Kind::ToolFinished, 1.0, None) });
        assert!(rx.try_recv().is_err(), "another tool finishing says nothing about this request");
        assert_eq!(only(&h).pending.as_ref().map(|p| p.request_id), Some(1));
        h.apply(Event { tool: Some("Bash".into()), ..ev("a", Kind::ToolFinished, 2.0, None) });
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal), "answered in the app or terminal: the card goes away");
        assert_eq!((only(&h).state, only(&h).pending.is_none()), (State::Thinking, true));
    }

    #[test]
    fn sweep_drops_silent_sessions_after_15_minutes_and_done_after_5() {
        let mut h = Hub::default();
        send(&mut h, "work", Kind::ToolStarted, 0.0);
        h.apply(ev("input", Kind::WaitingInput, 0.0, Some("C:\\b")));
        h.apply(ev("done", Kind::Stopped, 0.0, Some("C:\\c")));
        h.sweep(T0 + 49 * MIN / 10);
        assert_eq!(h.sessions().len(), 3);
        h.sweep(T0 + 5 * MIN);
        let ids: Vec<&str> = h.sessions().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["work", "input"]);
        h.sweep(T0 + 149 * MIN / 10);
        assert_eq!(h.sessions().len(), 2);
        h.sweep(T0 + 15 * MIN);
        assert!(h.is_empty());
    }

    #[test]
    fn sessions_in_an_ignored_folder_never_appear() {
        let mut h = Hub::default();
        h.ignore_cwd("C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace\\");
        h.apply(ev("chat", Kind::SessionStart, 0.0, Some("c:\\users\\me\\appdata\\local\\dynamicisland\\Chat-Workspace")));
        h.apply(ev("chat", Kind::PromptSubmitted, 1.0, None)); // later events without cwd stay hidden
        h.apply(ev("sub", Kind::ToolStarted, 1.0, Some("C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace\\x")));
        h.apply(ev("near", Kind::ToolStarted, 1.0, Some("C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace2")));
        assert_eq!(only(&h).id, "near");
        let rx = ask(&mut h, perm("chat", 1));
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal));
        assert_eq!(only(&h).id, "near");
    }

    #[test]
    fn ignoring_a_folder_removes_sessions_already_there() {
        let mut h = Hub::default();
        h.apply(ev("a", Kind::ToolStarted, 0.0, Some("D:\\work\\ws")));
        h.ignore_cwd("D:\\work\\ws");
        assert!(h.is_empty());
    }

    #[test]
    fn same_id_from_two_providers_are_two_sessions() {
        let mut h = Hub::default();
        send(&mut h, "x", Kind::ToolStarted, 0.0);
        h.apply(Event { provider: Provider::Codex, ..ev("x", Kind::ToolStarted, 0.0, Some("C:\\dev\\app")) });
        assert_eq!(h.sessions().len(), 2);
    }

    // ───────── what pops up ─────────

    #[test]
    fn a_turn_gives_one_done_peek_and_a_waiting_session_one_notice() {
        let mut h = Hub::default();
        send(&mut h, "a", Kind::PromptSubmitted, 0.0);
        h.drain_peeks();
        h.apply(Event { message: Some("# Готово\nещё".into()), ..ev("a", Kind::Stopped, 1.0, None) });
        let ops = h.drain_peeks();
        assert!(matches!(ops.as_slice(), [PeekOp::Show { payload: AgentPeek::Done { subtitle, .. }, priority: PRIORITY_DONE, sticky: false, .. }] if subtitle == "Готово"));
        assert!(h.drain_peeks().is_empty());
        h.apply(ev("a", Kind::NeedsPermissionInTerminal, 2.0, None));
        let ops = h.drain_peeks();
        assert!(matches!(ops.as_slice(), [PeekOp::Show { payload: AgentPeek::Notice { warning: true, title, .. }, .. }] if title == "Нужно разрешение · app"));
        let (tx, _rx) = mpsc::channel();
        h.request_permission(perm("a", 7), tx);
        h.drain_peeks();
        h.resolve(7, Decision::Allow);
        assert!(h.drain_peeks().contains(&PeekOp::Dismiss("agents-perm:7".into())));
    }

    // ───────── CodexSessionJoinTests ─────────

    const REPO: &str = "C:\\Projects\\Ракета";
    const OTHER: &str = "C:\\Projects\\api";

    fn file(h: &mut Hub, id: &str, kind: Kind, sec: f64, cwd: Option<&str>) {
        h.apply_from_file(Event { provider: Provider::Codex, ..ev(id, kind, sec, cwd) });
    }

    fn hook(h: &mut Hub, id: &str, cwd: Option<&str>, sec: f64, request: u64) -> Receiver<Decision> {
        let p = Permission { provider: Provider::Codex, session: id.into(), at: T0 + (sec * 1000.0) as i64, cwd: cwd.map(Into::into), ..perm(id, request) };
        ask(h, p)
    }

    #[test]
    fn a_permission_born_session_is_named_by_the_hook_cwd() {
        let mut h = Hub::default();
        let _rx = hook(&mut h, "h1", Some(REPO), 1.0, 1);
        assert_eq!(only(&h).project(), "Ракета");
    }

    #[test]
    fn same_id_from_file_and_hook_is_one_session() {
        let mut h = Hub::default();
        file(&mut h, "s1", Kind::SessionStart, 0.0, Some(REPO));
        file(&mut h, "s1", Kind::PromptSubmitted, 1.0, None);
        let _rx = hook(&mut h, "s1", Some(REPO), 2.0, 1);
        let s = only(&h);
        assert_eq!((s.state, s.project().as_str(), s.pending.is_some()), (State::WaitingPermission, "Ракета", true));
    }

    #[test]
    fn hook_with_another_id_folds_the_file_session_of_the_same_folder_into_it() {
        let mut h = Hub::default();
        file(&mut h, "file-1", Kind::SessionStart, 0.0, Some(REPO));
        file(&mut h, "file-1", Kind::PromptSubmitted, 1.0, None);
        file(&mut h, "other", Kind::SessionStart, 0.0, Some(OTHER));
        let _rx = hook(&mut h, "hook-1", Some(REPO), 2.0, 1);
        assert_eq!(h.sessions().len(), 2);
        let s = h.sessions().into_iter().find(|s| s.cwd.as_deref() == Some(REPO)).unwrap();
        assert_eq!((s.id.as_str(), s.state), ("hook-1", State::WaitingPermission));
        h.resolve(1, Decision::Allow);
        h.apply_from_file(Event { provider: Provider::Codex, action: Some("Запускает npm test".into()), ..ev("file-1", Kind::ToolFinished, 3.0, None) });
        file(&mut h, "file-1", Kind::Stopped, 4.0, None);
        assert_eq!(h.sessions().len(), 2);
        assert_eq!(h.sessions().into_iter().find(|s| s.cwd.as_deref() == Some(REPO)).unwrap().state, State::Done);
    }

    #[test]
    fn file_with_another_id_joins_the_hook_session_of_the_same_folder() {
        let mut h = Hub::default();
        let _rx = hook(&mut h, "hook-1", Some(REPO), 1.0, 1);
        file(&mut h, "file-1", Kind::SessionStart, 2.0, Some(REPO));
        h.apply_from_file(Event { provider: Provider::Codex, action: Some("Запускает npm test".into()), ..ev("file-1", Kind::ToolStarted, 3.0, None) });
        let s = only(&h);
        assert_eq!((s.id.as_str(), s.pending.is_some()), ("hook-1", true));
    }

    #[test]
    fn two_file_sessions_in_one_folder_stay_two() {
        let mut h = Hub::default();
        file(&mut h, "a", Kind::SessionStart, 0.0, Some(REPO));
        file(&mut h, "a", Kind::PromptSubmitted, 1.0, None);
        file(&mut h, "b", Kind::SessionStart, 2.0, Some(REPO));
        file(&mut h, "b", Kind::PromptSubmitted, 3.0, None);
        let mut ids: Vec<&str> = h.sessions().iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn an_ambiguous_folder_is_not_guessed() {
        let mut h = Hub::default();
        file(&mut h, "a", Kind::SessionStart, 0.0, Some(REPO));
        file(&mut h, "b", Kind::SessionStart, 1.0, Some(REPO));
        let _rx = hook(&mut h, "hook-1", Some(REPO), 2.0, 1);
        assert_eq!(h.sessions().len(), 3);
    }

    #[test]
    fn claude_sessions_are_never_joined_with_codex() {
        let mut h = Hub::default();
        h.apply(ev("c1", Kind::PromptSubmitted, 0.0, Some(REPO)));
        file(&mut h, "file-1", Kind::SessionStart, 1.0, Some(REPO));
        assert_eq!(h.sessions().len(), 2);
    }
}
