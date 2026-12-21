//! Знакомство: the first run — the island grows from a point, greets, says autostart is on and offers to connect the
//! Claude Code / Codex it found (C# `OnboardingModule`). The card is a page while there is something to decide, no tab
//! after; no compact presence; the greeting never sits on top of real activity.

use super::{Area, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::agents::connections::{self, Agent, Connections};
use crate::agents::hooks::CODEX_TRUST_HINT;
use crate::ui::render::{Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, BUTTON_FILL, RED, SECONDARY, WHITE};
use std::time::{Duration, Instant};

const PEEK_KEY: &str = "onboarding";
/// The card gives the island back after this long without an answer; the offer stays in the expanded view and in settings.
pub const PEEK_LIFETIME: Duration = Duration::from_secs(8);
const PEEK_DELAY: Duration = Duration::from_millis(1100);
const FINISH_DELAY: Duration = Duration::from_millis(1500);
pub const AUTOSTART_LINE: &str = "Запускается вместе с Windows — выключить в настройках";
const GLYPH: &str = "\u{E734}";
const BLUE: Rgba = (0.039, 0.518, 1.0, 1.0);
const CLAUDE: Rgba = (0.851, 0.467, 0.341, 1.0);
const CODEX: Rgba = (0.961, 0.961, 0.969, 1.0);
const ROW_H: f64 = 40.0;
const CHIP_H: f64 = 32.0;

#[derive(Default)]
pub struct OnboardingFeature {
    ctx: Option<FeatureCtx>,
    begun: bool,
    active: bool,
    demo: bool,
    /// Found on this machine: a row each.
    found: [bool; 2],
    connected: [bool; 2],
    later: [bool; 2],
    peek_at: Option<Instant>,
    finish_at: Option<Instant>,
    seen_serial: u64,
    /// «Подключить» and «Позже» per row, as last drawn.
    chips: Vec<(Rect, Agent, bool)>,
}

fn index(a: Agent) -> usize {
    if a == Agent::Codex { 1 } else { 0 }
}

impl OnboardingFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: Some(ctx.clone()), ..Self::default() }
    }

    /// The first run found these agents (the CLI, or its folder): greet and offer to connect them. Once per process.
    pub fn begin(&mut self, ctx: &FeatureCtx, claude: bool, codex: bool) {
        if self.begun {
            return;
        }
        self.begun = true;
        self.found = [claude, codex];
        self.active = claude || codex;
        self.refresh(ctx);
        self.seen_serial = Connections::get(ctx).serial();
        ctx.hub().intro();
        self.peek_at = Some(Instant::now() + if self.demo { Duration::from_millis(50) } else { PEEK_DELAY });
    }

    fn refresh(&mut self, ctx: &FeatureCtx) {
        for a in [Agent::Claude, Agent::Codex] {
            self.connected[index(a)] = !self.demo && connections::connected(ctx.paths(), a);
        }
    }

    /// Still asks for a decision: found, not connected, not postponed.
    fn pending(&self, a: Agent) -> bool {
        let i = index(a);
        self.found[i] && !self.connected[i] && !self.later[i]
    }

    /// Everything decided (connected or postponed) and nothing left to read: the card closes a moment later.
    fn after_change(&mut self, ctx: &FeatureCtx, now: Instant) {
        self.refresh(ctx);
        let conn = Connections::get(ctx);
        let open = self.pending(Agent::Claude) || self.pending(Agent::Codex) || conn.show_codex_hint() || conn.error().is_some();
        if !open && self.active {
            self.finish_at = Some(now + FINISH_DELAY);
        }
        ctx.hub().redraw();
    }

    fn finish(&mut self, ctx: &FeatureCtx) {
        self.active = false;
        let mut hub = ctx.hub();
        hub.dismiss_peek(PEEK_KEY);
        hub.set_pinned(Kind::Onboarding, false);
        hub.collapse();
    }

    fn texts(&self, ctx: &FeatureCtx) -> (Option<String>, bool) {
        let conn = Connections::get(ctx);
        (conn.error(), conn.show_codex_hint())
    }
}

impl Feature for OnboardingFeature {
    fn kind(&self) -> Kind {
        Kind::Onboarding
    }

