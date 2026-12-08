//! Полка: files dropped on the island, up to 24, kept in `shelf.json` (C# `ShelfFeature`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct ShelfFeature;

impl ShelfFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for ShelfFeature {
    fn kind(&self) -> Kind {
        Kind::Shelf
    }

    fn title(&self) -> &'static str {
        "Полка"
    }

    fn glyph(&self) -> &'static str {
        "\u{E8B7}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
