//! Громкость: a HUD peek when the system volume changes from outside (C# `VolumeModule`).
//! Current state: the HUD moved from the old window code; task «HUD» adds the slider, wheel and mute.

use super::media::{shared_audio, SharedAudio};
use super::{priority, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest};
use crate::ui::render::{Draw, Rect};
use crate::ui::widgets::{self, TERTIARY, WHITE};
use std::time::{Duration, Instant};

const VOLUME_PEEK: Duration = Duration::from_millis(1500);
const ICON_MUTE: &str = "\u{E74F}";
const ICON_VOL_1: &str = "\u{E993}";
const ICON_VOL_2: &str = "\u{E994}";
const ICON_VOL_3: &str = "\u{E995}";

pub struct VolumeFeature {
    ctx: FeatureCtx,
    audio: Option<SharedAudio>,
    /// Last seen level (0..1) and mute.
    volume: Option<(f32, bool)>,
}

impl VolumeFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), audio: None, volume: None }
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

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, _payload: &PeekPayload) {
        let (level, muted) = self.volume.unwrap_or((0.0, false));
        let cy = r.cy();
        let icon = if muted || level < 0.005 {
            ICON_MUTE
        } else if level < 0.34 {
            ICON_VOL_1
        } else if level < 0.67 {
            ICON_VOL_2
        } else {
            ICON_VOL_3
        };
        d.icon(icon, 20.0, Rect { x: r.x + 20.0, y: cy - 14.0, w: 28.0, h: 28.0 }, WHITE);
        let track = Rect { x: r.x + 60.0, y: cy - 2.0, w: r.w - 84.0, h: 4.0 };
        widgets::progress(d, track, level as f64, if muted { TERTIARY } else { WHITE });
    }

    // ponytail: polled every 50 ms rather than notified; one in-process COM call per tick, IAudioEndpointVolumeCallback if it ever shows up
    fn tick(&mut self, _now: Instant) -> bool {
        let Some(now) = self.audio.as_ref().and_then(|a| a.borrow().volume()) else { return false };
        match self.volume {
            Some((l, m)) if m == now.1 && (l - now.0).abs() < 0.005 => false,
            None => {
                self.volume = Some(now);
                false
            }
            Some(_) => {
                self.volume = Some(now);
                self.ctx.hub().request_peek(PeekRequest { kind: Kind::Volume, key: "volume".into(), duration: VOLUME_PEEK, sticky: false, priority: priority::VOLUME, payload: PeekPayload::none() });
                true
            }
        }
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        self.audio = Some(shared_audio(ctx));
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.audio = None;
        self.volume = None;
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if scenario == "volume" {
            self.volume = Some((0.62, false));
            ctx.hub().request_peek(PeekRequest { kind: Kind::Volume, key: "volume".into(), duration: Duration::ZERO, sticky: true, priority: priority::VOLUME, payload: PeekPayload::none() });
        }
    }
}
