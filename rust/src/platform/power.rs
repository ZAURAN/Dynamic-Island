//! Battery level and plug state (C# `PowerService`): `GetSystemPowerStatus`, plus the power-setting notifications
//! (the callback form of `WM_POWERBROADCAST`/`PBT_POWERSETTINGCHANGE`, no window needed). Read-only.

use std::ffi::c_void;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerSettingRegisterNotification, PowerSettingUnregisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

/// (percent 0..100, charger plugged in); None on a desktop PC without a battery or when Windows doesn't know.
pub fn battery() -> Option<(i32, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // 128 = no system battery, 255 = unknown; the percent is 255 when unknown
    let none = s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100;
    (!none).then_some((s.BatteryLifePercent as i32, s.ACLineStatus == 1))
}

type Callback = Box<dyn Fn() + Send + Sync>;

/// Calls `on_change` on a system thread when the power source or the battery level changes (also once right after
/// registering). Unregisters on drop.
pub struct PowerWatch {
    handles: Vec<HPOWERNOTIFY>,
    _params: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
    _callback: Box<Callback>,
}

impl PowerWatch {
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let callback: Box<Callback> = Box::new(Box::new(on_change));
        let mut params = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(notify), Context: &*callback as *const Callback as *mut c_void });
        let recipient = HANDLE(&mut *params as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS as *mut c_void);
        let handles = [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING]
            .iter()
            .filter_map(|guid| {
                let mut h = std::ptr::null_mut();
                let err = unsafe { PowerSettingRegisterNotification(guid, DEVICE_NOTIFY_CALLBACK, recipient, &mut h) };
                (err == ERROR_SUCCESS).then_some(HPOWERNOTIFY(h as isize))
            })
            .collect();
        Self { handles, _params: params, _callback: callback }
    }
}

impl Drop for PowerWatch {
    fn drop(&mut self) {
        for h in self.handles.drain(..) {
            unsafe { _ = PowerSettingUnregisterNotification(h) };
        }
    }
}

unsafe extern "system" fn notify(context: *const c_void, _kind: u32, _setting: *const c_void) -> u32 {
    let f = unsafe { &*(context as *const Callback) };
    f();
    0
}
