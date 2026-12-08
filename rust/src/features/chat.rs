//! Спросить: the chat with Claude Code / Codex by a hotkey (C# `ChatModule`, `ChatPage`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct ChatFeature;

impl ChatFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
    }
}

impl Feature for ChatFeature {
    fn kind(&self) -> Kind {
        Kind::Chat
    }

    fn title(&self) -> &'static str {
        "Спросить"
    }

    fn glyph(&self) -> &'static str {
        "\u{E8F2}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
