//! What the island window shows, without the window (C# `IslandWindow` minus Win32): springs for the shape, the gap,
//! the bubble and the alert; hover dwell; the content layers with the swap at 40 % of the morph; tabs, bubble,
//! privacy dots. `ui::window` feeds it input and frames; `--shot` settles it and paints once. UI thread only.
//! Coordinates are island units (`island::layout`): the window renders a unit as `islandScale` DIP.

use super::render::{scale_about, Draw, Font, Point, Rect, Recorded, Rgba};
use super::widgets::{BLACK, BUTTON_FILL, GREEN, ORANGE, SECONDARY, WHITE};
use crate::app::settings::{IdleStyle, IslandShape};
use crate::features::{guard, Area, FeatureCtx, Registry};
use crate::island::dots;
use crate::island::layout::{self, compact, IslandSize, BUBBLE_GAP, HOVER_MARGIN, IDLE_PILL, NOTCH_FLARE, TOP_GAP, WINDOW_W};
use crate::island::motion::{Feel, HoverDwell, Spring};
use crate::island::peek::PeekRequest;
use crate::island::presenter::{compute, IslandVisual, PresenterInput};
use crate::island::shape;
use crate::island::{IslandMode, Kind};
use std::time::{Duration, Instant};

/// Left/right/bottom padding of the expanded panel; pages are 560 − 2 × 20 = 520 DIP wide.
pub const PAGE_PADDING: f64 = 20.0;
pub const TAB_STRIP_H: f64 = 30.0;
/// A tab or the gear under the cursor.
const HOVER_FILL: Rgba = (0x76 as f32 / 255.0, 0x76 as f32 / 255.0, 0x80 as f32 / 255.0, 0x29 as f32 / 255.0);
pub const CENTER_X: f64 = WINDOW_W / 2.0;
/// How far down from the monitor top a foreground window counts as under the island: the gap plus the compact height.
pub const TUCK_PROBE_H: f64 = TOP_GAP + 36.0;
/// Content changes at 40 % of the morph (the shape's path, same spring).
const SWAP_AT: f64 = 0.4;
/// The leaving content is gone by 45 % of the morph; the arriving one fades in over the rest.
const LEAVE_END: f64 = 0.45;
/// Blur (DIP) of content at the far end of its fade.
const BLUR: f64 = 6.0;
/// A hotkey- or click-opened panel ignores the cursor for a moment.
const FORCE_GRACE: Duration = Duration::from_millis(1500);
/// The alert: the swell kicks in as the shape arrives at the peek; the glow pulses twice (0→0.9→0, 420 ms each way).
const ALERT_BEGIN: f64 = 0.3;
const GLOW_HALF: f64 = 0.42;
const GLOW_END: f64 = ALERT_BEGIN + 4.0 * GLOW_HALF;
const CAPTION_EMPTY: &str = "Здесь пока пусто";

/// Expanded chrome around the page: tab strip with more than one page, padding.
pub fn chrome(pages: usize) -> f64 {
    page_top(pages) + PAGE_PADDING
}

/// Top of the page area under the tabs.
pub fn page_top(pages: usize) -> f64 {
    if pages > 1 {
        12.0 + TAB_STRIP_H + 10.0
    } else {
        16.0
    }
}

/// Windows «animation effects» off: nothing overshoots, nothing shakes.
pub fn reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = windows::core::BOOL(1);
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ok.is_ok() && !on.as_bool()
}

#[derive(Clone)]
struct Layer {
    /// "c:Kind", "p:Kind:key", "e:Kind"; "" = nothing.
    key: String,
    visual: IslandVisual,
    pages: Vec<Kind>,
    peek: Option<PeekRequest>,
}

/// How a content layer looks mid-transition.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    alpha: f64,
    scale: f64,
    blur: f64,
}

/// The layer that comes in: from 40 % of the morph, out of a blur, growing from 94 %.
fn arriving(m: f64) -> Look {
    let t = ((m - SWAP_AT) / (1.0 - SWAP_AT)).clamp(0.0, 1.0);
    Look { alpha: ease_out(t), scale: 0.94 + 0.06 * t, blur: BLUR * (1.0 - t) }
}

/// The layer that goes: from `from` (its opacity when the morph began) to nothing by 45 %, blurring and shrinking.
fn leaving(m: f64, from: f64) -> Look {
    let t = (m / LEAVE_END).clamp(0.0, 1.0);
    Look { alpha: from * (1.0 - t), scale: 1.0 - 0.04 * t, blur: BLUR * t }
}

/// What the hub says, read once per recompute.
struct HubView {
    primary: Option<Kind>,
    secondary: Option<Kind>,
    peek: Option<PeekRequest>,
}

pub struct Stage {
    w: Spring,
    h: Spring,
    r: Spring,
    bubble_x: Spring,
    bubble_scale: Spring,
    shadow: Spring,
    /// Window top → shape top: `TOP_GAP`, or 0 for the «монобровь» and the sliver tucked over a maximized window's tabs.
    gap: Spring,
    alert: Spring,
    kick_at: Option<Instant>,
    glow_since: Option<Instant>,
    hover: HoverDwell,
    visual: Option<IslandVisual>,
    requested_page: Option<Kind>,
    pinned: bool,
    force: bool,
    force_since: Option<Instant>,
    hidden_fs: bool,
    hidden_user: bool,
    tucked: bool,
    idle_style: IdleStyle,
    shape: IslandShape,
    mic: bool,
    cam: bool,
    reserve: f64,
    bubble_kind: Option<Kind>,
    bubble_icon: Option<Kind>,
    current: Option<Layer>,
    old: Option<Layer>,
    pending: Option<Layer>,
    /// Content transition 0 → 1, tuned like the shape: the fades and the swap ride the shape's own curve.
    morph: Spring,
    /// Opacity of the leaving layer when its transition began (it may not have finished arriving).
    leave_from: f64,
    /// `islandScale`: only the gap depends on it here (it stays `TOP_GAP` DIP on screen).
    scale: f64,
    hub_changes: u64,
    tabs: Vec<(Kind, Rect)>,
    /// The tab under the cursor (hover fill).
    pub hot_tab: Option<Kind>,
    /// «Настройки» at the right end of the tab strip.
    gear: Option<Rect>,
    pub hot_gear: bool,
    pub reduced: bool,
}

