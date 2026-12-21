//! Громкость: a HUD peek when the system volume changes from outside (C# `VolumeModule`). No page, no presence.
//! Changes arrive from `IAudioEndpointVolumeCallback` (see `media::audio`) through `on_volume`.

use super::media::{shared_audio, SharedAudio};
use super::{priority, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest};
use crate::ui::render::{Draw, Font, Rect};
use crate::ui::widgets::{self, BLACK, SECONDARY, TERTIARY, WHITE};
use std::time::{Duration, Instant};

const VOLUME_PEEK: Duration = Duration::from_millis(1500);
const PEEK_KEY: &str = "volume";
const PEEK_PADDING: f64 = 18.0;
const ICON_OFF: &str = "\u{E992}";
const ICON_VOL_1: &str = "\u{E993}";
const ICON_VOL_2: &str = "\u{E994}";
const ICON_VOL_3: &str = "\u{E995}";

/// Whether a volume notification shows the HUD: a visible change (endpoint notifications repeat per channel)
/// made by someone else — the island's own slider, wheel and mute on the media page don't peek.
pub fn hud_peeks(last: Option<(f32, bool)>, now: (f32, bool), own: bool) -> bool {
    !own && changed(last, now)
}

fn changed(last: Option<(f32, bool)>, now: (f32, bool)) -> bool {
    !matches!(last, Some((l, m)) if m == now.1 && (l - now.0).abs() < 0.005)
}

/// The level peek (volume, brightness): `icon(d, x, cy)` 20 DIP at the left, the bar, the level in numbers.
pub fn draw_level(d: &Draw, r: Rect, value: f64, dim: bool, icon: impl FnOnce(&Draw, f64, f64)) {
    let cy = r.cy();
    icon(d, r.x + PEEK_PADDING, cy);
    let x = r.x + PEEK_PADDING + 34.0;
    // right-aligned in a box as wide as «100» so the bar never shifts while the level changes
    let slot = d.text_width("100", Font::Compact) + 2.0;
    let right = r.right() - PEEK_PADDING;
    let track = Rect { x, y: cy - 3.0, w: right - slot - 12.0 - x, h: 6.0 };
    widgets::progress(d, track, value, if dim { TERTIARY } else { WHITE });
    let level = format!("{}", (value * 100.0).round() as i64);
    let w = d.text_width(&level, Font::Compact) + 2.0;
    d.text(&level, Font::Compact, Rect { x: right - w, y: cy - 10.0, w, h: 20.0 }, if dim { TERTIARY } else { SECONDARY });
}

pub struct VolumeFeature {
    ctx: FeatureCtx,
    audio: Option<SharedAudio>,
    /// Last seen level (0..1) and mute.
    last: Option<(f32, bool)>,
    /// `--demo volume`: the level sweeps like a dragged slider.
    demo_from: Option<Instant>,
}

impl VolumeFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), audio: None, last: None, demo_from: None }
    }

    /// Every master volume / mute change of the default output (posted from the COM thread).
    pub fn on_volume(&mut self, level: f32, muted: bool, own: bool) {
        // the media page shows the level too
        self.ctx.hub().redraw();
        if self.audio.is_none() && self.demo_from.is_none() {
            return;
        }
        let now = (level, muted);
        let peek = hud_peeks(self.last, now, own);
        if changed(self.last, now) {
            self.last = Some(now);
        }
        if peek {
            let sticky = self.demo_from.is_some();
            self.ctx.hub().request_peek(PeekRequest { kind: Kind::Volume, key: PEEK_KEY.into(), duration: VOLUME_PEEK, sticky, priority: priority::VOLUME, payload: PeekPayload::none() });
        }
    }

    /// Speaker with 1–3 waves by level; muted (or 0) → the speaker struck through, like iOS.
    fn speaker(d: &Draw, (level, muted): (f32, bool), x: f64, cy: f64, size: f64) {
        let off = muted || level < 0.005;
        let glyph = if off {
            ICON_OFF
        } else if level < 0.34 {
            ICON_VOL_1
        } else if level < 0.67 {
            ICON_VOL_2
        } else {
            ICON_VOL_3
        };
        let b = size * 1.1;
        let r = Rect { x, y: cy - b / 2.0, w: b, h: b };
        d.icon(glyph, size, r, WHITE);
        if off {
            let (a, z) = ((r.x + size * 0.12, r.y + size * 0.12), (r.x + size * 0.98, r.y + size * 0.98));
            d.line(a, z, 4.5, BLACK);
            d.line(a, z, 1.8, WHITE);
        }
    }
}

impl Feature for VolumeFeature {
    fn kind(&self) -> Kind {
        Kind::Volume
    }

    fn title(&self) -> &'static str {
        "Громкость"
    }

    fn glyph(&self) -> &'static str {
        "\u{E767}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, _payload: &PeekPayload) {
        let v = self.last.unwrap_or((0.0, false));
        draw_level(d, r, v.0 as f64, v.1, |d, x, cy| Self::speaker(d, v, x, cy, 20.0));
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        Self::speaker(d, self.last.unwrap_or((1.0, false)), r.x + (r.w - 16.5) / 2.0, r.cy(), 15.0);
    }

    fn tick(&mut self, now: Instant) -> bool {
        if let Some(audio) = &self.audio {
            audio.borrow_mut().follow_default(now);
        }
        if let Some(from) = self.demo_from {
            let s = (now - from).as_secs_f64();
            self.on_volume((0.62 + 0.3 * (s * 0.9).sin()) as f32, s % 12.0 > 10.0, false);
        }
        false
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        let audio = shared_audio(ctx);
        self.last = audio.borrow().volume();
        self.audio = Some(audio);
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.audio = None;
        self.last = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, _ctx: &FeatureCtx, scenario: &str) {
        if scenario == "volume" {
            self.demo_from = Some(Instant::now());
            self.on_volume(0.62, false, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outside_change_peeks() {
        assert!(hud_peeks(None, (0.5, false), false));
        assert!(hud_peeks(Some((0.5, false)), (0.52, false), false));
        assert!(hud_peeks(Some((0.5, false)), (0.5, true), false), "mute alone is a change");
    }

    #[test]
    fn per_channel_repeats_do_not_peek() {
        assert!(!hud_peeks(Some((0.5, false)), (0.503, false), false));
    }

    #[test]
    fn the_islands_own_change_does_not_peek() {
        assert!(!hud_peeks(Some((0.5, false)), (0.6, false), true));
        assert!(!hud_peeks(Some((0.5, false)), (0.5, true), true));
    }
}
