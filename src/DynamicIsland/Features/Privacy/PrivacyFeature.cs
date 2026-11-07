using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.Features.Battery;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Privacy;

public sealed class PrivacyModule : IFeatureModule
{
    public int Order => 102;
    public IIslandFeature Create(FeatureContext ctx) => new PrivacyFeature(ctx);
}

/// <summary>
/// HUD only: an orange (microphone) / green (camera) dot on the island while one is in use, and a peek with the
/// app's name when one switches on. Polls the consent store only while enabled.
/// </summary>
public sealed class PrivacyFeature(FeatureContext ctx) : IIslandFeature
{
    const string PeekKey = "privacy";
    PrivacyService? _svc;
    bool _primed, _mic, _cam;

    public ActivityKind Kind => ActivityKind.Privacy;
    public string Title => "Приватность";
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 0;
    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("OrangeBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(request.Payload as HudPayload ?? Describe(true, false, null));

    public void Start()
    {
        _primed = false;
        _mic = _cam = false;
        _svc = new PrivacyService(ctx.Ui);
        _svc.Changed += OnChanged;
        _svc.Start();                                        // first report = baseline: dots, no peek
    }

    public void Stop()
    {
        if (_svc != null) { _svc.Changed -= OnChanged; _svc.Stop(); _svc = null; }
        ctx.Island?.SetPrivacyDots(false, false);
        ctx.Hub.DismissPeek(PeekKey);
    }

    void OnChanged(bool mic, bool cam, string? app)
    {
        bool switchedOn = _primed && ((mic && !_mic) || (cam && !_cam));
        _primed = true;
        _mic = mic; _cam = cam;
        ctx.Island?.SetPrivacyDots(mic, cam);
        if (switchedOn)
            ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Privacy, PeekKey, TimeSpan.FromSeconds(3), false, 55, Describe(mic, cam, app)));
    }

    /// <summary>«Микрофон включён» + app name; both → «Микрофон и камера».</summary>
    static HudPayload Describe(bool mic, bool cam, string? app) => (mic, cam) switch
    {
        (true, true) => new("", "OrangeBrush", "Микрофон и камера включены", app),
        (false, true) => new("", "GreenBrush", "Камера включена", app),
        _ => new("", "OrangeBrush", "Микрофон включён", app),
    };

    public void ApplyDemo(string scenario)
    {
        if (scenario != "privacy") return;
        ctx.Island?.SetPrivacyDots(true, true);
        ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Privacy, PeekKey, TimeSpan.Zero, true, 55, Describe(true, false, "Zoom")));
    }
}