impl Stage {
    pub fn new(reduced: bool) -> Self {
        let s = |v: f64| Spring::with(v, Feel::smooth().pick(reduced));
        Self {
            w: s(IDLE_PILL.w),
            h: s(IDLE_PILL.h),
            r: s(IDLE_PILL.r),
            bubble_x: s(CENTER_X),
            bubble_scale: Spring::with(0.0, Feel::gentle().pick(reduced)),
            shadow: Spring::new(0.0, 0.3, 1.0),
            gap: s(TOP_GAP),
            alert: Spring::new(1.0, 0.32, 0.35),
            kick_at: None,
            glow_since: None,
            hover: HoverDwell::default(),
            visual: None,
            requested_page: None,
            pinned: false,
            force: false,
            force_since: None,
            hidden_fs: false,
            hidden_user: false,
            tucked: false,
            idle_style: IdleStyle::Pill,
            shape: IslandShape::Island,
            mic: false,
            cam: false,
            reserve: 0.0,
            bubble_kind: None,
            bubble_icon: None,
            current: None,
            old: None,
            pending: None,
            morph: Spring::with(1.0, Feel::smooth().pick(reduced)),
            leave_from: 1.0,
            scale: 1.0,
            hub_changes: u64::MAX,
            tabs: Vec::new(),
            hot_tab: None,
            gear: None,
            hot_gear: false,
            reduced,
        }
    }

    /// What the island targets (the idle pill before the first layout).
    pub fn visual(&self) -> IslandVisual {
        self.visual.unwrap_or_default()
    }

    pub fn gap(&self) -> f64 {
        self.gap.value
    }

    pub fn is_hovering(&self) -> bool {
        self.hover.hovering
    }

    /// Hidden by fullscreen or the user and nothing left to animate: the window can get out of the way.
    pub fn wants_hidden(&self) -> bool {
        self.visual.is_some_and(|v| v.mode == IslandMode::Hidden) && (self.hidden_fs || self.hidden_user)
    }

    // ───────────────────────────── state from the window and the hub ─────────────────────────────

    /// Takes the hub's requests (page, collapse, intro, pulse, pin, privacy) and re-runs the layout.
    /// `window_pin` = the window's own reasons to stay open (keyboard focus, a file drag). True if anything changed.
    pub fn sync(&mut self, reg: &mut Registry, ctx: &FeatureCtx, window_pin: bool, now: Instant) -> bool {
        let (page, collapse, intro, pulse, pinned, privacy, changes) = {
            let mut hub = ctx.hub();
            (hub.take_requested_page(), hub.take_collapse(), hub.take_intro(), hub.take_pulse(), hub.pinned(), hub.privacy(), hub.changes())
        };
        let mut changed = changes != self.hub_changes || page.is_some() || collapse || intro || pulse;
        self.hub_changes = changes;
        if intro {
            self.intro();
        }
        if let Some(kind) = page {
            self.expand_to(kind, now);
        }
        if collapse {
            self.collapse();
        }
        changed |= self.set_pinned(pinned || window_pin);
        changed |= self.set_privacy(privacy.0, privacy.1);
        if pulse {
            self.alert(now);
        }
        changed | self.recompute(reg, ctx, intro, now)
    }

    /// Opens the expanded panel on `page` (hotkey, bubble click, a feature's `request_page`).
    pub fn expand_to(&mut self, page: Kind, now: Instant) {
        self.requested_page = Some(page);
        self.force = true;
        self.force_since = Some(now);
        self.hover.enter();
    }

    pub fn collapse(&mut self) {
        self.force = false;
        self.requested_page = None;
        self.hover.reset(true);
    }

    /// A tab click.
    pub fn select(&mut self, page: Kind) {
        self.requested_page = Some(page);
    }

    fn set_pinned(&mut self, pinned: bool) -> bool {
        if self.pinned == pinned {
            return false;
        }
        self.pinned = pinned;
        if !pinned && !self.hover.hovering {
            self.force = false;
            self.requested_page = None;
        }
        true
    }

    fn set_privacy(&mut self, mic: bool, cam: bool) -> bool {
        let changed = (self.mic, self.cam) != (mic, cam);
        (self.mic, self.cam) = (mic, cam);
        changed
    }

    pub fn set_hidden_by_fullscreen(&mut self, hidden: bool) -> bool {
        std::mem::replace(&mut self.hidden_fs, hidden) != hidden
    }

    pub fn set_hidden_by_user(&mut self, hidden: bool) -> bool {
        std::mem::replace(&mut self.hidden_user, hidden) != hidden
    }

    pub fn is_hidden_by_fullscreen(&self) -> bool {
        self.hidden_fs
    }

    pub fn set_tucked(&mut self, tucked: bool) -> bool {
        std::mem::replace(&mut self.tucked, tucked) != tucked
    }

    /// `islandScale` (already clamped); the caller re-runs the layout.
    pub fn set_scale(&mut self, k: f64) -> bool {
        std::mem::replace(&mut self.scale, k) != k
    }

    pub fn set_idle_style(&mut self, style: IdleStyle) -> bool {
        std::mem::replace(&mut self.idle_style, style) != style
    }

    /// «Форма острова»; the caller re-runs the layout.
    pub fn set_shape(&mut self, shape: IslandShape) -> bool {
        std::mem::replace(&mut self.shape, shape) != shape
    }

    fn is_notch(&self) -> bool {
        self.shape == IslandShape::Notch
    }

    /// The gap when nothing tucks the island, in island units.
    pub fn rest_gap(&self) -> f64 {
        if self.is_notch() { 0.0 } else { layout::gap(self.scale) }
    }

    /// The figure as the springs have it now, in shape coordinates (y = 0 is `gap` below the window top).
    fn outline(&self) -> Option<shape::Capsule> {
        let c = shape::build(IslandSize { w: self.w.value, h: self.h.value, r: self.r.value }, CENTER_X)?;
        Some(if self.is_notch() { c.hung() } else { c })
    }

    /// «Вздрагивание» (timer done): the figure swells 1→1.04 three times and glows orange; again restarts it.
    pub fn alert(&mut self, now: Instant) {
        if !self.reduced {
            self.kick_at = Some(now + Duration::from_secs_f64(ALERT_BEGIN));
        }
        self.glow_since = Some(now);
    }

    /// First-run entrance: grows from a 0×0 point with a pronounced bounce (damping 0.6).
    pub fn intro(&mut self) {
        let damping = if self.reduced { 1.0 } else { 0.6 };
        for s in [&mut self.w, &mut self.h, &mut self.r] {
            s.snap(0.0);
            s.retune(0.5, damping);
        }
        self.visual = None;
    }

