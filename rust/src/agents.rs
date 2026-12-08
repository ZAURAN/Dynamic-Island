//! Claude Code / Codex sessions as the island tracks them: pure logic, UI thread only. Port of `Core/Agents`.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

pub const PRIORITY_PERMISSION: i32 = 100;
pub const PRIORITY_WORKING: i32 = 70;
pub const PRIORITY_DONE: i32 = 40;

const SILENT_LIMIT_MS: i64 = 15 * 60_000;
const DONE_LIMIT_MS: i64 = 5 * 60_000;
const MAX_COMMAND: usize = 40;
const MAX_PATTERN: usize = 30;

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

fn file_name(path: &str) -> Option<&str> {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    let name = trimmed.rsplit(['\\', '/']).next()?;
    (!name.is_empty()).then_some(name)
}

/// What the island should pop up, with everything it needs to draw it.
#[derive(Clone, Debug, PartialEq)]
pub enum PeekPayload {
    Permission(Permission),
    Done { project: String, subtitle: String },
    Notice { provider: Provider, title: String, subtitle: String, warning: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PeekOp {
    Show { key: String, payload: PeekPayload, sticky: bool, priority: i32 },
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
                    payload: PeekPayload::Done { project: s.project(), subtitle },
                    sticky: false,
                    priority: PRIORITY_DONE,
                });
            }
        }
        for p in std::mem::take(&mut self.raised) {
            let key = permission_key(&p);
            if live.contains(&key) && self.permission_peeks.insert(key.clone()) {
                ops.push(PeekOp::Show { key, payload: PeekPayload::Permission(p), sticky: true, priority: PRIORITY_PERMISSION });
            }
        }
        ops
    }
}

fn notice(s: &Session, key: String, title: String, subtitle: String, warning: bool) -> PeekOp {
    PeekOp::Show {
        key,
        payload: PeekPayload::Notice { provider: s.provider, title, subtitle, warning },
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

// ───────── tool call → Russian summary ─────────

fn text(input: &Value, name: &str) -> Option<String> {
    let s = match input.get(name)? {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
        _ => return None,
    };
    (!s.trim().is_empty()).then_some(s)
}

fn cut(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        return s;
    }
    let head: String = s.chars().take(max - 1).collect();
    format!("{}…", head.trim_end())
}

fn patch_file(patch: &str) -> Option<&str> {
    patch.lines().find_map(|l| ["*** Update File: ", "*** Add File: ", "*** Delete File: "].iter().find_map(|p| l.strip_prefix(p))).map(str::trim)
}

pub fn describe(tool: &str, input: &Value) -> String {
    match tool {
        "Bash" | "PowerShell" | "shell" | "exec_command" | "local_shell" => match text(input, "command").or_else(|| text(input, "cmd")) {
            Some(c) => format!("Запускает {}", cut(&c, MAX_COMMAND)),
            None => "Запускает команду".to_string(),
        },
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
            let path = text(input, "file_path").or_else(|| text(input, "notebook_path"));
            format!("Правит {}", path.as_deref().and_then(file_name).unwrap_or("файл"))
        }
        "apply_patch" => {
            let patch = input.as_str().map(str::to_string).or_else(|| text(input, "input")).or_else(|| text(input, "patch"));
            match patch.as_deref().and_then(patch_file).and_then(file_name) {
                Some(f) => format!("Правит {f}"),
                None => "Правит файлы".to_string(),
            }
        }
        "Read" => format!("Читает {}", text(input, "file_path").as_deref().and_then(file_name).unwrap_or("файл")),
        "Grep" | "Glob" => match text(input, "pattern") {
            Some(p) => format!("Ищет «{}»", cut(&p, MAX_PATTERN)),
            None => "Ищет".to_string(),
        },
        "WebFetch" | "WebSearch" | "web_search" => "Ищет в сети".to_string(),
        "Task" | "Agent" => "Запустил подагента".to_string(),
        "TodoWrite" | "update_plan" => "Обновляет план".to_string(),
        _ => match tool.strip_prefix("mcp__") {
            Some(rest) => format!("MCP · {}", rest.split_once("__").map_or(rest, |(_, name)| name)),
            None => tool.to_string(),
        },
    }
}

