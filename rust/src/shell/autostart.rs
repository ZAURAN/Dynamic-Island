//! The Run value `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DynamicIsland` = `"<exe>" --autostart` (C# `AutostartService`).
//! The key path is a parameter so tests use `Software\DynamicIsland.Tests…`; a sandboxed run has no key at all (`run_key`).

use crate::app::log;
use crate::app::paths::AppPaths;
use crate::features::FeatureCtx;
use crate::platform::registry::{self, HKCU};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, REG_SZ};

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "DynamicIsland";

/// The Run value for `exe`.
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\" --autostart", exe.display())
}

/// None for `--demo` / `--data-dir`: a sandboxed run never reaches the real Run key.
pub fn run_key(paths: &AppPaths) -> Option<&'static str> {
    (!paths.sandboxed).then_some(RUN_KEY)
}

/// The value under `key`, if any.
pub fn current(key: &str) -> Option<String> {
    registry::read_string(HKCU, key, VALUE_NAME)
}

/// Writes `"<exe>" --autostart` under `key`. Only the app itself registers: any other file name is refused (logged, Ok).
pub fn enable(key: &str, exe: &Path) -> std::io::Result<()> {
    if !exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("DynamicIsland.exe")) {
        log::warn(format!("autostart refused for {}", exe.display()));
        return Ok(());
    }
    write(key, &command_line(exe))
}

/// Removes the value; missing key or value is fine.
pub fn disable(key: &str) -> std::io::Result<()> {
    check(unsafe { RegDeleteKeyValueW(HKCU, &HSTRING::from(key), &HSTRING::from(VALUE_NAME)) })
}

/// REG_SZ `VALUE_NAME` under HKCU\`key`, creating the key.
fn write(key: &str, value: &str) -> std::io::Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    check(unsafe { RegSetKeyValueW(HKCU, &HSTRING::from(key), &HSTRING::from(VALUE_NAME), REG_SZ.0, Some(data.as_ptr() as _), (data.len() * 2) as u32) })
}

/// Missing key or value counts as success.
fn check(e: WIN32_ERROR) -> std::io::Result<()> {
    match e {
        e if e.is_ok() || e == ERROR_FILE_NOT_FOUND => Ok(()),
        e => Err(std::io::Error::from_raw_os_error(e.0 as i32)),
    }
}

/// Makes `key` match `want`; no key (sandbox) → nothing. Failures are logged, never returned.
pub fn sync(key: Option<&str>, want: bool, exe: &Path) {
    let Some(key) = key else { return };
    let result = if want { enable(key, exe) } else { disable(key) };
    if let Err(e) = result {
        log::error(format!("autostart: {e}"));
    }
}

/// Whether the real Run value exists (read only).
pub fn is_set() -> bool {
    current(RUN_KEY).is_some()
}

/// Keeps the Run value in line with `settings.autostart`. Called at start and after every settings change
/// (the settings window just saves `autostart` through `update_settings`).
pub fn apply(ctx: &FeatureCtx) {
    match std::env::current_exe() {
        Ok(exe) => sync(run_key(ctx.paths()), ctx.settings().autostart, &exe),
        Err(e) => log::warn(format!("autostart: no exe path: {e}")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A test-only key under `HKCU\Software\DynamicIsland.Tests` — never the real Run key. Removed on drop.
    pub(crate) struct TestKey(pub String);

    impl TestKey {
        pub(crate) fn new(name: &str) -> Self {
            let k = Self(format!(r"Software\DynamicIsland.Tests\Rust-{name}-{}", std::process::id()));
            k.drop_tree();
            k
        }
    }

    impl TestKey {
        fn drop_tree(&self) {
            unsafe { _ = windows::Win32::System::Registry::RegDeleteTreeW(HKCU, &HSTRING::from(self.0.as_str())) };
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            self.drop_tree();
        }
    }

    #[test]
    fn enable_writes_quoted_exe_with_autostart_flag_and_disable_removes_it() {
        let k = TestKey::new("enable");
        assert_eq!(current(&k.0), None);
        enable(&k.0, Path::new(r"C:\Program Files\Dynamic Island\DynamicIsland.exe")).unwrap();
        assert_eq!(current(&k.0).as_deref(), Some("\"C:\\Program Files\\Dynamic Island\\DynamicIsland.exe\" --autostart"));
        disable(&k.0).unwrap();
        assert_eq!(current(&k.0), None);
        disable(&k.0).unwrap(); // idempotent
    }

    #[test]
    fn enable_twice_with_a_new_path_replaces_the_value() {
        let k = TestKey::new("twice");
        enable(&k.0, Path::new(r"C:\a\DynamicIsland.exe")).unwrap();
        enable(&k.0, Path::new(r"C:\b\DynamicIsland.exe")).unwrap();
        assert_eq!(current(&k.0).as_deref(), Some("\"C:\\b\\DynamicIsland.exe\" --autostart"));
    }

    #[test]
    fn only_dynamic_island_exe_registers() {
        let k = TestKey::new("other");
        enable(&k.0, Path::new(r"C:\x\dynamic_island-0123abcd.exe")).unwrap();
        assert_eq!(current(&k.0), None);
    }

    #[test]
    fn a_sandboxed_run_has_no_key_so_the_real_run_key_is_never_reachable() {
        let env = |_: &str| Some(r"C:\Users\u\AppData\Roaming".to_string());
        assert_eq!(run_key(&AppPaths::with_env(Some(Path::new(r"C:\tmp\di-sbx")), None, None, env)), None);
        assert_eq!(run_key(&AppPaths::with_env(None, None, None, env)), Some(RUN_KEY));
        sync(None, true, Path::new(r"C:\x\DynamicIsland.exe")); // no-op, no panic
    }
}
