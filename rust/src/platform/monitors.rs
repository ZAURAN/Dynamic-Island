//! Monitors in physical pixels with their effective DPI scale (C# `MonitorService`): the list with EDID names from
//! `QueryDisplayConfig`, and the choice by `monitorDeviceName` (unknown or unplugged → the primary one).

use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// GDI device name, `\\.\DISPLAY1` — what `monitorDeviceName` stores.
    pub device_name: String,
    /// «DELL U2720Q (3840×2160)» for the settings list.
    pub friendly_name: String,
    /// Physical pixels.
    pub bounds: RECT,
    /// Effective DPI / 96.
    pub scale: f64,
    pub primary: bool,
}

impl MonitorInfo {
    fn fallback() -> Self {
        Self { device_name: r"\\.\DISPLAY1".into(), friendly_name: "Монитор".into(), bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, scale: 1.0, primary: true }
    }
}

/// The named monitor (case-insensitive), else the primary one, else the first, else a 1920×1080 stand-in.
pub fn pick(all: &[MonitorInfo], device_name: Option<&str>) -> MonitorInfo {
    device_name
        .and_then(|n| all.iter().find(|m| m.device_name.eq_ignore_ascii_case(n)))
        .or_else(|| all.iter().find(|m| m.primary))
        .or_else(|| all.first())
        .cloned()
        .unwrap_or_else(MonitorInfo::fallback)
}

/// The monitor the island sits on for this setting.
pub fn resolve(device_name: Option<&str>) -> MonitorInfo {
    pick(&all(), device_name)
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

/// Every monitor in `EnumDisplayMonitors` order.
pub fn all() -> Vec<MonitorInfo> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<(HMONITOR, MONITORINFOEXW)>) };
        let mut mi = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        if unsafe { GetMonitorInfoW(h, &mut mi.monitorInfo) }.as_bool() {
            list.push((h, mi));
        }
        true.into()
    }
    let mut raw: Vec<(HMONITOR, MONITORINFOEXW)> = Vec::new();
    unsafe { _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut raw as *mut _ as isize)) };
    let names = friendly_names();
    let mut out = Vec::with_capacity(raw.len());
    for (h, mi) in raw {
        let (mut dx, mut dy) = (96, 96);
        let scale = if unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }.is_ok() { dx as f64 / 96.0 } else { 1.0 };
        let r = mi.monitorInfo.rcMonitor;
        let device = wide(&mi.szDevice);
        let friendly = names.iter().find(|(d, n)| d.eq_ignore_ascii_case(&device) && !n.trim().is_empty()).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("Монитор {}", out.len() + 1));
        out.push(MonitorInfo {
            friendly_name: format!("{friendly} ({}×{})", r.right - r.left, r.bottom - r.top),
            device_name: device,
            bounds: r,
            scale,
            primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    out
}

/// GDI device name → EDID friendly name, via `QueryDisplayConfig`.
fn friendly_names() -> Vec<(String, String)> {
    let mut map = Vec::new();
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
            return map;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).is_err() {
            return map;
        }
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
            if DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            map.push((wide(&src.viewGdiDeviceName), wide(&tgt.monitorFriendlyDeviceName)));
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, primary: bool, left: i32) -> MonitorInfo {
        MonitorInfo { device_name: name.into(), friendly_name: name.into(), bounds: RECT { left, top: 0, right: left + 1920, bottom: 1080 }, scale: 1.0, primary }
    }

    #[test]
    fn picks_the_named_monitor_else_the_primary_else_the_first() {
        let all = [m(r"\\.\DISPLAY1", false, 0), m(r"\\.\DISPLAY2", true, 1920), m(r"\\.\DISPLAY3", false, 3840)];
        assert_eq!(pick(&all, Some(r"\\.\display3")).bounds.left, 3840, "case-insensitive name");
        assert_eq!(pick(&all, Some(r"\\.\DISPLAY9")).device_name, r"\\.\DISPLAY2", "unplugged → primary");
        assert_eq!(pick(&all, None).device_name, r"\\.\DISPLAY2");
        assert_eq!(pick(&all[..1], None).device_name, r"\\.\DISPLAY1", "no primary flag → first");
        assert_eq!(pick(&[], None).bounds.right, 1920, "no monitors at all → a stand-in");
    }
}