fn str_of(o: &Value, name: &str) -> Option<String> {
    o.get(name).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Hook stdin JSON (Claude Code; Codex uses the same shape). None for unknown events or a payload without ids.
pub fn map_hook(provider: Provider, payload: &Value, now: i64) -> Option<Event> {
    let session = str_of(payload, "session_id")?;
    let name = str_of(payload, "hook_event_name")?;
    let tool = str_of(payload, "tool_name");
    let action = tool.as_ref().map(|t| describe(t, payload.get("tool_input").unwrap_or(&Value::Null)));
    let kind = match name.as_str() {
        "SessionStart" => Kind::SessionStart,
        "UserPromptSubmit" => Kind::PromptSubmitted,
        "PreToolUse" => Kind::ToolStarted,
        "PostToolUse" => Kind::ToolFinished,
        "PermissionRequest" => Kind::PermissionRequested,
        "Notification" => match str_of(payload, "notification_type").as_deref() {
            Some("permission_prompt") => Kind::NeedsPermissionInTerminal,
            Some("idle_prompt" | "agent_needs_input") => Kind::WaitingInput,
            _ => return None,
        },
        "Stop" => Kind::Stopped,
        "StopFailure" => Kind::Failed,
        "SessionEnd" => Kind::SessionEnd,
        _ => return None,
    };
    let message = match kind {
        Kind::Stopped => str_of(payload, "last_assistant_message"),
        Kind::Failed => str_of(payload, "error").or_else(|| str_of(payload, "message")),
        Kind::NeedsPermissionInTerminal | Kind::WaitingInput => str_of(payload, "message"),
        _ => None,
    };
    Some(Event { provider, session, kind, at: now, cwd: str_of(payload, "cwd"), tool, action, message })
}

/// Body for the PermissionRequest hook. Terminal is empty: no decision, the agent asks in its terminal as usual.
pub fn permission_response(d: Decision) -> &'static str {
    match d {
        Decision::Allow => r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#,
        // \u-escaped: the body stays ASCII whatever code page the hook shell uses
        Decision::Deny => r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"\u041e\u0442\u043a\u043b\u043e\u043d\u0435\u043d\u043e \u0432 Dynamic Island"}}}"#,
        Decision::Terminal => "",
    }
}

// ───────── Codex rollout lines ─────────

/// First line of a rollout file.
pub struct CodexMeta {
    pub id: String,
    pub cwd: Option<String>,
    pub subagent: bool,
}

pub fn read_meta(line: &str) -> Option<CodexMeta> {
    let root: Value = serde_json::from_str(line).ok()?;
    if str_of(&root, "type")?.as_str() != "session_meta" {
        return None;
    }
    let p = root.get("payload")?.as_object()?;
    let p = Value::Object(p.clone());
    let id = str_of(&p, "id").or_else(|| str_of(&p, "session_id"))?;
    let subagent = p.get("source").and_then(Value::as_object).is_some_and(|s| s.contains_key("subagent"));
    Some(CodexMeta { id, cwd: str_of(&p, "cwd"), subagent })
}

fn codex_describe(name: &str, input: &Value) -> String {
    match name {
        "spawn_agent" => "Запустил подагента".to_string(),
        "wait" | "wait_agent" => "Ждёт подагента".to_string(),
        "send_message" | "followup_task" => "Пишет подагенту".to_string(),
        "request_user_input" | "request_user_input_async" => "Спрашивает тебя".to_string(),
        "sleep" => "Ждёт".to_string(),
        "view_image" => "Смотрит картинку".to_string(),
        "shell_command" => describe("shell", input),
        _ => describe(name, input),
    }
}

fn shell(cmd: Option<String>) -> String {
    describe("exec_command", &cmd.map_or(Value::Null, |c| serde_json::json!({ "cmd": c })))
}

/// A quoted JS literal at the start of `s`, unescaped just enough to show it.
fn js_literal(s: &str) -> Option<String> {
    let mut chars = s.chars();
    let quote = chars.next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c if c == quote => return Some(out),
            c => out.push(c),
        }
    }
    None
}

