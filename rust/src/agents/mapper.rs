//! Hook payloads and Codex rollout lines → hub events; tool calls → Russian summaries. Port of `HookPayloadMapper`.

use super::hub::{file_name, Decision, Event, Kind, Provider};
use serde_json::Value;

const MAX_COMMAND: usize = 40;
const MAX_PATTERN: usize = 30;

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
