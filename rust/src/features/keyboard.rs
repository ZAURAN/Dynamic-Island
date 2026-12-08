//! Раскладка и Caps Lock: a HUD when the layout of the foreground window or Caps Lock changes (C# `KeyboardFeature`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct KeyboardFeature;

impl KeyboardFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for KeyboardFeature {
    fn kind(&self) -> Kind {
        Kind::Keyboard
    }

    fn title(&self) -> &'static str {
        "Раскладка"
    }

    fn glyph(&self) -> &'static str {
        "\u{E765}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
