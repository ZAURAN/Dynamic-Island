//! Demo scenes for `--demo <scene>` and `--shot <file> <scene>`. Each feature fills its own fake data in
//! `Feature::demo`; this file only holds what is not a feature's: the scene list, the settings they need, the tour and
//! the «shell» scenes that check the island's own shape and motion (C# `DemoScenarios`).

use crate::agents::hub::AgentPeek;
use crate::app::settings::{AppSettings, IdleStyle};
use crate::app::ui_thread::{Job, Poster};
use crate::app::{log, App};
use crate::features::{priority, FeatureCtx, Kind, PeekPayload, PeekRequest, Registry};
use std::time::Duration;

/// The C# scenes (`Demo/DemoScenarios.cs`, `All`) and those of the features C# never had; features ignore the ones they don't know.
pub const ALL: &[&str] = &[
    "idle", "sliver", "media", "media-peek", "media-expanded", "agents", "permission", "done", "chat", "timer", "timer-done", "volume", "battery", "download",
    "layout", "privacy", "network", "headphones", "brightness", "bubble", "onboarding", "tour",
];

/// Shell scenes: the island's shape, springs and transitions on music and agent data; `crash` checks the panic net.
pub const SHELL: &[&str] = &["hidden-idle", "shape-compact", "shape-peek", "shape-expanded", "shape-tour", "crash"];

/// What `tour` shows, in order, `TOUR_STEP` each: every scene of `ALL` but the tour itself.
pub fn tour_steps() -> Vec<&'static str> {
    ALL.iter().copied().filter(|s| *s != "tour").collect()
}

pub const TOUR_STEP: Duration = Duration::from_secs(3);

/// `shape-tour`: idle → compact → +bubble → peek → expanded → tab switch → collapse retargeted mid-flight → idle, looping.
pub const SHAPE_STEPS: usize = 8;
pub const SHAPE_STEP: Duration = Duration::from_millis(2200);

/// The idle style a scene shows.
pub fn idle_style(scene: &str) -> IdleStyle {
    match scene {
        "sliver" => IdleStyle::Sliver,
        "hidden-idle" => IdleStyle::Hidden,
        _ => IdleStyle::Pill,
    }
}

/// Settings a scene needs before anything starts (in memory only).
pub fn prepare_settings(scene: &str, s: &mut AppSettings) {
    s.first_run_done = true;
    s.idle_style = idle_style(scene);
}

/// The live `--demo`: the still scene, then whatever runs on a clock (the tour, `shape-tour`, `crash`).
pub fn feed(reg: &mut Registry, ctx: &FeatureCtx, scene: &str) {
    log::info(format!("demo scenario {scene}"));
    still(reg, ctx, scene);
    let poster = ctx.poster();
    match scene {
        "tour" => every(poster, TOUR_STEP, |i| {
            let steps = tour_steps();
            let step = steps[i % steps.len()];
            Box::new(move |app: &mut App| tour_to(app, step))
        }),
        "shape-tour" => every(poster.clone(), SHAPE_STEP, move |i| {
            let i = i - 1; // the first tick plays step 0
            if i % SHAPE_STEPS == 5 {
                after(poster.clone(), Duration::from_millis(140), Box::new(|app: &mut App| track_peek(&app.ctx)));
            }
            Box::new(move |app: &mut App| shape_step(&mut app.features, &app.ctx, i))
        }),
        "crash" => {
            after(poster.clone(), Duration::from_millis(800), Box::new(|_: &mut App| panic!("demo: panic in an event handler")));
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(1000));
                panic!("demo: panic in a thread");
            });
            after(
                poster,
                Duration::from_millis(2000),
                Box::new(|app: &mut App| {
                    still(&mut app.features, &app.ctx, "agents-compact");
                    app.ctx.hub().set_presence(Kind::Agents, priority::AGENT_WORKING);
                }),
            );
        }
        _ => {}
    }
}

/// What a scene shows at once (`--shot` stops here). Shell scenes reuse the music and agent demo data and then set
/// the island state themselves: compact, a sticky «done» peek over music, the expanded panel pinned open.
pub fn still(reg: &mut Registry, ctx: &FeatureCtx, scene: &str) {
    let parts: &[&str] = match scene {
        "tour" => &["idle"],
        "bubble" | "shape-expanded" => &["media", "agents-compact"],
        "shape-tour" => &["agents-compact"],
        "shape-compact" | "crash" => &["media"],
        "shape-peek" => &["media", "done"],
        _ => &[scene],
    };
    for part in parts {
        reg.demo(ctx, part);
    }
    let mut hub = ctx.hub();
    match scene {
        "shape-expanded" => {
            hub.request_page(Kind::Media);
            hub.set_pinned(Kind::Media, true);
        }
        "shape-tour" => hub.set_presence(Kind::Agents, 0), // the data is there; step 1 raises it
        _ => {}
    }
}

