using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.Features.Battery;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.KeyboardHud;

public sealed class KeyboardModule : IFeatureModule
{
    public int Order => 101;
    public IIslandFeature Create(FeatureContext ctx) => new KeyboardFeature(ctx);
}

/// <summary>HUD only: a 1.2 s confirmation when the input language or Caps Lock changes. Polls only while enabled.</summary>
public sealed class KeyboardFeature(FeatureContext ctx) : IIslandFeature
{
    const string PeekKey = "keyboard";
    static readonly TimeSpan ShowFor = TimeSpan.FromSeconds(1.2);
    KeyboardService? _svc;

    public ActivityKind Kind => ActivityKind.Keyboard;
    public string Title => "Раскладка";
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 0;
    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("BlueBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(request.Payload as HudPayload ?? Layout("EN", "English"));

    public void Start()
    {
        _svc = new KeyboardService(ctx.Ui);
        _svc.LayoutChanged += OnLayout;
        _svc.CapsLockChanged += OnCaps;
        _svc.Start();
    }

    public void Stop()
    {
        if (_svc != null) { _svc.LayoutChanged -= OnLayout; _svc.CapsLockChanged -= OnCaps; _svc.Stop(); _svc = null; }
        ctx.Hub.DismissPeek(PeekKey);
    }

    void OnLayout(string code, string name) => Show(Layout(code, name), ShowFor, false);

    void OnCaps(bool on) => Show(Caps(on), ShowFor, false);

    void Show(HudPayload payload, TimeSpan duration, bool sticky) =>
        ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Keyboard, PeekKey, duration, sticky, 30, payload));

    static HudPayload Layout(string code, string name) => new("", "BlueBrush", $"{code} · {name}");

    static HudPayload Caps(bool on) => new("", on ? "OrangeBrush" : "BlueBrush", on ? "Caps Lock вкл" : "Caps Lock выкл");

    public void ApplyDemo(string scenario)
    {
        if (scenario == "layout") Show(Layout("RU", "Русская"), TimeSpan.Zero, true);
        else if (scenario == "layout-caps") Show(Caps(true), TimeSpan.Zero, true);
    }
}
