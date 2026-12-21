//! Яркость: a HUD peek when the brightness of the built-in screen changes, drawn like the volume one.
//! A thread waits for `WmiMonitorBrightnessEvent`; without a built-in screen WMI has no such data and it ends at once.
//! Read-only.

use super::volume::draw_level;
use super::{priority, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest};
use crate::app::log;
use crate::app::ui_thread::Poster;
use crate::ui::render::{Draw, Rect};
use crate::ui::widgets::WHITE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, Result, BSTR, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{IEnumWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY};

const PEEK_KEY: &str = "brightness";
const SHOW_FOR: Duration = Duration::from_millis(1500);
const ICON: &str = "\u{E706}";
/// How long the thread sleeps between looks at the stop flag.
const WAIT_MS: i32 = 5000;

/// Runs until `stop`; Err = no built-in screen (or no WMI).
fn listen(stop: &AtomicBool, poster: &Poster) -> Result<()> {
    let wql = BSTR::from("WQL");
    let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
    let locator: IWbemLocator = unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }?;
    let no = BSTR::new();
    let wmi: IWbemServices = unsafe { locator.ConnectServer(&BSTR::from("root\\wmi"), &no, &no, &no, 0, &no, None) }?;
    // 10 = RPC_C_AUTHN_WINNT, 0 = RPC_C_AUTHZ_NONE
    unsafe { CoSetProxyBlanket(&wmi, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE) }?;
    let now = unsafe { wmi.ExecQuery(&wql, &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active = TRUE"), flags, None) }?;
    let Some(level) = next(&now, w!("CurrentBrightness"))? else { return Ok(()) };
    poster.post_feature::<BrightnessFeature>(move |f, _| f.baseline(level));
    let events = unsafe { wmi.ExecNotificationQuery(&wql, &BSTR::from("SELECT Brightness FROM WmiMonitorBrightnessEvent"), flags, None) }?;
    while !stop.load(Ordering::Acquire) {
        if let Some(level) = next(&events, w!("Brightness"))? {
            poster.post_feature::<BrightnessFeature>(move |f, _| f.on_level(level));
        }
    }
    Ok(())
}

/// The number `field` of the next object; None when none came in `WAIT_MS`.
fn next(objects: &IEnumWbemClassObject, field: PCWSTR) -> Result<Option<u32>> {
    let (mut found, mut count) = ([None], 0);
    unsafe { objects.Next(WAIT_MS, &mut found, &mut count) }.ok()?;
    let Some(object) = found[0].take() else { return Ok(None) };
    let mut value = VARIANT::default();
    unsafe { object.Get(field, 0, &mut value, None, None) }?;
    u32::try_from(&value).map(|v| Some(v.min(100)))
}

pub struct BrightnessFeature {
    ctx: FeatureCtx,
    /// Some while started; set → the thread ends by itself within `WAIT_MS`.
    stop: Option<Arc<AtomicBool>>,
    /// Percent.
    level: Option<u32>,
}

impl BrightnessFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), stop: None, level: None }
    }

    fn baseline(&mut self, level: u32) {
        log::info("brightness: built-in screen found");
        self.level = Some(level);
    }

    fn on_level(&mut self, level: u32) {
        if self.stop.is_some() && self.level != Some(level) {
            self.show(level, false);
        }
    }

    fn show(&mut self, level: u32, sticky: bool) {
        self.level = Some(level);
        self.ctx.hub().request_peek(PeekRequest { kind: Kind::Brightness, key: PEEK_KEY.into(), duration: SHOW_FOR, sticky, priority: priority::VOLUME, payload: PeekPayload::none() });
    }
}

impl Feature for BrightnessFeature {
    fn kind(&self) -> Kind {
        Kind::Brightness
    }

    fn title(&self) -> &'static str {
        "Яркость"
    }

    fn glyph(&self) -> &'static str {
        ICON
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, _payload: &PeekPayload) {
        draw_level(d, r, self.level.unwrap_or(0) as f64 / 100.0, false, |d, x, cy| d.icon(ICON, 20.0, Rect::new(x, cy - 11.0, 22.0, 22.0), WHITE));
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let poster = ctx.poster();
        _ = std::thread::Builder::new().name("brightness".into()).spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if let Err(e) = listen(&stop, &poster) {
                log::info(format!("brightness: not available ({e})"));
            }
            if com.is_ok() {
                unsafe { CoUninitialize() };
            }
        });
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Release);
        }
        self.level = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, _ctx: &FeatureCtx, scenario: &str) {
        if scenario == "brightness" {
            self.show(70, true);
        }
    }
}
