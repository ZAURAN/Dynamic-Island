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

    const NOW: i64 = 1_794_052_800_000; // 2026-11-07 12:00 UTC

    fn map(text: &str) -> Option<Event> {
        map_hook(Provider::Claude, &serde_json::from_str(text).unwrap(), NOW)
    }

    fn payload(event: &str, extra: &str) -> String {
        format!(r#"{{"session_id":"s-1","transcript_path":"C:\\t.jsonl","cwd":"C:\\dev\\my-app","hook_event_name":"{event}","permission_mode":"default"{extra}}}"#)
    }

    // ───────── HookPayloadMapperTests ─────────

    #[test]
    fn every_hook_event_maps_to_its_kind() {
        let cases = [
            ("SessionStart", "", Kind::SessionStart),
            ("UserPromptSubmit", r#","prompt":"hi""#, Kind::PromptSubmitted),
            ("PreToolUse", r#","tool_name":"Read","tool_input":{"file_path":"C:\\a\\App.cs"}"#, Kind::ToolStarted),
            ("PostToolUse", r#","tool_name":"Read","tool_input":{},"tool_response":{}"#, Kind::ToolFinished),
            ("PermissionRequest", r#","tool_name":"Bash","tool_input":{"command":"npm test"}"#, Kind::PermissionRequested),
            ("Notification", r#","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt""#, Kind::NeedsPermissionInTerminal),
            ("Notification", r#","message":"Claude is waiting for your input","notification_type":"idle_prompt""#, Kind::WaitingInput),
            ("Notification", r#","notification_type":"agent_needs_input""#, Kind::WaitingInput),
            ("Stop", r#","stop_hook_active":false,"last_assistant_message":"Да""#, Kind::Stopped),
            ("StopFailure", r#","error":"rate limit""#, Kind::Failed),
            ("SessionEnd", r#","reason":"other""#, Kind::SessionEnd),
        ];
        for (event, extra, kind) in cases {
            let e = map(&payload(event, extra)).unwrap_or_else(|| panic!("{event}"));
            assert_eq!((e.kind, e.provider, e.session.as_str(), e.cwd.as_deref(), e.at), (kind, Provider::Claude, "s-1", Some("C:\\dev\\my-app"), NOW), "{event}");
        }
    }

    #[test]
    fn tool_events_carry_tool_name_and_russian_action() {
        let e = map(&payload("PreToolUse", r#","tool_name":"Edit","tool_input":{"file_path":"E:\\src\\App.cs","old_string":"a"}"#)).unwrap();
        assert_eq!((e.tool.as_deref(), e.action.as_deref()), (Some("Edit"), Some("Правит App.cs")));
        let p = map(&payload("PermissionRequest", r#","tool_name":"Bash","tool_input":{"command":"npm test"}"#)).unwrap();
        assert_eq!(p.action.as_deref(), Some("Запускает npm test"));
    }

    #[test]
    fn stop_message_and_failure_text_are_kept() {
        assert_eq!(map(&payload("Stop", r#","last_assistant_message":"Готово, тесты зелёные""#)).unwrap().message.as_deref(), Some("Готово, тесты зелёные"));
        assert_eq!(map(&payload("Stop", "")).unwrap().message, None);
        assert_eq!(map(&payload("StopFailure", r#","error":"rate limit""#)).unwrap().message.as_deref(), Some("rate limit"));
    }

    #[test]
    fn unknown_or_incomplete_payloads_give_none_without_panicking() {
        for text in [
            r#"{"session_id":"s","hook_event_name":"PreCompact"}"#,
            r#"{"session_id":"s","hook_event_name":"Notification","notification_type":"auth_success"}"#,
            r#"{"session_id":"s"}"#,
            r#"{"hook_event_name":"Stop"}"#,
            r#"{"session_id":5,"hook_event_name":["Stop"]}"#,
            "[1,2]",
            "null",
        ] {
            assert!(map(text).is_none(), "{text}");
        }
    }

    #[test]
    fn missing_optional_fields_are_tolerated() {
        let e = map(r#"{"session_id":"s","hook_event_name":"PreToolUse","cwd":42}"#).unwrap();
        assert_eq!((e.kind, e.cwd, e.tool), (Kind::ToolStarted, None, None));
        let p = map(r#"{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":"weird"}"#).unwrap();
        assert_eq!(p.action.as_deref(), Some("Запускает команду"));
    }

    #[test]
    fn permission_responses_follow_the_claude_code_format() {
        let allow: Value = serde_json::from_str(permission_response(Decision::Allow)).unwrap();
        assert_eq!(allow["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(allow["hookSpecificOutput"]["decision"]["behavior"], "allow");
        let deny = permission_response(Decision::Deny);
        assert!(deny.is_ascii(), "ASCII whatever code page the hook shell uses");
        let deny: Value = serde_json::from_str(deny).unwrap();
        assert_eq!(deny["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert_eq!(deny["hookSpecificOutput"]["decision"]["message"], "Отклонено в Dynamic Island");
        assert_eq!(permission_response(Decision::Terminal), "");
    }

    // ───────── AgentActionsTests ─────────

    #[test]
    fn describes_tools_in_russian() {
        let cases = [
            ("Bash", r#"{"command":"npm test"}"#, "Запускает npm test"),
            ("PowerShell", r#"{"command":"Get-ChildItem"}"#, "Запускает Get-ChildItem"),
            ("exec_command", r#"{"cmd":"cargo build"}"#, "Запускает cargo build"),
            ("shell", r#"{"command":["bash","-lc","ls -la"]}"#, "Запускает bash -lc ls -la"),
            ("Bash", r#"{"command":"git status\n  && git diff"}"#, "Запускает git status && git diff"),
            ("Bash", "{}", "Запускает команду"),
            ("Edit", r#"{"file_path":"C:\\proj\\src\\App.cs"}"#, "Правит App.cs"),
            ("Write", r#"{"file_path":"/home/u/README.md"}"#, "Правит README.md"),
            ("MultiEdit", r#"{"file_path":"a/b/c.ts"}"#, "Правит c.ts"),
            ("NotebookEdit", r#"{"notebook_path":"C:\\n\\data.ipynb"}"#, "Правит data.ipynb"),
            ("apply_patch", r#"{"input":"*** Begin Patch\n*** Update File: src/main.rs\n@@\n-a\n+b"}"#, "Правит main.rs"),
            ("Read", r#"{"file_path":"C:\\x\\Program.cs"}"#, "Читает Program.cs"),
            ("Read", "{}", "Читает файл"),
            ("Grep", r#"{"pattern":"TODO"}"#, "Ищет «TODO»"),
            ("Glob", r#"{"pattern":"**/*.cs"}"#, "Ищет «**/*.cs»"),
            ("WebFetch", r#"{"url":"https://x"}"#, "Ищет в сети"),
            ("WebSearch", r#"{"query":"q"}"#, "Ищет в сети"),
            ("Task", r#"{"prompt":"p"}"#, "Запустил подагента"),
            ("Agent", "{}", "Запустил подагента"),
            ("TodoWrite", r#"{"todos":[]}"#, "Обновляет план"),
            ("mcp__github__create_issue", "{}", "MCP · create_issue"),
            ("SomethingNew", "{}", "SomethingNew"),
        ];
        for (tool, input, expected) in cases {
            assert_eq!(describe(tool, &serde_json::from_str(input).unwrap()), expected, "{tool} {input}");
        }
    }

    #[test]
    fn long_commands_are_cut_to_40_characters() {
        let full = "dotnet test DynamicIsland.sln --filter FullyQualifiedName~AgentHubTests --logger trx";
        let text = describe("Bash", &json!({ "command": full }));
        let command = text.strip_prefix("Запускает ").unwrap();
        assert!(text.starts_with("Запускает dotnet test DynamicIsland.sln"));
        assert!((30..=40).contains(&command.chars().count()) && command.ends_with('…'), "{command}");
        assert!(full.starts_with(command.trim_end_matches('…')));
    }

    #[test]
    fn undefined_input_is_tolerated() {
        assert_eq!(describe("Edit", &Value::Null), "Правит файл");
    }

    // ───────── CodexRolloutParserTests ─────────

    const ID: &str = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";

    fn line(kind: &str, payload: &str) -> String {
        line_at(kind, payload, "2026-11-07T11:58:30.250Z")
    }

    fn line_at(kind: &str, payload: &str, ts: &str) -> String {
        format!(r#"{{"timestamp":"{ts}","ordinal":7,"type":"{kind}","payload":{payload}}}"#)
    }

    fn parse(text: &str) -> Option<Event> {
        parse_rollout(text, ID, NOW)
    }

    const META: &str = r#"{"id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","session_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","timestamp":"2026-11-07T11:50:00.000Z",
         "cwd":"C:\\Projects\\Ракета","originator":"codex_cli_rs","cli_version":"0.160.0","source":"cli","model_provider":"openai",
         "base_instructions":{"text":"synthetic"},"runtime_workspace_roots":[]}"#;

    #[test]
    fn session_meta_starts_the_session_in_its_folder_at_the_line_time() {
        let e = parse(&line("session_meta", META)).unwrap();
        assert_eq!((e.provider, e.session.as_str(), e.kind, e.cwd.as_deref()), (Provider::Codex, ID, Kind::SessionStart, Some("C:\\Projects\\Ракета")));
        assert_eq!(e.at, NOW - 90_000 + 250);
    }

    #[test]
    fn read_meta_gives_id_cwd_and_spots_subagents() {
        let m = read_meta(&line("session_meta", META)).unwrap();
        assert_eq!((m.id.as_str(), m.cwd.as_deref(), m.subagent), (ID, Some("C:\\Projects\\Ракета"), false));
        let sub = r#"{"id":"0193ffff-0000-7000-8000-000000000001","session_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","cwd":"C:\\Projects\\Ракета",
             "parent_thread_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b",
             "source":{"subagent":{"thread_spawn":{"parent_thread_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","depth":1,"agent_role":"worker"}}}}"#;
        let m = read_meta(&line("session_meta", sub)).unwrap();
        assert_eq!((m.id.as_str(), m.subagent), ("0193ffff-0000-7000-8000-000000000001", true));
        assert!(read_meta(&line("event_msg", r#"{"type":"task_started","turn_id":"t1"}"#)).is_none());
        assert!(read_meta(r#"{"type":"session_meta","payload":{"#).is_none());
    }

    #[test]
    fn task_started_is_a_new_prompt() {
        let e = parse(&line("event_msg", r#"{"type":"task_started","turn_id":"t1","started_at":1762516710,"model_context_window":272000,"collaboration_mode_kind":"default"}"#));
        assert_eq!(e.map(|e| e.kind), Some(Kind::PromptSubmitted));
    }

    #[test]
    fn finished_command_execution_carries_the_parsed_command() {
        let item = r#"{"type":"item_completed","thread_id":"x","turn_id":"t1","started_at_ms":1,"completed_at_ms":2,
             "item":{"type":"CommandExecution","id":"c1","command":["powershell.exe","-Command","dotnet test"],"cwd":"file:///C:/Projects/%D0%A0",
                     "parsed_cmd":[{"type":"unknown","cmd":"dotnet test DynamicIsland.sln"}],"source":"unified_exec_startup","status":"completed","exit_code":0,
                     "duration":{"secs":3,"nanos":0},"aggregated_output":"synthetic"}}"#;
        let e = parse(&line("event_msg", item)).unwrap();
        assert_eq!((e.kind, e.action.as_deref()), (Kind::ToolFinished, Some("Запускает dotnet test DynamicIsland.sln")));
    }

    #[test]
    fn other_completed_items_are_skipped() {
        assert!(parse(&line("event_msg", r#"{"type":"item_completed","item":{"type":"Reasoning","id":"r1","summary_text":[]}}"#)).is_none());
        assert!(parse(&line("event_msg", r#"{"type":"item_completed","item":{"type":"AgentMessage","id":"a1","content":[],"phase":"commentary"}}"#)).is_none());
    }

    #[test]
    fn tool_calls_start_a_tool_with_a_russian_action() {
        let cases = [
            (r#"{"type":"function_call","name":"shell_command","arguments":"{\"command\":\"git status\",\"workdir\":\"C:\\\\p\"}","call_id":"c1"}"#, "Запускает git status"),
            (r#"{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"npm run build\"}","call_id":"c1"}"#, "Запускает npm run build"),
            (r#"{"type":"function_call","name":"update_plan","arguments":"{\"plan\":[]}","call_id":"c1"}"#, "Обновляет план"),
            (r#"{"type":"function_call","name":"js","namespace":"mcp__cua_repl","arguments":"{\"code\":\"1\"}","call_id":"c1"}"#, "MCP · js"),
            (r#"{"type":"function_call","name":"spawn_agent","namespace":"collaboration","arguments":"{\"message\":\"m\"}","call_id":"c1"}"#, "Запустил подагента"),
            (r#"{"type":"function_call","name":"some_new_tool","arguments":"not json","call_id":"c1"}"#, "some_new_tool"),
            (r#"{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/App.cs\n@@\n*** End Patch","call_id":"c1"}"#, "Правит App.cs"),
            (r#"{"type":"custom_tool_call","name":"exec","input":"text(await tools.exec_command({cmd:\"git log --oneline -5\",\"max_output_tokens\":1000}));","call_id":"c1"}"#, "Запускает git log --oneline -5"),
            (r#"{"type":"custom_tool_call","name":"exec","input":"const r = await tools.exec_command({ cmd: 'rg \"TODO\" src' });","call_id":"c1"}"#, "Запускает rg \"TODO\" src"),
            (r#"{"type":"custom_tool_call","name":"exec","input":"await tools.apply_patch(\"*** Begin Patch\\n*** Add File: docs/notes.md\\n+x\\n*** End Patch\");","call_id":"c1"}"#, "Правит notes.md"),
            (r#"{"type":"custom_tool_call","name":"exec","input":"text(1 + 1);","call_id":"c1"}"#, "Работает"),
        ];
        for (p, action) in cases {
            let e = parse(&line("response_item", p)).unwrap_or_else(|| panic!("{p}"));
            assert_eq!((e.kind, e.action.as_deref()), (Kind::ToolStarted, Some(action)), "{p}");
        }
    }

    #[test]
    fn tool_output_finishes_the_tool() {
        for p in [r#"{"type":"function_call_output","call_id":"c1","output":"ok"}"#, r#"{"type":"custom_tool_call_output","call_id":"c1","output":"ok"}"#] {
            assert_eq!(parse(&line("response_item", p)).map(|e| e.kind), Some(Kind::ToolFinished));
        }
    }

    #[test]
    fn task_complete_stops_with_the_last_agent_message() {
        let e = parse(&line("event_msg", r#"{"type":"task_complete","turn_id":"t1","last_agent_message":"Готово: тесты зелёные.\nПодробности ниже.","started_at":1,"completed_at":2,"duration_ms":1000,"error":null}"#)).unwrap();
        assert_eq!((e.kind, e.message.as_deref()), (Kind::Stopped, Some("Готово: тесты зелёные.\nПодробности ниже.")));
    }

    #[test]
    fn task_complete_with_an_error_and_no_answer_is_a_failure() {
        let e = parse(&line("event_msg", r#"{"type":"task_complete","turn_id":"t1","last_agent_message":null,"error":{"message":"stream disconnected","codex_error_info":"other"}}"#)).unwrap();
        assert_eq!((e.kind, e.message.as_deref()), (Kind::Failed, Some("stream disconnected")));
    }

    #[test]
    fn turn_aborted_is_reported() {
        assert_eq!(parse(&line("event_msg", r#"{"type":"turn_aborted","turn_id":"t1","reason":"interrupted"}"#)).map(|e| e.kind), Some(Kind::TurnAborted));
    }

    #[test]
    fn unknown_and_broken_lines_are_skipped() {
        for text in [
            "",
            "not json",
            r#"{"type":"event_msg","payload":{"type":"task_st"#,
            "[1,2]",
            r#"{"type":"event_msg"}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#,
            r#"{"type":"turn_context","payload":{"cwd":"C:\\x","turn_id":"t1"}}"#,
            r#"{"type":"world_state","payload":{"full":true}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[]}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call"}}"#,
            r#"{"type":"token_usage_record","payload":{"usage":{}}}"#,
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
    }

    #[test]
    fn missing_or_future_timestamp_falls_back_to_now() {
        assert_eq!(parse_rollout(r#"{"type":"event_msg","payload":{"type":"task_started"}}"#, ID, NOW).unwrap().at, NOW);
        assert_eq!(parse(&line_at("event_msg", r#"{"type":"task_started"}"#, "2027-01-01T00:00:00Z")).unwrap().at, NOW);
    }

    #[test]
    fn utc_timestamps_parse_like_dotnet() {
        assert_eq!(parse_utc_ms("2026-11-08T12:00:00.5Z"), Some(1_794_139_200_500)); // from .NET DateTimeOffset
    }
}
