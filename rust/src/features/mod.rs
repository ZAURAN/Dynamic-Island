//! Features ("вишки"): the trait every activity implements, what it may do (`FeatureCtx`) and the registry of them all.
//! A feature lives in its own file; adding or filling one never touches the window.

pub mod agents;
pub mod battery;
pub mod brightness;
pub mod chat;
pub mod downloads;
pub mod headphones;
pub mod keyboard;
pub mod media;
pub mod network;
pub mod onboarding;
pub mod privacy;
pub mod timer;
pub mod volume;

pub use crate::island::hub::ActivityHub;
pub use crate::island::peek::{PeekPayload, PeekRequest};
pub use crate::island::presenter::IslandVisual;
pub use crate::island::{priority, IslandMode, Kind};
pub use crate::ui::render::{Draw, Point, Rect};

use crate::app::args::AppArgs;
use crate::app::log;
use crate::app::paths::AppPaths;
use crate::app::settings::{AppSettings, SettingsStore};
use crate::app::ui_thread::{Job, Poster};
use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell, RefMut};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Where on the island a feature is drawn and clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Compact,
    Peek,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerKind {
    Move,
    Down,
    Up,
    /// Wheel delta in notches × 120 (`WM_MOUSEWHEEL`), positive = away from the user.
    Wheel(f64),
    Leave,
}

/// `pos` is in DIP, in the same local coordinates as the rects the feature got in `draw_*` for that area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub kind: PointerKind,
    pub pos: Point,
}

/// Keyboard input while the feature holds focus (`wants_focus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// `WM_KEYDOWN`: virtual-key code and modifiers.
    Down { vk: u16, ctrl: bool, shift: bool, alt: bool },
    /// `WM_CHAR`: one character (surrogate pairs already joined).
    Char(char),
}

/// One activity. All calls on the UI thread. Draw calls get a `Draw` whose origin is the area's top-left:
/// compact and peek — the shape; page — the page area under the tabs; bubble — the 36×36 bubble.
pub trait Feature: Any {
    fn kind(&self) -> Kind;
    /// Russian tab name: «Музыка», «Агенты», «Спросить», «Таймер» …
    fn title(&self) -> &'static str;
    /// Segoe Fluent Icons code point for the tab and the bubble.
    fn glyph(&self) -> &'static str;
    fn has_page(&self) -> bool {
        false
    }
    /// DIP, the whole island width in compact (clamped 140..420 by the layout).
    fn compact_width(&self) -> f64 {
        300.0
    }
    /// DIP of the page area; the window adds its chrome (tabs, padding).
    fn page_height(&self) -> f64 {
        0.0
    }
    /// `left` and `right` halves of the compact shape.
    fn draw_compact(&mut self, _d: &mut Draw, _left: Rect, _right: Rect) {}
    fn draw_peek(&mut self, _d: &mut Draw, _r: Rect, _payload: &PeekPayload) {}
    fn draw_page(&mut self, _d: &mut Draw, _r: Rect) {}
    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(self.glyph(), 18.0, r, crate::ui::widgets::WHITE);
    }
    /// True = handled (a handled `Down` captures the mouse until `Up`). Unhandled clicks open the page.
    fn on_pointer(&mut self, _ev: &Pointer, _area: Area) -> bool {
        false
    }
    /// Only while `wants_focus()` (the chat input).
    fn on_key(&mut self, _ev: &Key) -> bool {
        false
    }
    /// True = the window takes the keyboard (drops `WS_EX_NOACTIVATE`, activates, keeps the island open on this page)
    /// and sends `on_key` here; false again = the window gives the keyboard back to the previous window.
    fn wants_focus(&self) -> bool {
        false
    }
    /// The window lost the keyboard on its own (another window clicked, or Esc that `on_key` didn't handle; Esc also
    /// collapses the island): stop wanting focus.
    fn on_blur(&mut self) {}
    /// A file drag over the island: `true` on enter — return true to take the files (the island opens this page and
    /// stays open while dragging, the drop goes to `on_drop`); `false` when the drag leaves or drops.
    fn on_drag(&mut self, _over: bool) -> bool {
        false
    }
    /// Files dropped on the island.
    fn on_drop(&mut self, _paths: &[PathBuf]) -> bool {
        false
    }
    /// Every 50 ms and every frame. True = draw now and give another frame in ~33 ms (animations, clocks).
    fn tick(&mut self, _now: Instant) -> bool {
        false
    }
    /// Before anything starts, whatever the toggles: `--connect-*` (install, the app goes on) and `--disconnect-all`
    /// (uninstall; the app exits right after, nothing else runs). Don't start services here.
    fn handle_command_line(&mut self, _ctx: &FeatureCtx) {}
    /// Enabled in the settings: start services, publish presence.
    fn start(&mut self, _ctx: &FeatureCtx) {}
    /// Disabled: stop services. The registry clears the presence.
    fn stop(&mut self, _ctx: &FeatureCtx) {}
    /// `--demo` / `--shot`: fill with fake data for `scenario` (ignore unknown ones); the feature is not started.
    fn demo(&mut self, _ctx: &FeatureCtx, _scenario: &str) {}
}

