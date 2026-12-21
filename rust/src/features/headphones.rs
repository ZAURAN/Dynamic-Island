//! Наушники: a peek with the name and the charge when a Bluetooth audio device connects.
//! `DeviceWatcher` over connected Bluetooth devices (events only, no scanning); the charge is what Windows itself
//! shows in its settings: a property of the device's hands-free node. Not every headset reports it. Read-only.

use super::battery::{hud_peek, Hud, BLUE};
use super::{Feature, FeatureCtx, Kind, PeekPayload, PeekRequest};
use crate::app::log;
use crate::app::ui_thread::Poster;
use crate::ui::render::{Draw, Font, Rect};
use crate::ui::widgets::{GREEN, ORANGE, RED, SECONDARY, TERTIARY, WHITE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, Result, GUID, HSTRING};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothMajorClass, BluetoothMinorClass};
use windows::Devices::Enumeration::{DeviceInformation, DeviceWatcher};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPROPTYPE, DEVPROP_TYPE_BYTE};
use windows::Win32::Foundation::DEVPROPKEY;

const PEEK_KEY: &str = "headphones";
const SHOW_FOR: Duration = Duration::from_secs(5);
/// The hands-free service that reports the charge connects after the audio does.
const BATTERY_AFTER: [Duration; 2] = [Duration::from_millis(1500), Duration::from_millis(2000)];
const ICON_HEADPHONES: &str = "\u{E7F6}";
const ICON_SPEAKER: &str = "\u{E7F5}";
/// `DEVPKEY_Bluetooth_Battery`: percent, one byte.
const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

#[derive(Clone, Debug, PartialEq)]
pub struct Headset {
    pub name: String,
    pub speaker: bool,
    pub battery: Option<u8>,
}

/// «AirPods Pro - Find My» → «AirPods Pro»: Windows shows Apple's service suffix as part of the name.
fn clean_name(name: &str) -> &str {
    name.trim().trim_end_matches(" - Find My")
}

/// The headset behind a device the watcher found and its Bluetooth address; None for a mouse, gamepad or phone.
fn identify(id: &HSTRING) -> Result<Option<(Headset, u64)>> {
    let device = BluetoothDevice::FromIdAsync(id)?.join()?;
    let class = device.ClassOfDevice()?;
    if class.MajorClass()? != BluetoothMajorClass::AudioVideo {
        return Ok(None);
    }
    let minor = class.MinorClass()?;
    let speaker = [BluetoothMinorClass::AudioVideoLoudspeaker, BluetoothMinorClass::AudioVideoHifiAudioDevice, BluetoothMinorClass::AudioVideoCarAudio].contains(&minor);
    let name = device.Name()?.to_string();
    Ok(Some((Headset { name: clean_name(&name).into(), speaker, battery: None }, device.BluetoothAddress()?)))
}

/// Percent of the device with this address, if it reports one.
fn battery(address: u64) -> Option<u8> {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0u32;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, w!("BTHENUM"), flags) } != CR_SUCCESS {
        return None;
    }
    let mut ids = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(w!("BTHENUM"), &mut ids, flags) } != CR_SUCCESS {
        return None;
    }
    let address = format!("{address:012X}");
    String::from_utf16_lossy(&ids).split('\0').filter(|id| id.to_uppercase().contains(&address)).find_map(|id| {
        let mut node = 0u32;
        if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            return None;
        }
        let (mut kind, mut value, mut size) = (DEVPROPTYPE::default(), 0u8, 1u32);
        let got = unsafe { CM_Get_DevNode_PropertyW(node, &BATTERY, &mut kind, Some(&mut value), &mut size, 0) };
        (got == CR_SUCCESS && kind == DEVPROP_TYPE_BYTE && value <= 100).then_some(value)
    })
}

struct Watcher {
    watcher: DeviceWatcher,
    /// Tokens of `Added` and `EnumerationCompleted`.
    tokens: (i64, i64),
}

impl Watcher {
    fn start(poster: Poster) -> Result<Self> {
        let selector = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
        // what was connected before the start is not news
        let listed = Arc::new(AtomicBool::new(false));
        let done = listed.clone();
        let completed = watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            done.store(true, Ordering::Release);
            Ok(())
        }))?;
        let added = watcher.Added(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformation>| {
            if let (true, Some(info)) = (listed.load(Ordering::Acquire), info.as_ref()) {
                let (id, poster) = (info.Id()?, poster.clone());
                _ = std::thread::Builder::new().name("headphones".into()).spawn(move || announce(&id, &poster));
            }
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Self { watcher, tokens: (added, completed) })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        _ = self.watcher.RemoveAdded(self.tokens.0);
        _ = self.watcher.RemoveEnumerationCompleted(self.tokens.1);
        _ = self.watcher.Stop();
    }
}