// ponytail: text scan of the model's JS; finds the first literal cmd, a cmd built at runtime shows «Работает» until it finishes
fn code_mode(js: Option<&str>) -> String {
    let Some(js) = js else { return "Работает".to_string() };
    if let Some(i) = js.find("exec_command(") {
        let rest = js[i + "exec_command(".len()..].trim_start().strip_prefix('{').map(str::trim_start);
        let rest = rest.and_then(|r| r.strip_prefix(['"', '\'']).or(Some(r))).and_then(|r| r.strip_prefix("cmd"));
        let rest = rest.map(|r| r.trim_start_matches(['"', '\''])).map(str::trim_start).and_then(|r| r.strip_prefix(':')).map(str::trim_start);
        if let Some(cmd) = rest.and_then(js_literal) {
            return shell(Some(cmd));
        }
    }
    if js.contains("apply_patch") {
        let file = js.lines().flat_map(|l| l.split("\\n")).find_map(patch_file).map(|f| f.trim_end_matches(['"', '\'', '`', '\\']).to_string());
        return describe("apply_patch", &Value::String(file.map_or(String::new(), |f| format!("*** Update File: {f}"))));
    }
    "Работает".to_string()
}

/// One rollout line. Unknown types and broken lines give None. `at` is the line's timestamp, else now.
pub fn parse_rollout(line: &str, session: &str, now: i64) -> Option<Event> {
    let root: Value = serde_json::from_str(line).ok()?;
    let p = root.get("payload").filter(|p| p.is_object())?;
    let at = str_of(&root, "timestamp").and_then(|t| parse_utc_ms(&t)).filter(|t| *t <= now).unwrap_or(now);
    let e = |kind, cwd, tool, action, message| Some(Event { provider: Provider::Codex, session: session.to_string(), kind, at, cwd, tool, action, message });
    let outer = str_of(&root, "type")?;
    let inner = str_of(p, "type");
    match (outer.as_str(), inner.as_deref()) {
        ("session_meta", _) => e(Kind::SessionStart, str_of(p, "cwd"), None, None, None),
        ("event_msg", Some("task_started")) => e(Kind::PromptSubmitted, None, None, None, None),
        ("event_msg", Some("task_complete")) => {
            let answer = str_of(p, "last_agent_message");
            match p.get("error").filter(|x| x.is_object()) {
                Some(err) if answer.is_none() => e(Kind::Failed, None, None, None, str_of(err, "message")),
                _ => e(Kind::Stopped, None, None, None, answer),
            }
        }
        ("event_msg", Some("turn_aborted")) => e(Kind::TurnAborted, None, None, None, None),
        ("event_msg", Some("item_completed")) => {
            let item = p.get("item").filter(|i| str_of(i, "type").as_deref() == Some("CommandExecution"))?;
            let cmd = item.get("parsed_cmd").and_then(Value::as_array).and_then(|a| a.first()).and_then(|c| str_of(c, "cmd"));
            e(Kind::ToolFinished, None, Some("exec_command".to_string()), Some(shell(cmd)), None)
        }
        ("response_item", Some("function_call")) => {
            let mut name = str_of(p, "name")?;
            if let Some(ns) = str_of(p, "namespace").filter(|n| n.starts_with("mcp__")) {
                name = format!("{ns}__{name}");
            }
            let args = str_of(p, "arguments").and_then(|a| serde_json::from_str(&a).ok()).unwrap_or(Value::Null);
            let action = codex_describe(&name, &args);
            e(Kind::ToolStarted, None, Some(name), Some(action), None)
        }
        ("response_item", Some("custom_tool_call")) => {
            let name = str_of(p, "name")?;
            let input = p.get("input").unwrap_or(&Value::Null);
            let action = if name == "exec" { code_mode(input.as_str()) } else { codex_describe(&name, input) };
            e(Kind::ToolStarted, None, Some(name), Some(action), None)
        }
        ("response_item", Some("local_shell_call")) => {
            let action = describe("local_shell", p.get("action").unwrap_or(&Value::Null));
            e(Kind::ToolStarted, None, Some("local_shell".to_string()), Some(action), None)
        }
        ("response_item", Some("function_call_output" | "custom_tool_call_output")) => e(Kind::ToolFinished, None, None, None, None),
        _ => None,
    }
}

