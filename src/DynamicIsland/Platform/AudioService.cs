using System.Windows.Threading;
using NAudio.CoreAudioApi;
using NAudio.CoreAudioApi.Interfaces;

namespace DynamicIsland.Platform;

/// <summary>
/// Default render device via NAudio: peak meter for the equalizer, master-volume notifications for the HUD.
/// Shared by Media and Volume (ServiceRegistry) — Start/Stop are reference-counted. Re-attaches when the
/// default output device changes. UI-thread only; events are marshalled there. Never throws.
/// </summary>
public sealed class AudioService
{
    readonly Dispatcher _ui;
    MMDeviceEnumerator? _enumerator;
    DeviceWatcher? _watcher;
    MMDevice? _device;
    AudioEndpointVolume? _volume;
    int _refs;

    public AudioService(Dispatcher ui) => _ui = ui;

    /// <summary>Master volume 0..1 and mute of the default output, on every change.</summary>
    public event Action<float, bool>? VolumeChanged;

    /// <summary>0..1, default render device; 0 on any error or when stopped.</summary>
    public float ReadPeak()
    {
        try { return _device?.AudioMeterInformation.MasterPeakValue ?? 0; }
        catch { return 0; }
    }

    /// <summary>Master volume and mute of the default output; null without a device.</summary>
    public (float Level, bool Muted)? ReadVolume()
    {
        try { return _volume == null ? null : (_volume.MasterVolumeLevelScalar, _volume.Mute); }
        catch { return null; }
    }

    /// <summary>Sets the master volume (0..1); raising it above zero also unmutes.</summary>
    public void SetVolume(float level)
    {
        try
        {
            if (_volume == null) return;
            _volume.MasterVolumeLevelScalar = Math.Clamp(level, 0f, 1f);
            if (level > 0 && _volume.Mute) _volume.Mute = false;
        }
        catch (Exception ex) { Log.Warn(ex, "audio: set volume"); }
    }

    public void ToggleMute()
    {
        try { if (_volume != null) _volume.Mute = !_volume.Mute; }
        catch (Exception ex) { Log.Warn(ex, "audio: toggle mute"); }
    }

    public void Start()
    {
        if (_refs++ > 0) return;
        try
        {
            _enumerator = new MMDeviceEnumerator();
            _watcher = new DeviceWatcher(this);
            _enumerator.RegisterEndpointNotificationCallback(_watcher);
        }
        catch (Exception ex) { Log.Error(ex, "audio: device enumerator"); }
        Attach();
    }

    public void Stop()
    {
        if (_refs == 0 || --_refs > 0) return;
        Detach();
        try { if (_watcher != null) _enumerator?.UnregisterEndpointNotificationCallback(_watcher); }
        catch (Exception ex) { Log.Warn(ex, "audio: unregister"); }
        _enumerator?.Dispose();
        _enumerator = null;
        _watcher = null;
    }

    void Attach()
    {
        Detach();
        if (_enumerator == null) return;
        try
        {
            _device = _enumerator.GetDefaultAudioEndpoint(DataFlow.Render, Role.Multimedia);
            _volume = _device.AudioEndpointVolume;
            _volume.OnVolumeNotification += OnVolumeNotification;
            Log.Info("audio: default output attached");
        }
        catch (Exception ex)
        {
            Log.Warn(ex, "audio: no default output device");
            Detach();
        }
    }

    void Detach()
    {
        if (_volume != null)
        {
            try { _volume.OnVolumeNotification -= OnVolumeNotification; _volume.Dispose(); } catch { }
            _volume = null;
        }
        try { _device?.Dispose(); } catch { }
        _device = null;
    }

    // COM worker thread.
    void OnVolumeNotification(AudioVolumeNotificationData d)
    {
        float level = d.MasterVolume;
        bool muted = d.Muted;
        _ui.InvokeAsync(() =>
        {
            try { VolumeChanged?.Invoke(level, muted); }
            catch (Exception ex) { Log.Error(ex, "audio: volume handler"); }
        });
    }

    /// <summary>Endpoint notifications arrive on a COM thread; never call back into the enumerator from there.</summary>
    sealed class DeviceWatcher(AudioService owner) : IMMNotificationClient
    {
        public void OnDefaultDeviceChanged(DataFlow flow, Role role, string defaultDeviceId)
        {
            if (flow != DataFlow.Render || role != Role.Multimedia) return;
            owner._ui.InvokeAsync(() => { if (owner._refs > 0) owner.Attach(); });
        }

        public void OnDeviceStateChanged(string deviceId, DeviceState newState) { }
        public void OnDeviceAdded(string pwstrDeviceId) { }
        public void OnDeviceRemoved(string deviceId) { }
        public void OnPropertyValueChanged(string pwstrDeviceId, PropertyKey key) { }
    }
}