/// Shows the name at once, then the charge when the headset has told it.
fn announce(id: &HSTRING, poster: &Poster) {
    let (headset, address) = match identify(id) {
        Ok(Some(found)) => found,
        Ok(None) => return,
        Err(e) => return log::warn(format!("headphones: {e}")),
    };
    let first = headset.clone();
    poster.post_feature::<HeadphonesFeature>(move |f, _| f.on_connected(first));
    for wait in BATTERY_AFTER {
        std::thread::sleep(wait);
        if let Some(percent) = battery(address) {
            poster.post_feature::<HeadphonesFeature>(move |f, _| f.on_battery(Headset { battery: Some(percent), ..headset }));
            return;
        }
    }
}

pub struct HeadphonesFeature {
    ctx: FeatureCtx,
    watcher: Option<Watcher>,
}

impl HeadphonesFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), watcher: None }
    }

    fn on_connected(&mut self, h: Headset) {
        if self.watcher.is_some() {
            log::info("headphones connected");
            self.show(h, false);
        }
    }

    /// Completes the peek on screen; a closed one stays closed.
    fn on_battery(&mut self, h: Headset) {
        let shown = self.ctx.hub().current_peek().is_some_and(|p| p.key == PEEK_KEY && p.payload.get::<Headset>().is_some_and(|was| was.name == h.name));
        if shown {
            self.show(h, false);
        }
    }

    fn show(&self, h: Headset, sticky: bool) {
        self.ctx.hub().request_peek(PeekRequest { kind: Kind::Headphones, key: PEEK_KEY.into(), duration: SHOW_FOR, sticky, priority: 55, payload: PeekPayload::new(h) });
    }
}

/// The charge at the right edge: «80%» and a small battery. Returns its left edge.
fn draw_battery(d: &Draw, r: Rect, percent: u8) -> f64 {
    let fill = match percent {
        0..=10 => RED,
        11..=20 => ORANGE,
        _ => GREEN,
    };
    let (w, h) = (25.0, 12.0);
    let body = Rect::new(r.right() - 22.0 - w, r.cy() - h / 2.0, w, h);
    d.stroke_round(body, 4.0, 1.0, TERTIARY);
    d.round(Rect::new(body.right() + 1.5, r.cy() - 2.0, 1.5, 4.0), 0.75, TERTIARY);
    d.round(Rect::new(body.x + 2.0, body.y + 2.0, ((w - 4.0) * percent as f64 / 100.0).max(3.0), h - 4.0), 2.0, fill);
    let text = format!("{percent}%");
    let tw = d.text_width(&text, Font::Compact) + 2.0;
    let x = body.x - 8.0 - tw;
    d.text(&text, Font::Compact, Rect::new(x, r.cy() - 10.0, tw, 20.0), if percent <= 20 { WHITE } else { SECONDARY });
    x
}

impl Feature for HeadphonesFeature {
    fn kind(&self) -> Kind {
        Kind::Headphones
    }

    fn title(&self) -> &'static str {
        "Наушники"
    }

    fn glyph(&self) -> &'static str {
        ICON_HEADPHONES
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        let Some(h) = payload.get::<Headset>() else { return };
        let right = h.battery.map_or(r.right(), |p| draw_battery(d, r, p));
        let (glyph, sub) = if h.speaker { (ICON_SPEAKER, "Колонка подключена") } else { (ICON_HEADPHONES, "Подключены") };
        hud_peek(d, Rect { w: right - r.x, ..r }, &Hud { glyph, accent: BLUE, title: h.name.clone(), subtitle: Some(sub.into()) });
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        self.watcher = Watcher::start(ctx.poster()).inspect_err(|e| log::info(format!("headphones: Bluetooth not available ({e})"))).ok();
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.watcher = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, _ctx: &FeatureCtx, scenario: &str) {
        let (name, speaker, battery) = match scenario {
            "headphones" => ("AirPods Pro", false, Some(80)),
            "headphones-low" => ("Sony WH-1000XM5 с очень длинным названием", false, Some(15)),
            "headphones-speaker" => ("JBL Flip 6", true, None),
            _ => return,
        };
        self.show(Headset { name: name.into(), speaker, battery }, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apples_service_suffix_is_not_part_of_the_name() {
        assert_eq!(clean_name("AirPods Pro (Анна) - Find My"), "AirPods Pro (Анна)");
        assert_eq!(clean_name("WH-1000XM5"), "WH-1000XM5");
    }

    #[test]
    fn an_unknown_address_has_no_charge() {
        assert_eq!(battery(0), None);
    }
}
