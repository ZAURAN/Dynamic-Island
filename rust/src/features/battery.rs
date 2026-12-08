//! Батарея: «Зарядка · N%» when the charger is plugged in, warnings at 20 % and 10 % (C# `BatteryFeature`,
//! `BatteryAlerts`). Silent on a PC without a battery. Also the HUD peek drawing shared by the four HUD features
//! (C# `ExtrasUi.HudPeek`): `Hud` + `hud_peek` + `show_hud`.

use super::{Feature, FeatureCtx, Kind, PeekPayload, PeekRequest};
use crate::platform::power::{self, PowerWatch};
use crate::ui::render::{Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, GREEN, ORANGE, RED, SECONDARY, WHITE};
use std::time::{Duration, Instant};

/// C# `BlueBrush`.
pub const BLUE: Rgba = (0.039, 0.518, 1.0, 1.0);

/// Content of a HUD peek (C# `HudPayload`): a glyph in a tinted circle, a title and an optional subtitle.
#[derive(Clone, Debug, PartialEq)]
pub struct Hud {
    pub glyph: &'static str,
    pub accent: Rgba,
    pub title: String,
    pub subtitle: Option<String>,
}

/// C# `ExtrasUi.HudPeek`: the 44-DIP badge (accent at 20 %) at the left, title over subtitle 12 DIP after it;
/// without a subtitle the title is centered.
pub fn hud_peek(d: &Draw, r: Rect, h: &Hud) {
    let cy = r.cy();
    let badge = Rect::new(r.x + 18.0, cy - 22.0, 44.0, 44.0);
    widgets::circle(d, badge.x, cy, 44.0, h.accent);
    d.icon(h.glyph, 44.0 * 0.45, badge, h.accent);
    let x = badge.right() + 12.0;
    match &h.subtitle {
        Some(sub) => widgets::peek_texts(d, x, r.right(), cy, &h.title, sub, SECONDARY),
        None => d.text(&h.title, Font::PeekTitle, Rect::new(x, cy - 11.0, r.right() - 18.0 - x, 22.0), WHITE),
    }
}

/// Draws the `Hud` payload of a peek (nothing if it has none).
pub fn draw_hud(d: &Draw, r: Rect, payload: &PeekPayload) {
    if let Some(h) = payload.get::<Hud>() {
        hud_peek(d, r, h);
    }
}

/// Shows `hud` as the peek `key` of `kind`; `sticky` (demo) ignores `duration`.
pub fn show_hud(ctx: &FeatureCtx, kind: Kind, key: &str, duration: Duration, sticky: bool, priority: i32, hud: Hud) {
    ctx.hub().request_peek(PeekRequest { kind, key: key.into(), duration, sticky, priority, payload: PeekPayload::new(hud) });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryAlert {
    None,
    Charging,
    Low,
    Critical,
}

/// Turns (percent, charging) readings into at most one alert per event: charger plugged in, 20 %, 10 % (each once
/// while discharging, re-armed after the charge rises above the threshold). The first reading is a silent baseline.
#[derive(Default)]
pub struct BatteryAlerts {
    init: bool,
    was_charging: bool,
    warned20: bool,
    warned10: bool,
}

impl BatteryAlerts {
    pub fn update(&mut self, percent: i32, charging: bool) -> BatteryAlert {
        if !self.init {
            (self.init, self.was_charging) = (true, charging);
            (self.warned20, self.warned10) = (percent <= 20, percent <= 10);
            return BatteryAlert::None;
        }
        if percent > 20 {
            self.warned20 = false;
        }
        if percent > 10 {
            self.warned10 = false;
        }
        let mut alert = BatteryAlert::None;
        if charging && !self.was_charging {
            alert = BatteryAlert::Charging;
        } else if !charging {
            if percent <= 10 && !self.warned10 {
                alert = BatteryAlert::Critical;
                (self.warned10, self.warned20) = (true, true);
            } else if percent <= 20 && !self.warned20 {
                alert = BatteryAlert::Low;
                self.warned20 = true;
            }
        }
        self.was_charging = charging;
        alert
    }
}

const PEEK_KEY: &str = "battery";
const POLL: Duration = Duration::from_secs(30);
const ICON_CHARGING: &str = "\u{E83E}";
const ICON_LOW: &str = "\u{E851}";
const ICON_CRITICAL: &str = "\u{E850}";

fn charging(percent: i32) -> Hud {
    Hud { glyph: ICON_CHARGING, accent: GREEN, title: format!("Зарядка · {percent}%"), subtitle: Some("Подключено к питанию".into()) }
}

fn low(percent: i32, accent: Rgba) -> Hud {
    let glyph = if percent <= 10 { ICON_CRITICAL } else { ICON_LOW };
    Hud { glyph, accent, title: format!("Низкий заряд · {percent}%"), subtitle: Some("Подключите зарядное устройство".into()) }
}

pub struct BatteryFeature {
    ctx: FeatureCtx,
    alerts: BatteryAlerts,
    last: Option<(i32, bool)>,
    /// Some while started on a PC with a battery.
    watch: Option<PowerWatch>,
    next_poll: Instant,
}

impl BatteryFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), alerts: BatteryAlerts::default(), last: None, watch: None, next_poll: Instant::now() }
    }

    /// Reads the battery; a changed (percent, charging) goes through `BatteryAlerts`.
    fn poll(&mut self) {
        if self.watch.is_none() {
            return;
        }
        let Some(now) = power::battery() else { return };
        if self.last == Some(now) {
            return;
        }
        self.last = Some(now);
        let (hud, priority, secs) = match self.alerts.update(now.0, now.1) {
            BatteryAlert::Charging => (charging(now.0), 45, 3.0),
            BatteryAlert::Low => (low(now.0, ORANGE), 65, 4.0),
            BatteryAlert::Critical => (low(now.0, RED), 80, 4.0),
            BatteryAlert::None => return,
        };
        show_hud(&self.ctx, Kind::Battery, PEEK_KEY, Duration::from_secs_f64(secs), false, priority, hud);
    }
}