/// Back to a blank island between tour steps: features stop and start afresh (no demo state, peek, timer or pin
/// leaks into the next step), presence, peeks and privacy dots go, the panel closes. C# `ResetForTour`.
pub fn reset(reg: &mut Registry, ctx: &FeatureCtx) {
    reg.stop_all(ctx);
    let kinds = reg.kinds();
    *reg = Registry::new(ctx);
    let mut hub = ctx.hub();
    for _ in 0..16 {
        let Some(key) = hub.current_peek().map(|p| p.key.clone()) else { break };
        hub.dismiss_peek(&key);
    }
    for kind in kinds {
        hub.set_presence(kind, 0);
        hub.set_pinned(kind, false);
    }
    hub.set_privacy(false, false);
    hub.collapse();
}

/// One live tour step: reset, let the window close the panel, then the scene (the sliver step flips the idle style,
/// in memory only).
fn tour_to(app: &mut App, step: &'static str) {
    reset(&mut app.features, &app.ctx);
    let mut s = app.ctx.settings();
    s.idle_style = idle_style(step);
    app.island.apply_settings(&s);
    app.after_event();
    log::info(format!("tour step {step}"));
    still(&mut app.features, &app.ctx, step);
}

/// Step `i` of `shape-tour` (looping). Music comes and goes with its data (the feature keeps its own presence up).
pub fn shape_step(reg: &mut Registry, ctx: &FeatureCtx, i: usize) {
    match i % SHAPE_STEPS {
        0 => return reg.demo(ctx, "media"),
        7 => {
            if let Some(media) = reg.get(Kind::Media) {
                media.stop(ctx);
            }
        }
        _ => {}
    }
    let mut hub = ctx.hub();
    match i % SHAPE_STEPS {
        1 => hub.set_presence(Kind::Agents, priority::AGENT_DONE),
        2 => hub.request_peek(PeekRequest {
            kind: Kind::Agents,
            key: "agents-done".into(),
            duration: Duration::from_millis(1800),
            sticky: false,
            priority: priority::AGENT_DONE,
            payload: PeekPayload::new(AgentPeek::Done { project: "landing".into(), subtitle: "Все 34 теста прошли".into() }),
        }),
        3 => {
            hub.request_page(Kind::Media);
            hub.set_pinned(Kind::Media, true);
        }
        4 => hub.request_page(Kind::Agents),
        5 => {
            hub.set_pinned(Kind::Media, false);
            hub.collapse(); // the track peek follows 140 ms later and retargets the closing springs
        }
        6 => hub.set_presence(Kind::Agents, 0),
        _ => hub.set_presence(Kind::Media, 0),
    }
}

/// The music track peek of `shape-tour` step 5.
pub fn track_peek(ctx: &FeatureCtx) {
    ctx.hub().request_peek(PeekRequest { kind: Kind::Media, key: "media".into(), duration: Duration::from_millis(1600), sticky: false, priority: priority::MEDIA_PLAYING, payload: PeekPayload::none() });
}

/// Posts `job(1)`, `job(2)`, … to the UI thread every `period` (the process exit ends the thread).
fn every(poster: Poster, period: Duration, job: impl Fn(usize) -> Job + Send + 'static) {
    std::thread::spawn(move || {
        for i in 1.. {
            std::thread::sleep(period);
            poster.post(job(i));
        }
    });
}

