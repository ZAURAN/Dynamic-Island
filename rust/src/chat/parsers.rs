//! One stdout line of a CLI → chat events. Unknown or malformed lines yield nothing.
//! Claude: `claude -p --output-format stream-json --verbose --include-partial-messages`; an assistant message always
//! yields `TextReplace` — the session ignores it once deltas were seen in the turn. Codex: `codex exec --json`.

use super::ChatEvent;
use serde_json::{Map, Value};

fn object(line: &str) -> Option<Map<String, Value>> {
    if !line.trim_start().starts_with('{') {
        return None;
    }
    match serde_json::from_str(line).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn s<'a>(o: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    o.get(name)?.as_str()
}

fn obj<'a>(o: &'a Map<String, Value>, name: &str) -> Option<&'a Map<String, Value>> {
    o.get(name)?.as_object()
}

pub fn claude(line: &str) -> Vec<ChatEvent> {
    let Some(root) = object(line) else { return Vec::new() };
    match s(&root, "type") {
        Some("system") if s(&root, "subtype") == Some("init") => s(&root, "session_id").map(|id| ChatEvent::SessionStarted(id.into())).into_iter().collect(),
        Some("stream_event") => obj(&root, "event")
            .and_then(|ev| obj(ev, "delta"))
            .filter(|d| s(d, "type") == Some("text_delta"))
            .and_then(|d| s(d, "text"))
            .map(|t| ChatEvent::TextDelta(t.into()))
            .into_iter()
            .collect(),
        Some("assistant") if s(&root, "parent_tool_use_id").is_none() => {
            let Some(content) = obj(&root, "message").and_then(|m| m.get("content")).and_then(Value::as_array) else { return Vec::new() };
            let texts: Vec<&str> = content.iter().filter_map(Value::as_object).filter(|b| s(b, "type") == Some("text")).filter_map(|b| s(b, "text")).collect();
            if texts.is_empty() {
                Vec::new()
            } else {
                vec![ChatEvent::TextReplace(texts.concat())]
            }
        }
        Some("result") => {
            let result = s(&root, "result");
            if root.get("is_error") == Some(&Value::Bool(true)) {
                vec![ChatEvent::Failed(claude_error(result))]
            } else {
                vec![ChatEvent::Completed(result.map(Into::into))]
            }
        }
        _ => Vec::new(),
    }
}

fn claude_error(text: Option<&str>) -> String {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return "Claude Code вернул ошибку без описания.".into() };
    let t = text.to_lowercase();
    if ["/login", "not logged in", "invalid api key", "authenticat"].iter().any(|k| t.contains(k)) {
        return "Claude Code не вошёл в аккаунт — выполните «claude» в терминале и войдите (/login).".into();
    }
    format!("Ошибка Claude Code: {}", text.trim())
}

pub fn codex(line: &str) -> Vec<ChatEvent> {
    let Some(root) = object(line) else { return Vec::new() };
    match s(&root, "type") {
        Some("thread.started") => s(&root, "thread_id").map(|id| ChatEvent::SessionStarted(id.into())).into_iter().collect(),
        // ponytail: a turn with several agent messages shows the last one; keep per-item text if Codex starts narrating a lot.
        Some("item.updated" | "item.completed") => obj(&root, "item")
            .filter(|i| s(i, "type") == Some("agent_message"))
            .and_then(|i| s(i, "text"))
            .map(|t| ChatEvent::TextReplace(t.into()))
            .into_iter()
            .collect(),
        Some("turn.completed") => vec![ChatEvent::Completed(None)],
        Some("turn.failed") => vec![ChatEvent::Failed(codex_error(obj(&root, "error").and_then(|e| s(e, "message"))))],
        Some("error") => vec![ChatEvent::Failed(codex_error(s(&root, "message")))],
        _ => Vec::new(),
    }
}

fn codex_error(text: Option<&str>) -> String {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return "Codex вернул ошибку без описания.".into() };
    let t = text.to_lowercase();
    if ["401", "unauthorized", "not logged in", "login"].iter().any(|k| t.contains(k)) {
        return "Codex не вошёл в аккаунт — выполните «codex login» в терминале.".into();
    }
    format!("Ошибка Codex: {}", text.trim())
}

// Synthetic lines in the shape seen from one real run of each CLI (claude 2.1.288 stream-json, codex 0.160.0 --json).
#[cfg(test)]
mod tests {
    use super::ChatEvent::*;
    use super::*;

