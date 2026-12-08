//! Таймер: quick 1/5/10/25 min, +1 min, pause, reset; the pulse and the chime at the end (C# `TimerFeature`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct TimerFeature;

impl TimerFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for TimerFeature {
    fn kind(&self) -> Kind {
        Kind::Timer
    }

    fn title(&self) -> &'static str {
        "Таймер"
    }

    fn glyph(&self) -> &'static str {
        "\u{E916}"
    }

    fn compact_width(&self) -> f64 {
        220.0
    }
}