impl Feature for BatteryFeature {
    fn kind(&self) -> Kind {
        Kind::Battery
    }

    fn title(&self) -> &'static str {
        "Батарея"
    }

    fn glyph(&self) -> &'static str {
        "\u{E83F}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        draw_hud(d, r, payload);
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(self.glyph(), 15.0, r, GREEN);
    }

    fn tick(&mut self, now: Instant) -> bool {
        if self.watch.is_some() && now >= self.next_poll {
            self.next_poll = now + POLL;
            self.poll();
        }
        false
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        // desktop PC: nothing to say
        let Some(now) = power::battery() else { return };
        self.alerts = BatteryAlerts::default();
        self.alerts.update(now.0, now.1); // baseline, silent
        self.last = Some(now);
        self.next_poll = Instant::now() + POLL;
        let poster = ctx.poster();
        self.watch = Some(PowerWatch::new(move || poster.post_feature::<BatteryFeature>(|f, _| f.poll())));
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.watch = None;
        self.last = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        let hud = match scenario {
            "battery" => charging(76),
            "battery-low" => low(20, ORANGE),
            "battery-critical" => low(10, RED),
            _ => return,
        };
        show_hud(ctx, Kind::Battery, PEEK_KEY, Duration::ZERO, true, 45, hud);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BatteryAlert::*;

    #[test]
    fn the_first_reading_is_a_silent_baseline_even_when_plugged_or_low() {
        assert_eq!(BatteryAlerts::default().update(15, true), None);
        assert_eq!(BatteryAlerts::default().update(8, false), None);
    }

    #[test]
    fn plugging_in_alerts_once() {
        let mut a = BatteryAlerts::default();
        a.update(60, false);
        assert_eq!(a.update(60, true), Charging);
        assert_eq!(a.update(60, true), None);
        assert_eq!(a.update(61, true), None);
    }

    #[test]
    fn each_threshold_alerts_once_while_discharging() {
        let mut a = BatteryAlerts::default();
        a.update(25, false);
        assert_eq!(a.update(21, false), None);
        assert_eq!(a.update(20, false), Low);
        assert_eq!(a.update(19, false), None);
        assert_eq!(a.update(11, false), None);
        assert_eq!(a.update(10, false), Critical);
        assert_eq!(a.update(9, false), None);
    }

    #[test]
    fn dropping_straight_below_10_gives_only_the_critical_alert() {
        let mut a = BatteryAlerts::default();
        a.update(25, false);
        assert_eq!(a.update(9, false), Critical);
        assert_eq!(a.update(8, false), None);
    }

    #[test]
    fn charging_above_20_rearms_the_thresholds() {
        let mut a = BatteryAlerts::default();
        a.update(25, false);
        assert_eq!(a.update(19, false), Low);
        assert_eq!(a.update(19, true), Charging);
        assert_eq!(a.update(50, true), None);
        assert_eq!(a.update(50, false), None);
        assert_eq!(a.update(20, false), Low);
    }

    #[test]
    fn no_low_alert_while_charging() {
        let mut a = BatteryAlerts::default();
        a.update(30, true);
        assert_eq!(a.update(15, true), None);
    }
}
