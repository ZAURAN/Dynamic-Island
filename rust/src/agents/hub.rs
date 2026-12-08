//! Claude Code / Codex sessions as the island tracks them: pure logic, UI thread only. Port of `Core/Agents`.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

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
        if e.session.is_empty() {
            return;
        }
        let found = self.find(e.provider, &e.session);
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

fn same_dir(a: Option<&str>, b: Option<&str>) -> bool {
    let norm = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    matches!((a, b), (Some(a), Some(b)) if norm(a) == norm(b))
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn ev(id: &str, kind: Kind, at: i64) -> Event {
        Event { provider: Provider::Claude, session: id.into(), kind, at, cwd: Some("C:\\p\\demo".into()), tool: None, action: None, message: None }
    }

    fn perm(id: u64, session: &str) -> Permission {
        Permission { request_id: id, provider: Provider::Claude, session: session.into(), tool: "Bash".into(), action: "Запускает x".into(), at: 1, cwd: None }
    }

    #[test]
    fn a_turn_runs_and_completes_with_one_done_peek() {
        let mut h = Hub::default();
        h.apply(ev("a", Kind::PromptSubmitted, 10));
        assert_eq!(h.presence(), PRIORITY_WORKING);
        h.drain_peeks();
        h.apply(Event { message: Some("# Готово\nещё".into()), ..ev("a", Kind::Stopped, 20) });
        let ops = h.drain_peeks();
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], PeekOp::Show { payload: AgentPeek::Done { project, subtitle }, .. } if project == "demo" && subtitle == "Готово"));
        assert!(h.drain_peeks().is_empty());
        h.apply(ev("a", Kind::SessionEnd, 30));
        assert!(h.is_empty());
    }

    #[test]
    fn permission_answers_only_its_own_request_and_queues_the_next() {
        let mut h = Hub::default();
        let (tx1, rx1) = mpsc::channel();
        let (tx2, rx2) = mpsc::channel();
        h.request_permission(perm(1, "a"), tx1);
        h.request_permission(perm(2, "a"), tx2);
        assert_eq!(h.sessions()[0].pending.as_ref().unwrap().request_id, 1);
        let shown = h.drain_peeks();
        assert_eq!(shown.len(), 1);
        h.resolve(1, Decision::Allow);
        assert_eq!(rx1.try_recv(), Ok(Decision::Allow));
        assert!(rx2.try_recv().is_err());
        assert_eq!(h.sessions()[0].pending.as_ref().unwrap().request_id, 2);
        let ops = h.drain_peeks();
        assert!(ops.contains(&PeekOp::Dismiss("agents-perm:1".into())));
        assert!(ops.iter().any(|o| matches!(o, PeekOp::Show { key, .. } if key == "agents-perm:2")));
        h.resolve(2, Decision::Deny);
        assert_eq!(rx2.try_recv(), Ok(Decision::Deny));
        assert_eq!(h.sessions()[0].state, State::Thinking);
    }

    #[test]
    fn a_session_that_moves_on_releases_its_requests_to_the_terminal() {
        let mut h = Hub::default();
        let (tx, rx) = mpsc::channel();
        h.request_permission(perm(1, "a"), tx);
        h.apply(ev("a", Kind::Stopped, 9));
        assert_eq!(rx.try_recv(), Ok(Decision::Terminal));
        assert!(h.sessions()[0].pending.is_none());
    }

    #[test]
    fn terminal_answer_keeps_waiting_state() {
        let mut h = Hub::default();
        let (tx, _rx) = mpsc::channel();
        h.request_permission(perm(1, "a"), tx);
        h.resolve(1, Decision::Terminal);
        assert_eq!(h.sessions()[0].state, State::WaitingPermission);
    }

    #[test]
    fn sweep_removes_silent_and_finished_sessions_but_not_pending_ones() {
        let mut h = Hub::default();
        h.apply(ev("work", Kind::PromptSubmitted, 0));
        h.apply(ev("done", Kind::Stopped, 0));
        let (tx, _rx) = mpsc::channel();
        h.request_permission(perm(1, "ask"), tx);
        assert!(h.sweep(DONE_LIMIT_MS));
        assert_eq!(h.sessions().len(), 2);
        h.sweep(SILENT_LIMIT_MS);
        assert_eq!(h.sessions().len(), 1);
        assert_eq!(h.sessions()[0].id, "ask");
    }

    #[test]
    fn order_puts_permission_first() {
        let mut h = Hub::default();
        h.apply(ev("done", Kind::Stopped, 1));
        h.apply(ev("work", Kind::PromptSubmitted, 1));
        let (tx, _rx) = mpsc::channel();
        h.request_permission(perm(1, "ask"), tx);
        let ids: Vec<&str> = h.sessions().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["ask", "work", "done"]);
    }

    #[test]
    fn codex_hook_session_folds_the_file_session_of_its_folder() {
        let mut h = Hub::default();
        let file = Event { provider: Provider::Codex, ..ev("file", Kind::SessionStart, 1) };
        h.apply_from_file(file.clone());
        let (tx, _rx) = mpsc::channel();
        h.request_permission(Permission { provider: Provider::Codex, cwd: Some("c:/P/demo/".into()), ..perm(1, "hook") }, tx);
        assert_eq!(h.sessions().len(), 1);
        assert_eq!(h.sessions()[0].id, "hook");
        h.apply_from_file(Event { kind: Kind::PromptSubmitted, ..file });
        assert_eq!(h.sessions().len(), 1);
        assert!(h.sessions()[0].pending.is_none());
    }

}