    fn failed(e: Vec<ChatEvent>) -> String {
        match e.as_slice() {
            [Failed(m)] => m.clone(),
            other => panic!("expected one Failed, got {other:?}"),
        }
    }

    #[test]
    fn claude_init_gives_the_session_id() {
        let e = claude(r#"{"type":"system","subtype":"init","cwd":"C:\\tmp","session_id":"6e5a-1","tools":[],"model":"m"}"#);
        assert_eq!(e, [SessionStarted("6e5a-1".into())]);
    }

    #[test]
    fn claude_other_system_lines_are_ignored() {
        assert!(claude(r#"{"type":"system","subtype":"status","status":"requesting","session_id":"6e5a-1"}"#).is_empty());
        assert!(claude(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#).is_empty());
    }

    #[test]
    fn claude_text_delta_is_appended_text() {
        let e = claude(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Да, "}},"session_id":"s"}"#);
        assert_eq!(e, [TextDelta("Да, ".into())]);
    }

    #[test]
    fn claude_non_text_deltas_and_other_stream_events_are_ignored() {
        assert!(claude(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}}"#).is_empty());
        assert!(claude(r#"{"type":"stream_event","event":{"type":"message_start","message":{"content":[]}}}"#).is_empty());
    }

    #[test]
    fn claude_assistant_message_gives_its_text_blocks_concatenated() {
        let e = claude(r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"Раз "},{"type":"text","text":"два"}]},"parent_tool_use_id":null}"#);
        assert_eq!(e, [TextReplace("Раз два".into())]);
    }

    #[test]
    fn claude_assistant_message_without_text_gives_nothing() {
        assert!(claude(r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"x"}]}}"#).is_empty());
    }

    #[test]
    fn claude_successful_result_completes_with_the_final_text() {
        let e = claude(r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":11550,"num_turns":1,"result":"Да","session_id":"s"}"#);
        assert_eq!(e, [Completed(Some("Да".into()))]);
    }

    #[test]
    fn claude_error_result_fails_in_russian_with_a_login_hint_when_not_logged_in() {
        let m = failed(claude(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#));
        assert!(m.contains("войдите"), "{m}");
    }

    #[test]
    fn claude_error_result_without_text_still_fails_in_russian() {
        let m = failed(claude(r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#));
        assert!(m.contains("Claude Code") && m.chars().any(|c| ('а'..='я').contains(&c)), "{m}");
    }

    #[test]
    fn claude_garbage_is_ignored() {
        for line in ["", "not json", "[1,2]", r#"{"type":"result","is_err"#] {
            assert!(claude(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn codex_thread_started_gives_the_session_id() {
        assert_eq!(codex(r#"{"type":"thread.started","thread_id":"01a1-b7"}"#), [SessionStarted("01a1-b7".into())]);
    }

    #[test]
    fn codex_agent_message_replaces_the_text() {
        for t in ["item.updated", "item.completed"] {
            let e = codex(&format!(r#"{{"type":"{t}","item":{{"id":"item_0","type":"agent_message","text":"да"}}}}"#));
            assert_eq!(e, [TextReplace("да".into())], "{t}");
        }
    }

    #[test]
    fn codex_other_items_and_turn_started_are_ignored() {
        assert!(codex(r#"{"type":"turn.started"}"#).is_empty());
        assert!(codex(r#"{"type":"item.completed","item":{"id":"item_1","type":"reasoning","text":"thinking"}}"#).is_empty());
        assert!(codex(r#"{"type":"item.started","item":{"id":"item_2","type":"command_execution","command":"dir"}}"#).is_empty());
    }

    #[test]
    fn codex_turn_completed_completes() {
        assert_eq!(codex(r#"{"type":"turn.completed","usage":{"input_tokens":34800,"output_tokens":5}}"#), [Completed(None)]);
    }

    #[test]
    fn codex_turn_failed_fails_in_russian_with_the_message() {
        let m = failed(codex(r#"{"type":"turn.failed","error":{"message":"stream disconnected"}}"#));
        assert!(m.contains("stream disconnected") && m.contains("Codex"), "{m}");
    }

    #[test]
    fn codex_error_event_fails_and_auth_errors_get_a_login_hint() {
        assert!(failed(codex(r#"{"type":"error","message":"401 Unauthorized"}"#)).contains("codex login"));
    }

    #[test]
    fn codex_garbage_is_ignored() {
        for line in ["", "2026-11-07T19:55:13Z ERROR rmcp::transport::worker: quit", r#"{"type":"item.completed","item":{"type":"agent_message"}}"#] {
            assert!(codex(line).is_empty(), "{line}");
        }
    }
}
