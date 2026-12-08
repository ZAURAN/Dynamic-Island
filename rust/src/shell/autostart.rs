//! The Run value `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DynamicIsland` = `"<exe>" --autostart` (task 08).

use crate::features::FeatureCtx;
use std::path::Path;

/// The Run value for `exe`.
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\" --autostart", exe.display())
}

/// Writes or removes the Run value. Stub until task 08.
pub fn set(_enabled: bool) -> std::io::Result<()> {
    Ok(())
}

/// Whether the Run value points at this exe. Stub until task 08.
pub fn is_set() -> bool {
    false
}

/// Keeps the Run value in line with `settings.autostart` (only for `DynamicIsland.exe`, never in a sandbox).
/// Called at start and after every settings change. Stub until task 08.
pub fn apply(_ctx: &FeatureCtx) {}