/// `2026-11-08T12:00:00.123Z` to ms since the epoch. Anything else is None (the caller falls back to now).
pub fn parse_utc_ms(s: &str) -> Option<i64> {
    let s = s.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.split(':').map(|x| x.parse::<i64>().ok());
    let (h, min, sec) = (t.next()??, t.next()??, t.next()??);
    let ms = format!("{frac:0<3}").get(..3)?.parse::<i64>().ok()?;
    // days from civil, proleptic Gregorian
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + min * 60 + sec) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc;

    fn ev(id: &str, kind: Kind, at: i64) -> Event {
        Event { provider: Provider::Claude, session: id.into(), kind, at, cwd: Some("C:\\p\\demo".into()), tool: None, action: None, message: None }
    }

    fn perm(id: u64, session: &str) -> Permission {
        Permission { request_id: id, provider: Provider::Claude, session: session.into(), tool: "Bash".into(), action: "Запускает x".into(), at: 1, cwd: None }
    }

    #[test]
    fn describes_tools_like_the_csharp_version() {
        assert_eq!(describe("Bash", &json!({"command": "npm   test"})), "Запускает npm test");
        assert_eq!(describe("Edit", &json!({"file_path": "C:\\a\\b.cs"})), "Правит b.cs");
        assert_eq!(describe("apply_patch", &json!("*** Update File: src/x.rs\n+1")), "Правит x.rs");
        assert_eq!(describe("Grep", &json!({"pattern": "foo"})), "Ищет «foo»");
        assert_eq!(describe("mcp__srv__tool", &Value::Null), "MCP · tool");
        assert_eq!(describe("Bash", &Value::Null), "Запускает команду");
        let long = describe("Bash", &json!({"command": "x".repeat(100)}));
        assert_eq!(long.chars().count(), "Запускает ".chars().count() + 40);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn maps_hook_payloads_and_drops_unknown_ones() {
        let e = map_hook(Provider::Claude, &json!({"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"/a/b.txt"},"cwd":"C:\\x"}), 5).unwrap();
        assert_eq!((e.kind, e.action.as_deref(), e.cwd.as_deref()), (Kind::ToolStarted, Some("Читает b.txt"), Some("C:\\x")));
        assert!(map_hook(Provider::Claude, &json!({"session_id":"s","hook_event_name":"Nope"}), 5).is_none());
        assert!(map_hook(Provider::Claude, &json!({"hook_event_name":"Stop"}), 5).is_none());
        assert!(map_hook(Provider::Claude, &json!({"session_id":"s","hook_event_name":"Notification","notification_type":"other"}), 5).is_none());
    }

    #[test]
    fn deny_body_is_ascii_and_valid_and_terminal_is_empty() {
        let deny = permission_response(Decision::Deny);
        assert!(deny.is_ascii());
        let v: Value = serde_json::from_str(deny).unwrap();
        assert_eq!(v["hookSpecificOutput"]["decision"]["message"], "Отклонено в Dynamic Island");
        assert_eq!(permission_response(Decision::Terminal), "");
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
        assert!(matches!(&ops[0], PeekOp::Show { payload: PeekPayload::Done { project, subtitle }, .. } if project == "demo" && subtitle == "Готово"));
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

    #[test]
    fn rollout_lines_parse() {
        let at = parse_utc_ms("2026-11-08T12:00:00.5Z").unwrap();
        assert_eq!(at, 1794139200500); // from .NET DateTimeOffset
        let line = |t: &str, p: Value| json!({"timestamp":"2026-11-08T12:00:00.5Z","type":t,"payload":p}).to_string();
        let now = at + 1000;
        assert_eq!(parse_rollout(&line("event_msg", json!({"type":"task_started"})), "s", now).unwrap().kind, Kind::PromptSubmitted);
        let done = parse_rollout(&line("event_msg", json!({"type":"task_complete","last_agent_message":"ok"})), "s", now).unwrap();
        assert_eq!((done.kind, done.message.as_deref(), done.at), (Kind::Stopped, Some("ok"), at));
        let call = parse_rollout(&line("response_item", json!({"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"ls -la\"}"})), "s", now).unwrap();
        assert_eq!(call.action.as_deref(), Some("Запускает ls -la"));
        let js = parse_rollout(&line("response_item", json!({"type":"custom_tool_call","name":"exec","input":"await tools.exec_command({cmd: \"git status\"})"})), "s", now).unwrap();
        assert_eq!(js.action.as_deref(), Some("Запускает git status"));
        assert!(parse_rollout("not json", "s", now).is_none());
        assert!(parse_rollout(&line("event_msg", json!({"type":"unknown"})), "s", now).is_none());
    }

    #[test]
    fn rollout_meta_reads_id_and_subagent_flag() {
        let m = read_meta(&json!({"type":"session_meta","payload":{"id":"x","cwd":"C:\\a","source":{"subagent":{}}}}).to_string()).unwrap();
        assert_eq!((m.id.as_str(), m.cwd.as_deref(), m.subagent), ("x", Some("C:\\a"), true));
        assert!(read_meta("{}").is_none());
    }
}
