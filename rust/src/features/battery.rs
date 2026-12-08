//! Батарея: «Зарядка · N %», warnings at 20 % and 10 % (C# `BatteryFeature`, `BatteryAlerts`).
//! Stub: registered and toggled like the others; its task fills it in this file.

use super::{Feature, FeatureCtx, Kind};

pub struct BatteryFeature;

impl BatteryFeature {
    pub fn new(_ctx: &FeatureCtx) -> Self {
        Self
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
}
