//! Our hook entries in `~/.claude/settings.json` and `~/.codex/hooks.json`: install, uninstall, never spoil a foreign file.

use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CODEX_TRUST_HINT: &str = "В Codex один раз выполните /hooks и доверьте хук Dynamic Island.";
const MARKER: &str = "/di-hook/";
const PERMISSION_CURL_SEC: u32 = 320;
const PERMISSION_TIMEOUT_SEC: u32 = 330;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::server::now_ms;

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

}
