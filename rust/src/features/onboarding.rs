//! Знакомство: the first-run page — connect the found Claude Code / Codex, or later (C# `OnboardingModule`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct OnboardingFeature;

impl OnboardingFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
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
        "\u{E734}"
    }

    fn compact_width(&self) -> f64 {
        300.0
    }
}