fn after(poster: Poster, delay: Duration, job: Job) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        poster.post(job);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::SettingsStore;
    use crate::features::{IslandMode, IslandVisual};
    use crate::island::layout;
    use crate::ui::stage::Stage;
    use std::collections::HashMap;
    use std::time::Instant;

    fn ctx() -> FeatureCtx {
        let data = std::env::temp_dir().join(format!("di-demo-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&data);
        let paths = AppPaths::new(Some(&data), Some(&data.join("claude.json")), Some(&data.join("codex")));
        let store = SettingsStore::new(paths.settings_file.clone());
        let (poster, _rx) = Poster::channel();
        let mut settings = AppSettings::default();
        prepare_settings("tour", &mut settings);
        let args = AppArgs { demo: Some("tour".into()), ..Default::default() };
        FeatureCtx::new(paths, args, settings, store, poster)
    }

    #[test]
    fn tour_walks_every_scene_of_the_contract_three_seconds_each() {
        // C# DemoTourTests.Contract + network, headphones, brightness
        let contract = [
            "idle", "sliver", "media", "media-peek", "media-expanded", "agents", "permission", "done", "chat", "timer", "timer-done", "volume", "battery", "download",
            "layout", "privacy", "network", "headphones", "brightness", "bubble", "onboarding",
        ];
        assert_eq!(tour_steps(), contract);
        assert_eq!(TOUR_STEP, Duration::from_secs(3));
        assert_eq!(SHELL, ["hidden-idle", "shape-compact", "shape-peek", "shape-expanded", "shape-tour", "crash"]);
    }

    /// C# `Every_tour_step_shows_what_it_names_and_leaves_nothing_behind_for_the_next`, on the stage the window and
    /// `--shot` run (no window).
    #[test]
    fn every_tour_step_shows_what_it_names_and_leaves_nothing_behind_for_the_next() {
        let c = ctx();
        let mut reg = Registry::new(&c);
        let mut stage = Stage::new(true);
        let mut now = Instant::now();
        still(&mut reg, &c, "tour");
        let mut seen: HashMap<&str, IslandVisual> = HashMap::new();
        for step in tour_steps() {
            reset(&mut reg, &c);
            stage.set_idle_style(idle_style(step));
            stage.sync(&mut reg, &c, false, now);
            {
                let hub = c.hub();
                assert!(hub.primary().is_none() && hub.current_peek().is_none() && !hub.pinned() && hub.privacy() == (false, false), "{step}: a blank island");
            }
            still(&mut reg, &c, step);
            stage.sync(&mut reg, &c, false, now);
            for _ in 0..150 {
                now += Duration::from_millis(16);
                for f in reg.active() {
                    f.tick(now);
                }
                c.hub().tick(now);
                stage.sync(&mut reg, &c, false, now);
                stage.step(0.016, now);
            }
            seen.insert(step, stage.visual());
        }
        let mc = |s: &str| (seen[s].mode, seen[s].content);
        assert_eq!((seen["idle"].mode, seen["idle"].size), (IslandMode::Idle, layout::IDLE_PILL));
        assert_eq!((seen["sliver"].mode, seen["sliver"].size), (IslandMode::Idle, layout::IDLE_SLIVER));
        assert_eq!(mc("media"), (IslandMode::Compact, Some(Kind::Media)));
        assert_eq!(seen["media-peek"].mode, IslandMode::Peek);
        assert_eq!(mc("media-expanded"), (IslandMode::Expanded, Some(Kind::Media)));
        assert_eq!(mc("agents"), (IslandMode::Expanded, Some(Kind::Agents)));
        assert_eq!(mc("permission"), (IslandMode::Peek, Some(Kind::Agents)));
        assert_eq!(mc("chat"), (IslandMode::Expanded, Some(Kind::Chat)));
        assert_eq!(mc("timer"), (IslandMode::Compact, Some(Kind::Timer)));
        assert_eq!(mc("timer-done"), (IslandMode::Peek, Some(Kind::Timer)));
        assert_eq!(mc("volume"), (IslandMode::Peek, Some(Kind::Volume)));
        assert_eq!(mc("battery"), (IslandMode::Peek, Some(Kind::Battery)));
        assert_eq!(mc("download"), (IslandMode::Peek, Some(Kind::Downloads)));
        assert_eq!(mc("layout"), (IslandMode::Peek, Some(Kind::Keyboard)));
        assert_eq!(mc("privacy"), (IslandMode::Peek, Some(Kind::Privacy)));
        assert_eq!(mc("network"), (IslandMode::Peek, Some(Kind::Network)));
        assert_eq!(mc("headphones"), (IslandMode::Peek, Some(Kind::Headphones)));
        assert_eq!(mc("brightness"), (IslandMode::Peek, Some(Kind::Brightness)));
        assert_eq!(seen["bubble"].mode, IslandMode::Compact);
        assert!(seen["bubble"].bubble.is_some());
        assert_eq!(mc("onboarding"), (IslandMode::Expanded, Some(Kind::Onboarding)));
    }
}