/// Runs a feature call; a panic is logged and swallowed so one feature never takes the island down.
pub fn guard<R>(what: &str, f: impl FnOnce() -> R) -> Option<R> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            log::error(format!("{what}: feature panicked — island keeps running"));
            None
        }
    }
}

struct Shared {
    hub: RefCell<ActivityHub>,
    settings: RefCell<AppSettings>,
    store: SettingsStore,
    paths: AppPaths,
    args: AppArgs,
    poster: Poster,
    visual: Cell<IslandVisual>,
    settings_changed: Cell<bool>,
    services: RefCell<HashMap<TypeId, Rc<dyn Any>>>,
}

/// What a feature may do. Cheap to clone (keep one in the feature); UI thread only — for threads use `poster()`.
#[derive(Clone)]
pub struct FeatureCtx(Rc<Shared>);

impl FeatureCtx {
    pub fn new(paths: AppPaths, args: AppArgs, settings: AppSettings, store: SettingsStore, poster: Poster) -> Self {
        Self(Rc::new(Shared {
            hub: RefCell::new(ActivityHub::default()),
            settings: RefCell::new(settings),
            store,
            paths,
            args,
            poster,
            visual: Cell::new(IslandVisual::default()),
            settings_changed: Cell::new(false),
            services: RefCell::new(HashMap::new()),
        }))
    }

    /// Presence, peeks, page requests, pulse, redraw. Don't hold it across other ctx calls.
    pub fn hub(&self) -> RefMut<'_, ActivityHub> {
        self.0.hub.borrow_mut()
    }

    /// A snapshot of the current settings.
    pub fn settings(&self) -> AppSettings {
        self.0.settings.borrow().clone()
    }

    /// Changes, saves (atomically) and applies the settings: toggles start/stop features right after the call.
    pub fn update_settings(&self, change: impl FnOnce(&mut AppSettings)) {
        let mut s = self.settings();
        change(&mut s);
        if let Err(e) = self.0.store.save(&mut s) {
            log::warn(format!("settings not saved: {e}"));
        }
        *self.0.settings.borrow_mut() = s;
        self.0.settings_changed.set(true);
    }

    pub fn take_settings_changed(&self) -> bool {
        self.0.settings_changed.take()
    }

    pub fn paths(&self) -> &AppPaths {
        &self.0.paths
    }

    pub fn args(&self) -> &AppArgs {
        &self.0.args
    }

    pub fn is_demo(&self) -> bool {
        self.0.args.demo.is_some() || self.0.args.shot.is_some()
    }

    /// `Send` handle for threads: `poster().post_feature::<MyFeature>(|f, ctx| …)`.
    pub fn poster(&self) -> Poster {
        self.0.poster.clone()
    }

    pub fn post(&self, job: Job) {
        self.0.poster.post(job);
    }

    /// What the island shows right now.
    pub fn visual(&self) -> IslandVisual {
        self.0.visual.get()
    }

    pub fn set_visual(&self, v: IslandVisual) {
        self.0.visual.set(v);
    }

    /// Where `kind` is on screen now (the bubble does not count).
    pub fn visible_area(&self, kind: Kind) -> Option<Area> {
        let v = self.visual();
        if v.content != Some(kind) {
            return None;
        }
        match v.mode {
            IslandMode::Compact => Some(Area::Compact),
            IslandMode::Peek => Some(Area::Peek),
            IslandMode::Expanded => Some(Area::Page),
            _ => None,
        }
    }

    /// Text measuring outside drawing (`on_pointer`, `on_key`): wrap height, caret, hit index, selection rects.
    pub fn measure(&self) -> Rc<crate::ui::render::Measure> {
        self.service(crate::ui::render::Measure::new)
    }

    /// One shared instance per type, created on first use (e.g. the audio endpoint for media and volume).
    pub fn service<T: 'static>(&self, make: impl FnOnce() -> T) -> Rc<T> {
        let id = TypeId::of::<T>();
        if let Some(found) = self.0.services.borrow().get(&id) {
            return found.clone().downcast().expect("service type");
        }
        let made = Rc::new(make());
        self.0.services.borrow_mut().insert(id, made.clone());
        made
    }
}

