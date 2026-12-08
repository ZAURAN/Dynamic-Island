//! Микрофон и камера: a peek with the app name and the dots while an app uses them (C# `PrivacyFeature`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct PrivacyFeature;

impl PrivacyFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for PrivacyFeature {
    fn kind(&self) -> Kind {
        Kind::Privacy
    }

    fn title(&self) -> &'static str {
        "Приватность"
    }

    fn glyph(&self) -> &'static str {
        "\u{E720}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