    // ───────────────────────────── hover and clicks ─────────────────────────────

    /// The cursor in window DIP (polled). True if hovering changed (the layout was re-run).
    pub fn on_cursor(&mut self, x: f64, y: f64, reg: &mut Registry, ctx: &FeatureCtx, now: Instant) -> bool {
        if self.visual.is_none() || self.hidden_fs || self.hidden_user {
            return false;
        }
        if self.force && self.force_since.is_some_and(|t| now - t < FORCE_GRACE) {
            return false;
        }
        let zone = self.hover_zone();
        let near = inflate(zone, HOVER_MARGIN).contains(x, y) || (self.bubble_kind.is_some() && inflate(self.bubble_rect(), HOVER_MARGIN).contains(x, y));
        let was = self.hover.hovering;
        if !self.hover.update(zone.contains(x, y), near, now) {
            return false;
        }
        if !was {
            self.prefer_peek_page(reg);
        } else if !self.pinned {
            self.force = false;
            self.requested_page = None;
        }
        self.recompute(reg, ctx, false, now);
        true
    }

    /// A click on the island that no feature took: opens the panel (on the peek's page when it is a peek).
    pub fn press(&mut self, reg: &mut Registry, ctx: &FeatureCtx, now: Instant) {
        if matches!(self.visual().mode, IslandMode::Expanded | IslandMode::Hidden) {
            return;
        }
        self.prefer_peek_page(reg);
        self.hover.enter();
        self.recompute(reg, ctx, false, now);
    }

    /// Hovering a peek opens that activity's page.
    fn prefer_peek_page(&mut self, reg: &mut Registry) {
        let v = self.visual();
        if let Some(k) = v.content.filter(|_| v.mode == IslandMode::Peek) {
            if reg.is_active(k) && reg.get(k).is_some_and(|f| f.has_page()) {
                self.requested_page = Some(k);
            }
        }
    }

    /// From the window top (the transparent gap above the shape still catches hover) to the bottom of the shape;
    /// the sliver and the invisible «hidden» idle keep a pill-wide strip reaching 10 DIP past the shape.
    pub fn hover_zone(&self) -> Rect {
        let (w, h, gap) = (self.w.value.max(0.0), self.h.value.max(0.0), self.gap.value);
        if matches!(self.visual().mode, IslandMode::Hidden | IslandMode::Idle) && h < 10.0 {
            return Rect::new(CENTER_X - IDLE_PILL.w / 2.0, 0.0, IDLE_PILL.w, gap + h + 10.0);
        }
        Rect::new(CENTER_X - w / 2.0, 0.0, w, gap + h)
    }

    fn bubble_rect(&self) -> Rect {
        Rect::new(self.bubble_x.value - 18.0, self.gap.value, 36.0, 36.0)
    }

    /// Over something drawn: the shape, the bubble (the window must catch the mouse there).
    pub fn hit(&self, x: f64, y: f64) -> bool {
        self.shape_contains(x, y) || self.bubble_at(x, y).is_some()
    }

    pub fn shape_contains(&self, x: f64, y: f64) -> bool {
        self.outline().is_some_and(|c| c.contains(x, y - self.gap.value))
    }

    /// The bubble's activity when `(x, y)` is on it.
    pub fn bubble_at(&self, x: f64, y: f64) -> Option<Kind> {
        let k = self.bubble_kind?;
        let (cx, cy, r) = (self.bubble_x.value, self.gap.value + 18.0, 18.0 * self.bubble_scale.value.max(0.0));
        ((x - cx).powi(2) + (y - cy).powi(2) <= r * r).then_some(k)
    }

    pub fn tab_at(&self, x: f64, y: f64) -> Option<Kind> {
        if self.visual().mode != IslandMode::Expanded {
            return None;
        }
        self.tabs.iter().find(|(_, r)| r.contains(x, y)).map(|t| t.0)
    }

    pub fn gear_at(&self, x: f64, y: f64) -> bool {
        self.visual().mode == IslandMode::Expanded && self.gear.is_some_and(|r| r.contains(x, y))
    }

    /// The feature area under a window point, with the point in that area's local coordinates.
    pub fn area_at(&self, x: f64, y: f64) -> Option<(Kind, Area, Point)> {
        let l = self.current.as_ref()?;
        let kind = l.visual.content?;
        let r = self.layer_rect(l);
        if !r.contains(x, y) {
            return None; // the bubble, the dots strip, the transparent rest of the window
        }
        let local = |r: Rect| Point { x: x - r.x, y: y - r.y };
        match l.visual.mode {
            IslandMode::Compact => Some((kind, Area::Compact, local(r))),
            IslandMode::Peek => Some((kind, Area::Peek, local(r))),
            IslandMode::Expanded => {
                let page = page_rect(r, l.pages.len());
                (y >= page.y).then(|| (kind, Area::Page, local(page)))
            }
            _ => None,
        }
    }

    /// A window point in `area`'s local coordinates (a captured pointer outside the area).
    pub fn local(&self, area: Area, x: f64, y: f64) -> Point {
        let Some(l) = self.current.as_ref() else { return Point { x, y } };
        let r = self.layer_rect(l);
        let r = if area == Area::Page { page_rect(r, l.pages.len()) } else { r };
        Point { x: x - r.x, y: y - r.y }
    }

    // ───────────────────────────── state → targets ─────────────────────────────

    fn hub_view(ctx: &FeatureCtx) -> HubView {
        let hub = ctx.hub();
        HubView { primary: hub.primary(), secondary: hub.secondary(), peek: hub.current_peek().cloned() }
    }