struct Entry {
    feature: Box<dyn Feature>,
    /// Started (normal run) or filled by `demo` — drawn, ticked, has a tab.
    active: bool,
}

/// All features in tab order (C# module `Order`): Media, Agents, Chat, Timer, then the HUDs, Onboarding last.
pub struct Registry {
    items: Vec<Entry>,
}

impl Registry {
    pub fn new(ctx: &FeatureCtx) -> Self {
        let all: Vec<Box<dyn Feature>> = vec![
            Box::new(media::MediaFeature::new(ctx)),
            Box::new(agents::AgentsFeature::new(ctx)),
            Box::new(chat::ChatFeature::new(ctx)),
            Box::new(timer::TimerFeature::new(ctx)),
            Box::new(volume::VolumeFeature::new(ctx)),
            Box::new(battery::BatteryFeature::new(ctx)),
            Box::new(keyboard::KeyboardFeature::new(ctx)),
            Box::new(privacy::PrivacyFeature::new(ctx)),
            Box::new(downloads::DownloadsFeature::new(ctx)),
            Box::new(network::NetworkFeature::new(ctx)),
            Box::new(headphones::HeadphonesFeature::new(ctx)),
            Box::new(brightness::BrightnessFeature::new(ctx)),
            Box::new(onboarding::OnboardingFeature::new(ctx)),
        ];
        Self { items: all.into_iter().map(|feature| Entry { feature, active: false }).collect() }
    }

    pub fn kinds(&self) -> Vec<Kind> {
        self.items.iter().map(|e| e.feature.kind()).collect()
    }

    pub fn is_active(&self, kind: Kind) -> bool {
        self.items.iter().any(|e| e.active && e.feature.kind() == kind)
    }

    /// The feature of `kind`, active or not.
    pub fn get(&mut self, kind: Kind) -> Option<&mut dyn Feature> {
        self.items.iter_mut().find(|e| e.feature.kind() == kind).map(|e| e.feature.as_mut())
    }