    fn title(&self) -> &'static str {
        "Знакомство"
    }

    fn glyph(&self) -> &'static str {
        GLYPH
    }

    fn has_page(&self) -> bool {
        self.active
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn page_height(&self) -> f64 {
        let Some(ctx) = &self.ctx else { return 200.0 };
        let (error, hint) = self.texts(ctx);
        let rows = self.found.iter().filter(|f| **f).count() as f64;
        26.0 + 22.0 + 10.0 + 30.0 + rows * (ROW_H + 8.0) + if error.is_some() { 40.0 } else { 0.0 } + if hint { 44.0 } else { 0.0 }
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(GLYPH, 15.0, r, BLUE);
    }

    /// «Привет! Я Dynamic Island» with a blue badge, as the C# HUD peeks.
    fn draw_peek(&mut self, d: &mut Draw, r: Rect, _payload: &PeekPayload) {
        let cy = r.cy();
        widgets::circle(d, r.x + 18.0, cy, 44.0);
        d.icon(GLYPH, 44.0 * 0.45, Rect { x: r.x + 18.0, y: cy - 22.0, w: 44.0, h: 44.0 }, BLUE);
        widgets::peek_texts(d, r.x + 74.0, r.right(), cy, "Привет! Я Dynamic Island", "Запускаюсь вместе с Windows", SECONDARY);
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        let Some(ctx) = self.ctx.clone() else { return };
        let (error, hint) = self.texts(&ctx);
        self.chips.clear();
        let (x, w) = (r.x, r.w);
        let mut y = r.y;
        d.text("Подключите ИИ-агентов", Font::Title, Rect { x, y: y - 2.0, w, h: 26.0 }, WHITE);
        y += 26.0;
        d.text("Остров покажет, что они делают, и позволит отвечать на разрешения.", Font::Body, Rect { x, y, w, h: 20.0 }, SECONDARY);
        y += 22.0 + 6.0;
        for (agent, name, accent) in [(Agent::Claude, "Claude Code", CLAUDE), (Agent::Codex, "Codex", CODEX)] {
            let i = index(agent);
            if !self.found[i] {
                continue;
            }
            let cy = y + ROW_H / 2.0;
            d.text(name, Font::Compact, Rect { x, y: cy - 10.0, w: w / 2.0, h: 20.0 }, accent);
            let note = if self.connected[i] { Some("Подключено") } else if self.later[i] { Some("Позже — в настройках") } else { None };
            match note {
                Some(t) => {
                    let tw = d.text_width(t, Font::PeekSub) + 2.0;
                    d.text(t, Font::PeekSub, Rect { x: r.right() - tw, y: cy - 10.0, w: tw, h: 20.0 }, SECONDARY);
                }
                None => {
                    let later = Rect { x: r.right() - 72.0, y: cy - CHIP_H / 2.0, w: 72.0, h: CHIP_H };
                    let connect = Rect { x: later.x - 8.0 - 110.0, w: 110.0, ..later };
                    for (rect, label, is_connect) in [(connect, "Подключить", true), (later, "Позже", false)] {
                        d.round(rect, CHIP_H / 2.0, BUTTON_FILL);
                        let tw = d.text_width(label, Font::Compact) + 2.0;
                        let fg = if is_connect { WHITE } else { SECONDARY }; // «Позже» is the quieter choice
                        d.text(label, Font::Compact, Rect { x: rect.x + (rect.w - tw) / 2.0, y: cy - 10.0, w: tw, h: 20.0 }, fg);
                        self.chips.push((rect, agent, is_connect));
                    }
                }
            }
            y += ROW_H + 8.0;
        }
        if let Some(e) = &error {
            d.text_wrap(e, Font::Body, Rect { x, y: y + 6.0, w, h: 34.0 }, RED);
            y += 40.0;
        }
        if hint {
            d.text_wrap(CODEX_TRUST_HINT, Font::Caption, Rect { x, y: y + 6.0, w, h: 38.0 }, SECONDARY);
            y += 44.0;
        }
        d.text(AUTOSTART_LINE, Font::Caption, Rect { x, y: y + 10.0, w, h: 18.0 }, SECONDARY);
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area != Area::Page {
            return false;
        }
        let hit = self.chips.iter().find(|(r, ..)| r.contains(ev.pos.x, ev.pos.y)).map(|(_, a, c)| (*a, *c));
        let Some((agent, connect)) = hit else { return false };
        if ev.kind != PointerKind::Up {
            return ev.kind == PointerKind::Down;
        }
        let Some(ctx) = self.ctx.clone() else { return true };
        if connect {
            Connections::get(&ctx).connect(&ctx, agent); // never disconnects; a failure stays on the card as red text
        } else {
            self.later[index(agent)] = true;
        }
        self.seen_serial = Connections::get(&ctx).serial();
        self.after_change(&ctx, Instant::now());
        true
    }

    fn tick(&mut self, now: Instant) -> bool {
        let Some(ctx) = self.ctx.clone() else { return false };
        let mut changed = false;
        if self.peek_at.is_some_and(|t| now >= t) {
            self.peek_at = None;
            if self.demo || ctx.hub().primary().is_none() {
                // an agent / music already on: not over it
                let duration = if self.demo { Duration::ZERO } else if self.active { PEEK_LIFETIME } else { Duration::from_secs(6) };
                ctx.hub().request_peek(PeekRequest { kind: Kind::Onboarding, key: PEEK_KEY.into(), duration, sticky: self.demo, priority: 30, payload: PeekPayload::none() });
                changed = true;
            }
        }
        // something real appeared (agent working or asking, music, timer): the greeting steps aside
        if !self.demo && ctx.hub().primary().is_some() && ctx.hub().current_peek().is_some_and(|p| p.key == PEEK_KEY) {
            ctx.hub().dismiss_peek(PEEK_KEY);
            changed = true;
        }
        let serial = Connections::get(&ctx).serial();
        if self.begun && serial != self.seen_serial {
            self.seen_serial = serial; // connected or failed from the settings window
            self.after_change(&ctx, now);
            changed = true;
        }
        if self.finish_at.is_some_and(|t| now >= t) {
            self.finish_at = None;
            self.finish(&ctx);
            changed = true;
        }
        changed
    }

    /// The first run of this data folder (`firstRunDone` still false): `shell::firstrun` sets the flags right after.
    fn start(&mut self, ctx: &FeatureCtx) {
        if !ctx.is_demo() && !ctx.settings().first_run_done {
            let paths = ctx.paths();
            self.begin(ctx, connections::found(paths, Agent::Claude), connections::found(paths, Agent::Codex));
        }
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.active = false;
        self.peek_at = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if scenario != "onboarding" {
            return;
        }
        self.demo = true;
        self.begin(ctx, true, true);
        let mut hub = ctx.hub();
        hub.request_page(Kind::Onboarding);
        hub.set_pinned(Kind::Onboarding, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::temp;
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::SettingsStore;
    use crate::app::ui_thread::Poster;
    use crate::island::priority;

    fn ctx() -> FeatureCtx {
        let dir = temp("onboarding");
        let s = |p: std::path::PathBuf| p.to_string_lossy().into_owned();
        let args: Vec<String> = ["--data-dir".into(), s(dir.join("data")), "--claude-settings".into(), s(dir.join("c").join("settings.json")), "--codex-home".into(), s(dir.join("x"))].into();
        let args = AppArgs::parse(&args);
        let paths = AppPaths::new(args.data_dir.as_deref(), args.claude_settings.as_deref(), args.codex_home.as_deref());
        paths.ensure_created().unwrap();
        let store = SettingsStore::new(paths.settings_file.clone());
        let settings = store.load();
        let (poster, _rx) = Poster::channel();
        FeatureCtx::new(paths, args, settings, store, poster)
    }

    /// The card started with both agents found, 1.5 s later (it waits ~1.1 s before it peeks).
    fn make(before: impl FnOnce(&FeatureCtx)) -> (FeatureCtx, OnboardingFeature, Instant) {
        let c = ctx();
        before(&c);
        let mut card = OnboardingFeature::new(&c);
        let t0 = Instant::now();
        card.begin(&c, true, true);
        card.tick(t0 + Duration::from_millis(1500));
        (c, card, t0)
    }

    fn current_kind(c: &FeatureCtx) -> Option<Kind> {
        c.hub().current_peek().map(|p| p.kind)
    }

    // ───────── OnboardingYieldTests ─────────

    #[test]
    fn on_a_quiet_island_the_card_peeks_but_gives_up_after_eight_seconds_without_an_answer() {
        let (c, card, _) = make(|_| {});
        let (kind, sticky, duration) = c.hub().current_peek().map(|p| (p.kind, p.sticky, p.duration)).unwrap();
        assert_eq!((kind, sticky), (Kind::Onboarding, false));
        assert!((Duration::from_secs(1)..=Duration::from_secs(8)).contains(&duration));
        c.hub().tick(Instant::now() + Duration::from_secs(9));
        assert_eq!(current_kind(&c), None);
        assert!(card.has_page(), "the offer to connect stays reachable in the expanded view");
    }

    #[test]
    fn a_working_agent_or_music_already_present_keeps_the_card_from_peeking_at_all() {
        let (c, card, _) = make(|c| c.hub().set_presence(Kind::Agents, priority::AGENT_WORKING));
        assert_eq!(current_kind(&c), None);
        assert!(card.has_page());
    }

    #[test]
    fn activity_that_arrives_while_the_card_is_up_takes_the_island_back() {
        let (c, mut card, t0) = make(|_| {});
        assert_eq!(current_kind(&c), Some(Kind::Onboarding));
        c.hub().set_presence(Kind::Media, priority::MEDIA_PLAYING);
        card.tick(t0 + Duration::from_millis(1550));
        assert_eq!(current_kind(&c), None);
    }

    // ───────── the card's decisions ─────────

    #[test]
    fn later_on_both_rows_closes_the_card_and_nothing_found_means_no_page() {
        let (c, mut card, t0) = make(|_| {});
        card.later = [true, true];
        card.after_change(&c, t0);
        card.tick(t0 + Duration::from_secs(2));
        assert!(!card.has_page());
        let mut none = OnboardingFeature::new(&c);
        none.begin(&c, false, false);
        assert!(!none.has_page(), "no agent found: a greeting only");
    }

    #[test]
    fn connecting_from_the_card_writes_the_hooks_and_marks_the_row() {
        let (c, mut card, t0) = make(|_| {});
        Connections::get(&c).connect(&c, Agent::Claude);
        card.tick(t0 + Duration::from_millis(1600));
        assert!(card.connected[0] && !card.pending(Agent::Claude));
        assert!(card.pending(Agent::Codex) && card.has_page(), "Codex still to decide");
    }
}
