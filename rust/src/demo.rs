//! Demo scenes for `--demo <scene>` and `--shot <file> <scene>`. Each feature fills its own fake data in
//! `Feature::demo`; this file only holds what is not a feature's: the scene list and the settings they need.

use crate::app::settings::{AppSettings, IdleStyle};

/// The C# scenes (`Demo/DemoScenarios.cs`); features ignore the ones they don't know.
pub const SCENES: &[&str] = &[
    "idle", "sliver", "hidden-idle", "media", "media-peek", "media-expanded", "agents", "agents-compact", "permission", "done", "chat", "timer", "timer-done", "shelf", "volume", "battery", "download",
    "layout", "privacy", "bubble", "onboarding", "tour",
];

/// Settings a scene needs before anything starts (in memory only).
pub fn prepare_settings(scene: &str, s: &mut AppSettings) {
    match scene {
        "sliver" => s.idle_style = IdleStyle::Sliver,
        "hidden-idle" => s.idle_style = IdleStyle::Hidden,
        _ => {}
    }
}