    /// Active features (drawn and ticked).
    pub fn active(&mut self) -> impl Iterator<Item = &mut dyn Feature> + '_ {
        self.items.iter_mut().filter(|e| e.active).map(|e| e.feature.as_mut())
    }

    pub fn find<T: Feature>(&mut self) -> Option<&mut T> {
        self.items.iter_mut().find_map(|e| (e.feature.as_mut() as &mut dyn Any).downcast_mut::<T>())
    }

    /// Tabs of the expanded island: active features with a page, in order.
    pub fn tabs(&self) -> Vec<(Kind, &'static str, &'static str)> {
        self.items.iter().filter(|e| e.active && e.feature.has_page()).map(|e| (e.feature.kind(), e.feature.glyph(), e.feature.title())).collect()
    }

    pub fn handle_command_line(&mut self, ctx: &FeatureCtx) {
        for e in &mut self.items {
            guard("command line", || e.feature.handle_command_line(ctx));
        }
    }

    /// Starts and stops features to match the toggles in the settings (no-op in demo).
    pub fn sync(&mut self, ctx: &FeatureCtx) {
        if ctx.is_demo() {
            return;
        }
        let toggles = ctx.settings().features;
        for e in &mut self.items {
            let kind = e.feature.kind();
            let on = toggles.is_enabled(kind);
            if on && !e.active {
                e.active = guard("start", || e.feature.start(ctx)).is_some();
                if e.active {
                    log::info(format!("feature {kind:?} started"));
                }
            } else if !on && e.active {
                e.active = false;
                guard("stop", || e.feature.stop(ctx));
                ctx.hub().set_presence(kind, 0);
                log::info(format!("feature {kind:?} stopped"));
            }
        }
    }

    pub fn stop_all(&mut self, ctx: &FeatureCtx) {
        for e in self.items.iter_mut().filter(|e| e.active) {
            e.active = false;
            guard("stop", || e.feature.stop(ctx));
        }
    }

    /// Demo: every feature fills its fake data for `scenario` and counts as active.
    pub fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        for e in &mut self.items {
            e.active = true;
            guard("demo", || e.feature.demo(ctx, scenario));
        }
    }

    /// The first active feature that wants the keyboard.
    pub fn focus_wanted(&mut self) -> Option<Kind> {
        self.active().find(|f| guard("wants_focus", || f.wants_focus()).unwrap_or(false)).map(|f| f.kind())
    }

    /// A file drag entered the island: the first active feature that takes it.
    pub fn drag_enter(&mut self) -> Option<Kind> {
        self.active().find_map(|f| guard("drag", || f.on_drag(true)).unwrap_or(false).then(|| f.kind()))
    }

    pub fn drop_files(&mut self, paths: &[PathBuf]) -> bool {
        self.active().any(|f| guard("drop", || f.on_drop(paths)).unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(dir: &str) -> FeatureCtx {
        let data = std::env::temp_dir().join(format!("di-features-{dir}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&data);
        let paths = AppPaths::new(Some(&data), Some(&data.join("claude.json")), Some(&data.join("codex")));
        let store = SettingsStore::new(paths.settings_file.clone());
        let (poster, _rx) = Poster::channel();
        FeatureCtx::new(paths, AppArgs::default(), AppSettings::default(), store, poster)
    }

    #[test]
    fn registry_holds_every_kind_in_tab_order() {
        let c = ctx("kinds");
        let r = Registry::new(&c);
        use Kind::*;
        assert_eq!(r.kinds(), [Media, Agents, Chat, Timer, Volume, Battery, Keyboard, Privacy, Downloads, Network, Headphones, Brightness, Onboarding]);
    }

    #[test]
    fn toggles_start_and_stop_features_without_a_restart() {
        let c = ctx("toggles");
        let mut r = Registry::new(&c);
        c.update_settings(|s| {
            s.features.media = false;
            s.features.agents = false;
            s.features.timer = false;
        });
        r.sync(&c);
        assert!(r.is_active(Kind::Onboarding) && r.is_active(Kind::Chat) && !r.is_active(Kind::Timer));
        c.hub().set_presence(Kind::Chat, 30);
        c.update_settings(|s| {
            s.features.timer = true;
            s.features.chat = false;
        });
        assert!(c.take_settings_changed());
        r.sync(&c);
        assert!(r.is_active(Kind::Timer) && !r.is_active(Kind::Chat));
        assert_eq!(c.hub().presence(Kind::Chat), 0, "a stopped feature leaves the island");
        assert!(!c.settings().features.chat, "saved and visible through the context");
        r.stop_all(&c);
    }
}