    /// Re-runs the presenter and retargets everything. True if the target visual changed.
    pub fn recompute(&mut self, reg: &mut Registry, ctx: &FeatureCtx, keep_tune: bool, _now: Instant) -> bool {
        let hub = Self::hub_view(ctx);
        let mut pages: Vec<Kind> = reg.tabs().into_iter().map(|t| t.0).collect();
        let page = (!pages.is_empty()).then(|| {
            let want = self.requested_page.or(hub.primary).unwrap_or(Kind::Media);
            if pages.contains(&want) {
                want
            } else {
                hub.primary.filter(|p| pages.contains(p)).unwrap_or(pages[0])
            }
        });
        // the welcome card stands alone: no tab strip
        if page == Some(Kind::Onboarding) {
            pages = vec![Kind::Onboarding];
        }
        let input = PresenterInput {
            primary: hub.primary,
            secondary: hub.secondary,
            peek: hub.peek.as_ref().map(|p| p.kind),
            hovering: self.hover.hovering && !pages.is_empty(),
            pinned: self.pinned,
            force_expanded: self.force && !pages.is_empty(),
            requested_page: page,
            hidden_by_fullscreen: self.hidden_fs,
            hidden_by_user: self.hidden_user,
            idle_style: self.idle_style,
            compact_content_w: hub.primary.and_then(|k| reg.get(k)).map_or(300.0, |f| guard("compact width", || f.compact_width()).unwrap_or(300.0)),
            expanded_page_h: page.and_then(|k| reg.get(k)).map_or(160.0, |f| guard("page height", || f.page_height()).unwrap_or(160.0)) + chrome(pages.len()),
            tucked: self.tucked,
        };
        let v = compute(&input);
        self.reserve = dots::reserve(self.mic, self.cam, v.mode);
        let v = dots::widen(v, self.reserve);
        let changed = self.visual != Some(v);
        self.apply(v, pages, hub.peek, keep_tune);
        changed
    }

    fn apply(&mut self, v: IslandVisual, pages: Vec<Kind>, peek: Option<PeekRequest>, keep_tune: bool) {
        let prev = self.visual.replace(v);
        // the feel changes with the mode (or by intro) and holds until the transition is over
        if !keep_tune && prev.map(|p| p.mode) != Some(v.mode) {
            let expanding = v.mode == IslandMode::Expanded && prev.map(|p| p.mode) != Some(IslandMode::Expanded);
            let collapsing = (prev.map(|p| p.mode) == Some(IslandMode::Expanded) && v.mode != IslandMode::Expanded) || v.mode == IslandMode::Hidden;
            let feel = if expanding {
                Feel::gentle()
            } else if collapsing {
                Feel::snappy()
            } else {
                Feel::smooth()
            };
            // one family: size, corners, the gap and the bubble's travel move on the same curve
            for s in [&mut self.w, &mut self.h, &mut self.r, &mut self.gap, &mut self.bubble_x] {
                s.tune(feel.pick(self.reduced));
            }
        }
        self.w.target = v.size.w;
        self.h.target = v.size.h;
        self.r.target = if self.is_notch() { layout::notch_radius(v.size) } else { v.size.r };
        self.shadow.target = if v.mode == IslandMode::Expanded { 1.0 } else { 0.0 };
        // the «монобровь» grows out of the edge; the tucked sliver hugs it, clear of browser tabs
        self.gap.target = if self.tucked && v.mode == IslandMode::Idle { 0.0 } else { self.rest_gap() };
        let snap = prev.is_none() && !keep_tune;
        if snap {
            self.w.snap(v.size.w);
            self.h.snap(v.size.h);
            self.r.snap(self.r.target);
            self.gap.snap(self.gap.target);
        }
        self.update_bubble(v);
        self.update_content(v, pages, peek, snap);
    }

    fn update_bubble(&mut self, v: IslandVisual) {
        let right = CENTER_X + v.size.w / 2.0;
        if let Some(kind) = v.bubble {
            if self.bubble_kind != Some(kind) {
                if self.bubble_scale.value < 0.05 {
                    // split off the island's right side like a droplet
                    self.bubble_x.snap(CENTER_X + self.w.value.max(36.0) / 2.0 - 18.0);
                    self.bubble_scale.snap(0.3);
                }
                self.bubble_kind = Some(kind);
                self.bubble_icon = Some(kind);
            }
            let flare = if self.is_notch() { NOTCH_FLARE } else { 0.0 };
            self.bubble_x.target = right + flare + BUBBLE_GAP + 18.0;
            self.bubble_scale.target = 1.0;
        } else {
            self.bubble_kind = None;
            self.bubble_x.target = CENTER_X.max(right - 18.0); // merge back into the island
            self.bubble_scale.target = 0.0;
            if self.bubble_scale.value < 0.02 {
                self.bubble_x.snap(self.bubble_x.target); // nothing to see: no frames for it
            }
        }
    }

    fn key_for(v: &IslandVisual, peek: Option<&PeekRequest>) -> String {
        match (v.mode, v.content) {
            (IslandMode::Compact, Some(k)) => format!("c:{k:?}"),
            (IslandMode::Peek, Some(k)) => format!("p:{k:?}:{}", peek.map_or("", |p| p.key.as_str())),
            (IslandMode::Expanded, Some(k)) => format!("e:{k:?}"),
            _ => String::new(),
        }
    }

    fn update_content(&mut self, v: IslandVisual, pages: Vec<Kind>, peek: Option<PeekRequest>, snap: bool) {
        let key = Self::key_for(&v, peek.as_ref());
        let peek = peek.filter(|_| v.mode == IslandMode::Peek);
        if key == self.current.as_ref().map_or("", |c| c.key.as_str()) {
            if self.pending.take().is_some() {
                // came back before the swap: what's shown fades back in from where it got to
                let alpha = leaving(self.morph.value, self.leave_from).alpha;
                self.morph.snap(SWAP_AT + (1.0 - SWAP_AT) * (1.0 - (1.0 - alpha).cbrt()));
                self.morph.target = 1.0;
            }
            if let Some(c) = &mut self.current {
                // a feature's size changed, a page appeared, the same peek key got a new payload: same layer, new data
                c.visual = v;
                c.pages = pages;
                if peek.is_some() {
                    c.peek = peek;
                }
            }
            return;
        }
        if let Some(p) = self.pending.as_mut().filter(|p| p.key == key) {
            // re-layout mid-transition: build at the latest size
            p.visual = v;
            p.pages = pages;
            p.peek = peek;
            return;
        }
        let begins = self.pending.is_none(); // else the leaving layer keeps going, only the next one changed
        self.pending = Some(Layer { key, visual: v, pages, peek });
        if snap {
            self.swap(false);
            self.morph.snap(1.0);
        } else if begins {
            self.leave_from = arriving(self.morph.value).alpha;
            self.old = None;
            let (response, damping) = self.w.feel();
            self.morph.retune(response, damping);
            self.morph.snap(0.0);
            self.morph.target = 1.0;
        }
    }

    fn swap(&mut self, animate: bool) {
        let Some(next) = self.pending.take() else { return };
        self.old = self.current.take().filter(|_| animate);
        self.current = (!next.key.is_empty()).then_some(next);
    }

