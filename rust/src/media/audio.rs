//! Default output device: peak meter, master volume, mute and change notifications (C# `AudioService`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HRESULT, IUnknown, IUnknown_Vtbl};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Vtbl, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Event context of the island's own volume changes: notifications carrying it are not «from outside».
pub const OWN_CHANGE: GUID = GUID::from_u128(0x5f0c2a4e_9d1b_4c3e_8a7f_d1517a9d0001);
/// One wheel notch on the media page's volume.
pub const WHEEL_STEP: f32 = 0.02;
const FOLLOW_EVERY: Duration = Duration::from_secs(5);

/// `(level 0..1, muted, own change)` — called on a COM worker thread.
pub type OnChange = Arc<dyn Fn(f32, bool, bool) + Send + Sync>;

/// Volume after a wheel turn: one step per event in the wheel's direction, clamped to 0..1 (C# `Math.Sign(delta) * 0.02`).
pub fn wheel_level(level: f32, delta: f64) -> f32 {
    let sign = if delta > 0.0 { 1.0 } else if delta < 0.0 { -1.0 } else { 0.0 };
    (level + sign * WHEEL_STEP).clamp(0.0, 1.0)
}

/// What `set_volume` writes: the clamped level, and whether a muted output gets unmuted (raising above zero does).
pub fn volume_write(level: f32, muted: bool) -> (f32, bool) {
    (level.clamp(0.0, 1.0), muted && level > 0.0)
}

#[repr(C)]
struct Callback {
    vtbl: &'static IAudioEndpointVolumeCallback_Vtbl,
    refs: AtomicU32,
    on_change: OnChange,
}

static VTBL: IAudioEndpointVolumeCallback_Vtbl = IAudioEndpointVolumeCallback_Vtbl {
    base__: IUnknown_Vtbl { QueryInterface: query, AddRef: add_ref, Release: release },
    OnNotify: on_notify,
};

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let iid = unsafe { *iid };
    if iid == IUnknown::IID || iid == IAudioEndpointVolumeCallback::IID {
        unsafe { add_ref(this) };
        unsafe { *out = this };
        S_OK
    } else {
        unsafe { *out = std::ptr::null_mut() };
        E_NOINTERFACE
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    unsafe { &*(this as *const Callback) }.refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    let left = unsafe { &*(this as *const Callback) }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        drop(unsafe { Box::from_raw(this as *mut Callback) });
    }
    left
}

unsafe extern "system" fn on_notify(this: *mut c_void, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> HRESULT {
    if let Some(d) = unsafe { data.as_ref() } {
        let cb = unsafe { &*(this as *const Callback) };
        // never unwind into COM
        _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (cb.on_change)(d.fMasterVolume, d.bMuted.as_bool(), d.guidEventContext == OWN_CHANGE)));
    }
    S_OK
}

/// Default output: peak level, master volume and mute. Follows a changed default device (checked every 5 s).
pub struct Audio {
    enumerator: Option<IMMDeviceEnumerator>,
    device_id: Option<String>,
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
    callback: Option<IAudioEndpointVolumeCallback>,
    checked_at: Instant,
}

impl Audio {
    /// `on_change` gets every master volume / mute change of the default output.
    pub fn new(on_change: Option<OnChange>) -> Self {
        let enumerator = unsafe {
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
        };
        let callback = on_change.map(|on_change| {
            let raw = Box::into_raw(Box::new(Callback { vtbl: &VTBL, refs: AtomicU32::new(1), on_change }));
            unsafe { IAudioEndpointVolumeCallback::from_raw(raw as *mut c_void) }
        });
        let mut audio = Self { enumerator, device_id: None, meter: None, volume: None, callback, checked_at: Instant::now() };
        audio.attach();
        audio
    }

    fn default_device(&self) -> Option<(IMMDevice, String)> {
        let device = unsafe { self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()? };
        let raw = unsafe { device.GetId().ok()? };
        let id = unsafe { raw.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(raw.0 as *const c_void)) };
        Some((device, id))
    }

    fn detach(&mut self) {
        if let (Some(v), Some(cb)) = (&self.volume, &self.callback) {
            unsafe { _ = v.UnregisterControlChangeNotify(cb) };
        }
        (self.meter, self.volume, self.device_id) = (None, None, None);
    }

    fn attach(&mut self) {
        self.detach();
        let Some((device, id)) = self.default_device() else { return };
        self.meter = unsafe { device.Activate(CLSCTX_ALL, None).ok() };
        self.volume = unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok() };
        if let (Some(v), Some(cb)) = (&self.volume, &self.callback) {
            if let Err(e) = unsafe { v.RegisterControlChangeNotify(cb) } {
                crate::app::log::warn(format!("audio: no volume notifications: {e}"));
            }
        }
        self.device_id = Some(id);
    }

    /// Re-attaches when the default output changed; cheap to call every tick (checks at most every 5 s).
    // ponytail: polled instead of IMMNotificationClient — one GetDefaultAudioEndpoint per 5 s
    pub fn follow_default(&mut self, now: Instant) {
        if now - self.checked_at < FOLLOW_EVERY {
            return;
        }
        self.checked_at = now;
        if self.default_device().map(|(_, id)| id) != self.device_id {
            self.attach();
        }
    }

    pub fn peak(&self) -> f64 {
        self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0) as f64
    }

    /// Master volume 0..1 and mute; None without a device.
    pub fn volume(&self) -> Option<(f32, bool)> {
        let v = self.volume.as_ref()?;
        unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
    }

    /// Sets the master volume (clamped 0..1); raising it above zero also unmutes.
    pub fn set_volume(&self, level: f32) {
        let Some((v, (_, muted))) = self.volume.as_ref().zip(self.volume()) else { return };
        let (level, unmute) = volume_write(level, muted);
        unsafe {
            if let Err(e) = v.SetMasterVolumeLevelScalar(level, &OWN_CHANGE) {
                crate::app::log::warn(format!("audio: set volume: {e}"));
            }
            if unmute {
                _ = v.SetMute(false, &OWN_CHANGE);
            }
        }
    }

    pub fn toggle_mute(&self) {
        let Some((v, (_, muted))) = self.volume.as_ref().zip(self.volume()) else { return };
        if let Err(e) = unsafe { v.SetMute(!muted, &OWN_CHANGE) } {
            crate::app::log::warn(format!("audio: toggle mute: {e}"));
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_steps_two_percent_per_event_and_clamps() {
        assert!((wheel_level(0.5, 120.0) - 0.52).abs() < 1e-6);
        assert!((wheel_level(0.5, -240.0) - 0.48).abs() < 1e-6, "one step per event, not per notch");
        assert_eq!(wheel_level(0.99, 120.0), 1.0);
        assert_eq!(wheel_level(0.01, -120.0), 0.0);
        assert_eq!(wheel_level(0.3, 0.0), 0.3);
    }

    #[test]
    fn writing_a_level_clamps_and_unmutes_only_above_zero() {
        assert_eq!(volume_write(1.4, false), (1.0, false));
        assert_eq!(volume_write(-0.2, true), (0.0, false));
        assert_eq!(volume_write(0.0, true), (0.0, false));
        assert_eq!(volume_write(0.4, true), (0.4, true));
    }
}
