//! Загрузки: «Загрузка завершена · имя» for a finished file in Downloads (C# `DownloadsFeature`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct DownloadsFeature;

impl DownloadsFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for DownloadsFeature {
    fn kind(&self) -> Kind {
        Kind::Downloads
    }

    fn title(&self) -> &'static str {
        "Загрузки"
    }

    fn glyph(&self) -> &'static str {
        "\u{E896}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