    // ───────────────────────────── frames ─────────────────────────────

    /// Advances everything by `dt` seconds. True while anything still moves (keep the frames coming).
    pub fn step(&mut self, dt: f64, now: Instant) -> bool {
        let mut moving = false;
        for s in [&mut self.w, &mut self.h, &mut self.r, &mut self.bubble_x, &mut self.bubble_scale, &mut self.shadow, &mut self.gap, &mut self.alert, &mut self.morph] {
            moving |= s.step(dt);
        }
        if self.kick_at.is_some_and(|t| now >= t) {
            self.kick_at = None;
            self.alert.kick(1.17);
            moving = true;
        }
        if self.pending.is_some() && (self.morph.value >= SWAP_AT || self.morph.at_rest()) {
            self.swap(true);
        }
        if self.old.is_some() && (self.morph.value >= LEAVE_END || self.morph.at_rest()) {
            self.old = None;
        }
        if self.bubble_scale.value < 0.02 && self.bubble_scale.target == 0.0 {
            self.bubble_icon = None;
        }
        moving | self.animating(now)
    }

    /// Something is still in flight: springs (the content morph too), a pending swap, the alert.
    pub fn animating(&self, now: Instant) -> bool {
        let springs = [&self.w, &self.h, &self.r, &self.bubble_x, &self.bubble_scale, &self.shadow, &self.gap, &self.alert, &self.morph];
        springs.iter().any(|s| !s.at_rest()) || self.pending.is_some() || self.old.is_some() || self.kick_at.is_some() || self.glow_since.is_some_and(|t| (now - t).as_secs_f64() < GLOW_END)
    }

    /// The content layers on screen with their look, leaving one first.
    fn layers(&self) -> Vec<(Layer, Look, bool)> {
        let m = self.morph.value;
        let mut out = Vec::new();
        if let Some(old) = &self.old {
            out.push((old.clone(), leaving(m, self.leave_from), false));
        }
        if let Some(cur) = &self.current {
            let look = if self.pending.is_some() { leaving(m, self.leave_from) } else { arriving(m) };
            out.push((cur.clone(), look, true));
        }
        out.retain(|l| l.1.alpha > 0.005);
        out
    }

    fn glow(&self, now: Instant) -> f64 {
        let Some(t) = self.glow_since.map(|t| (now - t).as_secs_f64() - ALERT_BEGIN) else { return 0.0 };
        if !(0.0..4.0 * GLOW_HALF).contains(&t) {
            return 0.0;
        }
        let phase = t % (2.0 * GLOW_HALF);
        let x = if phase < GLOW_HALF { phase / GLOW_HALF } else { 2.0 - phase / GLOW_HALF };
        0.9 * (x * std::f64::consts::FRAC_PI_2).sin()
    }

    // ───────────────────────────── painting ─────────────────────────────

    /// The content box of a layer in window DIP: compact follows the shape's width, peek and page keep their target size.
    fn layer_rect(&self, l: &Layer) -> Rect {
        let w = if l.visual.mode == IslandMode::Compact { (self.w.value - 2.0 * self.reserve).max(0.0) } else { l.visual.size.w - 2.0 * self.reserve };
        Rect::new(CENTER_X - w / 2.0, self.gap.value, w, l.visual.size.h)
    }

    /// Paints the island in window DIP (the window is cleared to transparent by the caller).
    pub fn paint(&mut self, d: &mut Draw, reg: &mut Registry, now: Instant) {
        let (w, h, gap) = (self.w.value.max(0.0), self.h.value, self.gap.value);
        // the «монобровь» swells from the edge it hangs on
        let alert = scale_about(self.alert.value, CENTER_X, if self.is_notch() { 0.0 } else { gap + h.max(0.0) / 2.0 });
        d.set_base(alert);
        d.set_origin(0.0, 0.0);
        d.alpha = 1.0;
        self.tabs.clear();
        self.gear = None;
        if let Some(c) = self.outline() {
            let rect = Rect::new(c.left, gap + c.top, c.w, c.h);
            let glow = self.glow(now);
            if glow > 0.01 {
                d.glow(rect, c.r, 26.0, (ORANGE.0, ORANGE.1, ORANGE.2, glow as f32));
            } else if self.shadow.value > 0.01 {
                d.glow(Rect { y: rect.y + 8.0, ..rect }, c.r, 24.0, (0.0, 0.0, 0.0, 0.35 * self.shadow.value.min(1.0) as f32));
            }
            // blurred layers are recorded first: the target can't change under the rounded clip
            let layers = self.layers();
            let recorded: Vec<Option<Recorded>> = layers
                .iter()
                .map(|(l, look, current)| (look.blur > 0.3).then(|| d.record(|d| self.draw_layer(d, l, look.alpha as f32, look.scale, alert, reg, *current))).flatten())
                .collect();
            d.set_base(alert);
            d.set_origin(0.0, 0.0);
            d.alpha = 1.0;
            d.round(rect, c.r, BLACK);
            if self.is_notch() {
                self.paint_flares(d, c.left, c.right(), h);
            }
            d.clip_round(rect, c.r, 1.0, |d| {
                for ((l, look, current), rec) in layers.iter().zip(&recorded) {
                    match rec {
                        Some(rec) => d.draw_blurred(rec, look.blur),
                        None => self.draw_layer(d, l, look.alpha as f32, look.scale, alert, reg, *current),
                    }
                }
            });
        }
        self.paint_bubble(d, alert, reg);
        self.paint_dots(d, w, h, gap);
        d.set_base(windows_numerics::Matrix3x2::identity());
        d.set_origin(0.0, 0.0);
        d.alpha = 1.0;
    }

