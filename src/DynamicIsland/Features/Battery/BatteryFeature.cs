using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Battery;

public sealed class BatteryModule : IFeatureModule
{
    public int Order => 100;
    public IIslandFeature Create(FeatureContext ctx) => new BatteryFeature(ctx);
}

/// <summary>HUD only: «Зарядка · 76%» when the charger is plugged in, warnings at 20 % and 10 %. Silent on a PC without a battery.</summary>
public sealed class BatteryFeature(FeatureContext ctx) : IIslandFeature
{
    const string PeekKey = "battery";
    PowerService? _power;
    BatteryAlerts _alerts = new();

    public ActivityKind Kind => ActivityKind.Battery;
    public string Title => "Батарея";
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 0;
    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("GreenBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(request.Payload as HudPayload ?? Charging(0));

    public void Start()
    {
        _power = new PowerService(ctx.Ui);
        if (!_power.HasBattery) { _power = null; return; }          // desktop PC: nothing to say
        _alerts = new BatteryAlerts();
        _alerts.Update(_power.Percent, _power.IsCharging);          // baseline, silent
        _power.Changed += OnChanged;
        _power.Start();
    }

    public void Stop()
    {
        if (_power != null) { _power.Changed -= OnChanged; _power.Stop(); _power = null; }
        ctx.Hub.DismissPeek(PeekKey);
    }

    void OnChanged(int percent, bool charging)
    {
        var (payload, priority, seconds) = _alerts.Update(percent, charging) switch
        {
            BatteryAlert.Charging => (Charging(percent), 45, 3.0),
            BatteryAlert.Low => (Low(percent, "OrangeBrush"), 65, 4.0),
            BatteryAlert.Critical => (Low(percent, "RedBrush"), 80, 4.0),
            _ => (null, 0, 0.0),
        };
        if (payload == null) return;
        ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Battery, PeekKey, TimeSpan.FromSeconds(seconds), false, priority, payload));
    }

    static HudPayload Charging(int percent) => new("", "GreenBrush", $"Зарядка · {percent}%", "Подключено к питанию");

    static HudPayload Low(int percent, string accent) =>
        new(percent <= 10 ? "" : "", accent, $"Низкий заряд · {percent}%", "Подключите зарядное устройство");

    public void ApplyDemo(string scenario)
    {
        var payload = scenario switch
        {
            "battery" => Charging(76),
            "battery-low" => Low(20, "OrangeBrush"),
            "battery-critical" => Low(10, "RedBrush"),
            _ => null,
        };
        if (payload != null)
            ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Battery, PeekKey, TimeSpan.Zero, true, 45, payload));
    }
}
