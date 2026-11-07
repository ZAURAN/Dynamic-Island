namespace DynamicIsland.Features.Battery;

public enum BatteryAlert { None, Charging, Low, Critical }

/// <summary>
/// Turns a stream of (percent, charging) readings into at most one alert per event: charger plugged in,
/// 20 %, 10 % (each once while discharging, re-armed after the charge rises above the threshold).
/// The first reading is a silent baseline. Pure; not thread-safe.
/// </summary>
public sealed class BatteryAlerts
{
    bool _init, _wasCharging, _warned20, _warned10;

    public BatteryAlert Update(int percent, bool charging)
    {
        if (!_init)
        {
            _init = true;
            _wasCharging = charging;
            _warned20 = percent <= 20;
            _warned10 = percent <= 10;
            return BatteryAlert.None;
        }
        if (percent > 20) _warned20 = false;
        if (percent > 10) _warned10 = false;

        var alert = BatteryAlert.None;
        if (charging && !_wasCharging) alert = BatteryAlert.Charging;
        else if (!charging)
        {
            if (percent <= 10 && !_warned10) { alert = BatteryAlert.Critical; _warned10 = _warned20 = true; }
            else if (percent <= 20 && !_warned20) { alert = BatteryAlert.Low; _warned20 = true; }
        }
        _wasCharging = charging;
        return alert;
    }
}