    /// The concave corners where the «монобровь» meets the screen edge; they grow as it arrives there.
    fn paint_flares(&self, d: &Draw, left: f64, right: f64, h: f64) {
        // filled between the edge, the side and a quarter arc; 3 units into the body hide the seam
        const RIGHT: &str = "M -3 0 L 24 0 C 10.75 0 0 10.75 0 24 L -3 24 Z";
        const LEFT: &str = "M 27 0 L 0 0 C 13.25 0 24 10.75 24 24 L 27 24 Z";
        let s = NOTCH_FLARE.min(h / 2.0) * (1.0 - self.gap.value / layout::gap(self.scale)).clamp(0.0, 1.0);
        if s > 0.1 {
            let y = self.gap.value + s / 2.0;
            d.path(RIGHT, (right + s / 2.0, y), s, 0.0, BLACK);
            d.path(LEFT, (left - s / 2.0, y), s, 0.0, BLACK);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_layer(&mut self, d: &mut Draw, l: &Layer, alpha: f32, scale: f64, alert: windows_numerics::Matrix3x2, reg: &mut Registry, current: bool) {
        let (Some(kind), r) = (l.visual.content, self.layer_rect(l)) else { return };
        d.set_base(scale_about(scale, CENTER_X, self.gap.value) * alert);
        d.alpha = alpha;
        match l.visual.mode {
            IslandMode::Compact => {
                if let Some(f) = reg.get(kind) {
                    d.set_origin(r.x, r.y);
                    let half = r.w / 2.0;
                    guard("draw compact", || f.draw_compact(d, Rect::new(0.0, 0.0, half, r.h), Rect::new(half, 0.0, half, r.h)));
                }
            }
            IslandMode::Peek => {
                if let (Some(f), Some(p)) = (reg.get(kind), &l.peek) {
                    d.set_origin(r.x, r.y);
                    guard("draw peek", || f.draw_peek(d, Rect::new(0.0, 0.0, r.w, r.h), &p.payload));
                }
            }
            IslandMode::Expanded => {
                if l.pages.len() > 1 {
                    self.draw_tabs(d, l, r, kind, reg, current);
                }
                let page = page_rect(r, l.pages.len());
                d.set_origin(page.x, page.y);
                match reg.get(kind).filter(|f| f.has_page()) {
                    Some(f) => _ = guard("draw page", || f.draw_page(d, Rect::new(0.0, 0.0, page.w, page.h))),
                    None => {
                        let tw = d.text_width(CAPTION_EMPTY, Font::Caption);
                        d.text(CAPTION_EMPTY, Font::Caption, Rect::new((page.w - tw) / 2.0, 0.0, tw + 1.0, 16.0), SECONDARY);
                    }
                }
            }
            _ => {}
        }
        d.alpha = 1.0;
    }

    fn draw_tabs(&mut self, d: &mut Draw, l: &Layer, r: Rect, selected: Kind, reg: &mut Registry, current: bool) {
        d.set_origin(0.0, 0.0);
        let mut x = r.x + PAGE_PADDING;
        let y = r.y + 12.0;
        for &kind in &l.pages {
            let Some(f) = reg.get(kind) else { continue };
            let (title, glyph) = (f.title(), f.glyph());
            let w = 11.0 + 15.0 + 6.0 + d.text_width(title, Font::Compact) + 13.0;
            let tab = Rect::new(x, y, w, TAB_STRIP_H);
            let on = kind == selected;
            if on {
                d.round(tab, TAB_STRIP_H / 2.0, BUTTON_FILL);
            } else if self.hot_tab == Some(kind) {
                d.round(tab, TAB_STRIP_H / 2.0, HOVER_FILL);
            }
            let c = if on { WHITE } else { SECONDARY };
            d.icon(glyph, 14.0, Rect::new(x + 11.0, y, 15.0, TAB_STRIP_H), c);
            d.text(title, Font::Compact, Rect::new(x + 11.0 + 15.0 + 6.0, y, w - 32.0 - 13.0 + 2.0, TAB_STRIP_H), c);
            if current {
                self.tabs.push((kind, tab));
            }
            x += w + 4.0;
        }
        let gear = Rect::new(r.right() - PAGE_PADDING - TAB_STRIP_H, y, TAB_STRIP_H, TAB_STRIP_H);
        if self.hot_gear {
            d.round(gear, TAB_STRIP_H / 2.0, HOVER_FILL);
        }
        d.icon("\u{E713}", 15.0, gear, if self.hot_gear { WHITE } else { SECONDARY });
        if current {
            self.gear = Some(gear);
        }
    }

    fn paint_bubble(&mut self, d: &mut Draw, alert: windows_numerics::Matrix3x2, reg: &mut Registry) {
        let scale = self.bubble_scale.value.max(0.0);
        let Some(kind) = self.bubble_icon.filter(|_| scale > 0.02 || self.bubble_scale.target > 0.0) else { return };
        let (bx, by) = (self.bubble_x.value, self.gap.value);
        d.set_base(scale_about(scale, bx, by + 18.0) * alert);
        d.set_origin(bx - 18.0, by);
        d.alpha = 1.0;
        d.round(Rect::new(0.0, 0.0, 36.0, 36.0), 18.0, BLACK);
        d.alpha = ((scale - 0.6) / 0.4).clamp(0.0, 1.0) as f32;
        if d.alpha > 0.0 {
            if let Some(f) = reg.get(kind) {
                guard("draw bubble", || f.draw_bubble(d, Rect::new(0.0, 0.0, 36.0, 36.0)));
            }
        }
        d.alpha = 1.0;
    }

    fn paint_dots(&self, d: &mut Draw, w: f64, h: f64, gap: f64) {
        if !(self.mic || self.cam) || h <= 12.0 {
            return;
        }
        let b = dots::dots(IslandSize { w, h, r: 0.0 }, CENTER_X, self.mic, self.cam, self.reserve);
        d.set_origin(0.0, 0.0);
        let colors = [(self.mic, ORANGE), (self.cam, GREEN)];
        for (i, (_, c)) in colors.iter().filter(|c| c.0).enumerate() {
            let x = b.left + i as f64 * dots::STEP + 2.0;
            d.round(Rect::new(x, gap + b.top, dots::DOT, dots::DOT), dots::DOT / 2.0, *c);
        }
    }
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn inflate(r: Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

/// The page area inside an expanded layer box.
fn page_rect(r: Rect, pages: usize) -> Rect {
    let top = page_top(pages);
    Rect::new(r.x + PAGE_PADDING, r.y + top, (r.w - 2.0 * PAGE_PADDING).max(0.0), (r.h - top - PAGE_PADDING).max(0.0))
}

/// Compact width the tuck probe spans: the widest compact island.
pub fn tuck_probe_half_width() -> f64 {
    compact(f64::MAX).w / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::{AppSettings, SettingsStore};
    use crate::app::ui_thread::Poster;
    use crate::island::layout::IDLE_SLIVER;

    /// Removes the test's data folder when the test ends.
    struct Temp(std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn setup(name: &str) -> (Stage, Registry, FeatureCtx, Temp) {
        let data = std::env::temp_dir().join(format!("di-stage-{name}-{}", std::process::id()));
        let paths = AppPaths::new(Some(&data), Some(&data.join("claude.json")), Some(&data.join("codex")));
        let (poster, _rx) = Poster::channel();
        let ctx = FeatureCtx::new(paths, AppArgs::default(), AppSettings::default(), SettingsStore::new(data.join("settings.json")), poster);
        let mut reg = Registry::new(&ctx);
        reg.demo(&ctx, "-"); // every feature counts as active, no data
        (Stage::new(false), reg, ctx, Temp(data))
    }

    fn settle(s: &mut Stage, now: &mut Instant) {
        for _ in 0..600 {
            *now += Duration::from_millis(16);
            if !s.step(1.0 / 60.0, *now) {
                break;
            }
        }
    }

    #[test]
    fn the_intro_bounce_keeps_its_feel_through_later_syncs() {
        let (mut s, mut reg, ctx, _tmp) = setup("intro");
        let mut now = Instant::now();
        s.sync(&mut reg, &ctx, false, now);
        ctx.hub().intro();
        s.sync(&mut reg, &ctx, false, now);
        for _ in 0..2 {
            now += Duration::from_millis(50);
            s.step(0.05, now);
            s.sync(&mut reg, &ctx, false, now); // the cursor timer
        }
        assert!((s.w.feel().1 - 0.6).abs() < 1e-9, "damping {}", s.w.feel().1);
        s.expand_to(Kind::Agents, now);
        s.recompute(&mut reg, &ctx, false, now);
        s.sync(&mut reg, &ctx, false, now);
        assert!((s.h.feel().1 - Feel::gentle().damping).abs() < 1e-9, "the expand feel holds too: {}", s.h.feel().1);
    }

    #[test]
    fn areas_stop_at_the_layer_box() {
        let (mut s, mut reg, ctx, _tmp) = setup("area");
        let now = Instant::now();
        ctx.hub().set_presence(Kind::Media, 60);
        ctx.hub().set_presence(Kind::Agents, 40);
        s.sync(&mut reg, &ctx, false, now);
        let v = s.visual();
        assert_eq!((v.mode, v.bubble), (IslandMode::Compact, Some(Kind::Agents)));
        assert_eq!(s.area_at(CENTER_X, TOP_GAP + 18.0).map(|a| a.1), Some(Area::Compact));
        let bubble_x = CENTER_X + v.size.w / 2.0 + BUBBLE_GAP + 18.0;
        assert_eq!(s.area_at(bubble_x, TOP_GAP + 18.0), None, "the bubble is not the compact");
        assert_eq!(s.area_at(CENTER_X, 300.0), None, "nor the empty window below");
    }

    #[test]
    fn tuck_probe_covers_the_gap_and_the_compact_height() {
        assert_eq!(TUCK_PROBE_H, TOP_GAP + compact(0.0).h);
        assert_eq!(TUCK_PROBE_H, 44.0);
    }

    #[test]
    fn hover_zone_reaches_the_screen_edge_over_the_gap_in_every_state() {
        let (mut s, mut reg, ctx, _tmp) = setup("zone");
        let mut now = Instant::now();
        s.sync(&mut reg, &ctx, false, now);
        assert_eq!(s.hover_zone(), Rect::new(380.0 - 90.0, 0.0, 180.0, 8.0 + 30.0), "mouse at y = 0 over the pill hovers it");
        s.expand_to(Kind::Agents, now);
        s.recompute(&mut reg, &ctx, false, now);
        settle(&mut s, &mut now);
        let size = s.visual().size;
        assert_eq!(s.visual().mode, IslandMode::Expanded);
        let z = s.hover_zone();
        assert_eq!((z.y, z.w), (0.0, size.w));
        assert!((z.bottom() - (8.0 + size.h)).abs() < 0.1, "{z:?} vs {size:?}");
    }

    #[test]
    fn sliver_and_hidden_idle_hover_strip_runs_from_the_screen_edge_past_the_shape() {
        for (style, h) in [(IdleStyle::Sliver, 5.0), (IdleStyle::Hidden, 0.0)] {
            let (mut s, mut reg, ctx, _tmp) = setup("strip");
            s.set_idle_style(style);
            s.sync(&mut reg, &ctx, false, Instant::now());
            assert_eq!(s.hover_zone(), Rect::new(380.0 - 90.0, 0.0, 180.0, 8.0 + h + 10.0), "{style:?}");
        }
    }

    #[test]
    fn tucked_sliver_touches_the_screen_edge_and_untucking_springs_back_below_it() {
        let (mut s, mut reg, ctx, _tmp) = setup("tuck");
        let mut now = Instant::now();
        s.sync(&mut reg, &ctx, false, now);
        assert_eq!(s.gap(), 8.0, "the idle pill floats 8 DIP below the edge");
        s.set_tucked(true);
        s.recompute(&mut reg, &ctx, false, now);
        settle(&mut s, &mut now);
        assert_eq!(s.visual().size, IDLE_SLIVER);
        assert!(s.gap().abs() < 0.02, "the sliver sits on the edge, over no browser tab: {}", s.gap());
        assert_eq!(s.hover_zone(), Rect::new(380.0 - 90.0, 0.0, 180.0, s.gap() + 5.0 + 10.0));
        s.set_tucked(false);
        s.recompute(&mut reg, &ctx, false, now);
        now += Duration::from_millis(16);
        s.step(1.0 / 60.0, now);
        assert!((0.01..7.99).contains(&s.gap()), "springs, does not jump: {}", s.gap());
        settle(&mut s, &mut now);
        assert!((s.gap() - 8.0).abs() < 0.02);
    }

    #[test]
    fn the_notch_hangs_on_the_edge_in_every_state_and_switches_back_live() {
        let (mut s, mut reg, ctx, _tmp) = setup("notch");
        let mut now = Instant::now();
        s.set_shape(IslandShape::Notch);
        s.sync(&mut reg, &ctx, false, now);
        assert_eq!((s.gap(), s.r.value), (0.0, 10.0), "on the edge at once, tighter corners");
        assert!(s.shape_contains(290.5, 0.5), "square top corner catches the mouse");
        s.expand_to(Kind::Agents, now);
        s.recompute(&mut reg, &ctx, false, now);
        settle(&mut s, &mut now);
        assert_eq!((s.visual().mode, s.gap()), (IslandMode::Expanded, 0.0));
        s.set_shape(IslandShape::Island);
        s.recompute(&mut reg, &ctx, false, now);
        assert!(s.animating(now), "the change is animated, so it gets frames");
        settle(&mut s, &mut now);
        assert!((s.gap() - 8.0).abs() < 0.02);
        assert!(!s.shape_contains(CENTER_X - 279.5, 8.5), "rounded again");
    }

    #[test]
    fn the_gear_sits_right_of_every_tab_and_only_in_the_open_panel() {
        let (mut s, mut reg, ctx, _tmp) = setup("gear");
        let mut now = Instant::now();
        s.expand_to(Kind::Agents, now);
        s.sync(&mut reg, &ctx, false, now);
        settle(&mut s, &mut now);
        crate::ui::render::render_to_bitmap(760, 468, 1.0, |p| p.frame(BLACK, 0.0, |d| s.paint(d, &mut reg, now))).unwrap();
        let gear = s.gear.expect("drawn with the tabs");
        let (x, y) = (gear.x + 15.0, gear.cy());
        assert!(s.gear_at(x, y) && s.tab_at(x, y).is_none() && s.area_at(x, y).is_none());
        assert!(s.tabs.len() > 1 && s.tabs.iter().all(|t| t.1.right() < gear.x), "no tab runs under the gear");
        s.collapse();
        s.recompute(&mut reg, &ctx, false, now);
        assert!(!s.gear_at(x, y), "gone with the panel");
    }

    #[test]
    fn content_swaps_at_40_percent_of_the_shape_path_not_before() {
        let (mut s, mut reg, ctx, _tmp) = setup("swap");
        let mut now = Instant::now();
        s.sync(&mut reg, &ctx, false, now);
        s.expand_to(Kind::Agents, now);
        s.recompute(&mut reg, &ctx, false, now);
        assert!(s.current.is_none() && s.pending.is_some(), "the idle pill has no content yet");
        let (from, to) = (s.h.value, s.h.target);
        let mut swapped_at = None;
        for _ in 0..600 {
            now += Duration::from_millis(16);
            s.step(1.0 / 60.0, now);
            if s.current.is_some() {
                swapped_at = Some((s.h.value - from) / (to - from));
                break;
            }
        }
        let p = swapped_at.expect("the expanded content never arrived");
        assert!((0.4..0.75).contains(&p), "swapped at {p:.2} of the path");
        assert_eq!(s.area_at(380.0, 8.0 + 60.0).map(|a| (a.0, a.1)), Some((Kind::Agents, Area::Page)));
    }

    #[test]
    fn same_layer_takes_a_new_size_without_a_transition() {
        let (mut s, mut reg, ctx, _tmp) = setup("relayout");
        let now = Instant::now();
        s.expand_to(Kind::Agents, now);
        s.sync(&mut reg, &ctx, false, now); // first layout snaps, content is there at once
        let before = s.current.as_ref().map(|c| c.visual.size.w).unwrap();
        s.set_privacy(true, false);
        s.recompute(&mut reg, &ctx, false, now);
        assert!(s.pending.is_none(), "same key: no swap");
        assert_eq!(s.current.as_ref().unwrap().visual.size.w, before + 2.0 * (dots::STEP + dots::PAD), "the island widened around the dot");
    }

    #[test]
    fn collapse_needs_the_cursor_to_leave_before_hover_opens_it_again() {
        let (mut s, mut reg, ctx, _tmp) = setup("collapse");
        let mut now = Instant::now();
        s.sync(&mut reg, &ctx, false, now);
        s.expand_to(Kind::Agents, now);
        s.recompute(&mut reg, &ctx, false, now);
        s.collapse();
        s.recompute(&mut reg, &ctx, false, now);
        assert_eq!(s.visual().mode, IslandMode::Idle);
        for _ in 0..10 {
            now += Duration::from_millis(50);
            s.on_cursor(380.0, 10.0, &mut reg, &ctx, now);
        }
        assert!(!s.is_hovering(), "the cursor never left");
    }

    #[test]
    fn content_fades_out_blurred_then_the_new_one_fades_in_without_a_jump() {
        let (mut s, mut reg, ctx, _tmp) = setup("fade");
        let mut now = Instant::now();
        ctx.hub().set_presence(Kind::Media, 60);
        s.sync(&mut reg, &ctx, false, now);
        assert_eq!(s.layers().iter().map(|l| l.1).collect::<Vec<_>>(), [Look { alpha: 1.0, scale: 1.0, blur: 0.0 }], "the compact at rest is sharp");
        s.expand_to(Kind::Media, now);
        s.recompute(&mut reg, &ctx, false, now);
        let (mut last_old, mut last_new, mut blurred_both) = (1.0, 0.0, (false, false));
        for _ in 0..120 {
            now += Duration::from_millis(16);
            s.step(1.0 / 60.0, now);
            for (l, look, _) in s.layers() {
                if l.key.starts_with("c:") {
                    assert!(look.alpha <= last_old + 1e-9 && last_old - look.alpha < 0.4, "the compact only fades out, smoothly: {last_old} → {}", look.alpha);
                    last_old = look.alpha;
                    blurred_both.0 |= look.blur > 1.0 && look.scale < 1.0;
                } else {
                    assert!(look.alpha + 1e-9 >= last_new && look.alpha - last_new < 0.4, "the page only fades in, smoothly: {last_new} → {}", look.alpha);
                    assert!(last_new > 0.0 || look.alpha < 0.3, "the page starts faint, not at once: {}", look.alpha);
                    last_new = look.alpha;
                    blurred_both.1 |= look.blur > 1.0 && look.scale < 1.0;
                }
            }
        }
        assert_eq!(blurred_both, (true, true), "both blur and scale on their way");
        let end: Vec<Look> = s.layers().iter().map(|l| l.1).collect();
        assert_eq!(end, [Look { alpha: 1.0, scale: 1.0, blur: 0.0 }], "the page ends sharp and alone");
        assert!(!s.animating(now), "and nothing is left to draw");
    }

    #[test]
    fn the_gap_stays_8_dip_at_any_island_size() {
        for k in [0.85, 1.2] {
            let (mut s, mut reg, ctx, _tmp) = setup("scale");
            let mut now = Instant::now();
            s.set_scale(k);
            s.sync(&mut reg, &ctx, false, now);
            settle(&mut s, &mut now);
            assert!((s.gap() * k - 8.0).abs() < 0.02, "{k}: {} units", s.gap());
        }
    }
}
