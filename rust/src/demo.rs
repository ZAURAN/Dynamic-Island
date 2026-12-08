//! Demo scenes for `--demo <scene>` and `--shot <file> <scene>`. Each feature fills its own fake data in
//! `Feature::demo`; this file only holds what is not a feature's: the scene list, the settings they need and the
//! «shell» scenes that check the island's own shape (C# `DemoScenarios`).

use crate::app::settings::{AppSettings, IdleStyle};
use crate::features::{FeatureCtx, Kind, Registry};

/// The C# scenes (`Demo/DemoScenarios.cs`); features ignore the ones they don't know.
pub const SCENES: &[&str] = &[
    "idle", "sliver", "hidden-idle", "media", "media-peek", "media-expanded", "agents", "agents-compact", "permission", "done", "chat", "timer", "timer-done", "shelf", "volume", "battery", "download",
    "layout", "privacy", "bubble", "onboarding", "tour", "shape-compact", "shape-peek", "shape-expanded",
];

/// Settings a scene needs before anything starts (in memory only).
pub fn prepare_settings(scene: &str, s: &mut AppSettings) {
    s.first_run_done = true;
    s.idle_style = match scene {
        "sliver" => IdleStyle::Sliver,
        "hidden-idle" => IdleStyle::Hidden,
        _ => IdleStyle::Pill,
    };
}

/// Feeds `scene` to every feature (they all count as active). Shell scenes reuse the music and agent demo data and
/// then set the island state themselves: compact, a sticky «done» peek over music, the expanded panel pinned open.
pub fn feed(reg: &mut Registry, ctx: &FeatureCtx, scene: &str) {
    let parts: &[&str] = match scene {
        "bubble" => &["media", "agents-compact"],
        "shape-compact" => &["media"],
        "shape-peek" => &["media", "done"],
        "shape-expanded" => &["media", "agents-compact"],
        _ => &[scene],
    };
    for part in parts {
        reg.demo(ctx, part);
    }
    if scene == "shape-expanded" {
        let mut hub = ctx.hub();
        hub.request_page(Kind::Media);
        hub.set_pinned(Kind::Media, true);
    }
}
