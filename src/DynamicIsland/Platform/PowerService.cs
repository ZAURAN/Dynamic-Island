using System.Windows.Threading;
using Microsoft.Win32;
using WinForms = System.Windows.Forms;

namespace DynamicIsland.Platform;

/// <summary>
/// Battery level and plug state: <c>SystemEvents.PowerModeChanged</c> plus a 30 s poll, only between Start and Stop.
/// <see cref="Changed"/> fires on a change of (percent, charging) after the baseline taken at Start. Read-only. UI thread only.
/// </summary>
public sealed class PowerService
{
    readonly Dispatcher _ui;
    readonly DispatcherTimer _timer;
    (int Percent, bool Charging)? _last;

    public PowerService(Dispatcher ui)
    {
        _ui = ui;
        _timer = new DispatcherTimer(TimeSpan.FromSeconds(30), DispatcherPriority.Background, (_, _) => Poll(), ui) { IsEnabled = false };
    }

    /// <summary>False on a desktop PC (no battery) — the activity stays silent.</summary>
    public bool HasBattery
    {
        get
        {
            var s = WinForms.SystemInformation.PowerStatus;
            return !s.BatteryChargeStatus.HasFlag(WinForms.BatteryChargeStatus.NoSystemBattery)
                   && s.BatteryChargeStatus != WinForms.BatteryChargeStatus.Unknown
                   && s.BatteryLifePercent <= 1;
        }
    }

    public int Percent => (int)Math.Round(Math.Clamp(WinForms.SystemInformation.PowerStatus.BatteryLifePercent, 0, 1) * 100);
    public bool IsCharging => WinForms.SystemInformation.PowerStatus.PowerLineStatus == WinForms.PowerLineStatus.Online;

    public event Action<int /*percent*/, bool /*charging*/>? Changed;

    public void Start()
    {
        if (_timer.IsEnabled) return;
        _last = (Percent, IsCharging);
        _timer.Start();
        SystemEvents.PowerModeChanged += OnPowerMode;
    }

    public void Stop()
    {
        _timer.Stop();
        SystemEvents.PowerModeChanged -= OnPowerMode;
    }

    void OnPowerMode(object? sender, PowerModeChangedEventArgs e) => _ui.BeginInvoke(Poll);   // raised on another thread

    void Poll()
    {
        if (!_timer.IsEnabled) return;                  // a queued call after Stop
        try
        {
            var now = (Percent, IsCharging);
            if (_last == now) return;
            _last = now;
            Changed?.Invoke(now.Item1, now.Item2);
        }
        catch (Exception ex) { Log.Error(ex, "power poll"); }
    }
}
