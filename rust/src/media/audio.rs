//! Default output device: peak meter and master volume.

use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Default output: peak level and master volume. Re-binds on demand so a changed default device is followed.
pub struct Audio {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
}

impl Audio {
    pub fn new() -> Self {
        let enumerator = unsafe {
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
        };
        let mut audio = Self { enumerator, meter: None, volume: None };
        audio.rebind();
        audio
    }

    pub fn rebind(&mut self) {
        let device = self.enumerator.as_ref().and_then(|e| unsafe { e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok() });
        self.meter = device.as_ref().and_then(|d| unsafe { d.Activate(CLSCTX_ALL, None).ok() });
        self.volume = device.as_ref().and_then(|d| unsafe { d.Activate(CLSCTX_ALL, None).ok() });
    }

    pub fn peak(&self) -> f64 {
        self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0) as f64
    }

    pub fn volume(&self) -> Option<(f32, bool)> {
        let v = self.volume.as_ref()?;
        unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
    }
}
