using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Features.Agents;
using DynamicIsland.Features.Battery;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Settings;

namespace DynamicIsland.Features.Onboarding;

public sealed class OnboardingModule : IFeatureModule
{
    public int Order => 200;
    public IIslandFeature Create(FeatureContext ctx) => new OnboardingFeature(ctx);
}

/// <summary>
/// First start (A09): the island grows from a point, greets, says autostart is on and offers to connect the Claude Code /
/// Codex it found. App runs <see cref="FirstRun"/> and registers its <see cref="FirstRunResult"/> in
/// <c>ctx.Services</c>; this feature only shows it. The card is a page while there is something to decide, no tab after.
/// No compact presence. UI thread only.
/// </summary>
sealed class OnboardingFeature : IIslandFeature
{
    const string PeekKey = "onboarding";
    /// <summary>The card gives the island back after this long without an answer; the offer stays in the expanded view and in settings.</summary>
    public static readonly TimeSpan PeekLifetime = TimeSpan.FromSeconds(8);
    public const string AutostartLine = "Запускается вместе с Windows — выключить в настройках";

    readonly FeatureContext _ctx;
    readonly Border _page = new();
    readonly HashSet<string> _later = new();       // "claude" / "codex" rows the user postponed
    AgentConnections? _agents;
    bool _active, _claude, _codex, _demo;
    double _height = 200;

    public OnboardingFeature(FeatureContext ctx) => _ctx = ctx;

    public ActivityKind Kind => ActivityKind.Onboarding;
    public string Title => "Знакомство";
    public string Glyph => "";
    public bool HasExpandedPage => _active;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => _height;

    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("BlueBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(new HudPayload(Glyph, "BlueBrush", "Привет! Я Dynamic Island", "Запускаюсь вместе с Windows"));

    public FrameworkElement? CreateExpandedPage()
    {
        // One card, shown again after every collapse: the previous panel (fading out, or gone but still its logical parent) lets go of it.
        if (_page.Parent is Panel old) old.Children.Remove(_page);
        Render();
        return _page;
    }

    public void Start()
    {
        if (_ctx.IsDemo) return;
        var result = _ctx.Services.TryGet<FirstRunResult>();
        if (result is not { Ran: true }) return;
        Begin(result.ClaudeFound, result.CodexFound);
    }

    public void Stop()
    {
        _active = false;
        if (_agents != null) _agents.Changed -= OnAgentsChanged;
        _ctx.Hub.PresenceChanged -= YieldToActivity;
        _ctx.Hub.DismissPeek(PeekKey);
    }

    public void ApplyDemo(string scenario)
    {
        if (scenario != "onboarding") return;
        _demo = true;
        Begin(true, true);
        _ctx.Island?.ExpandTo(ActivityKind.Onboarding);
        _ctx.Island?.SetPinned(true);
    }

    void Begin(bool claude, bool codex)
    {
        _agents = _ctx.Services.TryGet<AgentConnections>();
        _ctx.Hub.PresenceChanged -= YieldToActivity;
        _ctx.Hub.PresenceChanged += YieldToActivity;
        _claude = claude; _codex = codex;
        _active = claude || codex;
        _ctx.Island?.PlayIntro();
        var delay = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(_demo ? 50 : 1100) };
        delay.Tick += (_, _) =>
        {
            delay.Stop();
            if (_ctx.Hub.Primary != null && !_demo) return;          // an agent / music is already on: not over it
            _ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Onboarding, PeekKey,
                _demo ? TimeSpan.Zero : _active ? PeekLifetime : TimeSpan.FromSeconds(6), Sticky: _demo, Priority: 30, Payload: null));
        };
        delay.Start();
        if (_agents != null) _agents.Changed += OnAgentsChanged;
        _ctx.Island?.RequestLayout();
    }

    /// <summary>Something real appeared (agent working or asking, music, timer): the greeting steps aside.</summary>
    void YieldToActivity()
    {
        if (!_demo && _ctx.Hub.Primary != null) _ctx.Hub.DismissPeek(PeekKey);
    }

    bool Pending(string which) => !_later.Contains(which) && (which == "claude" ? _claude && !Connected(true) : _codex && !Connected(false));

    bool Connected(bool claude) => _demo ? false : claude ? _agents?.ClaudeConnected == true : _agents?.CodexConnected == true;

    void OnAgentsChanged()
    {
        Render();
        // Everything decided (connected or postponed) and nothing to read any more → close the card.
        bool open = Pending("claude") || Pending("codex") || _agents?.ShowCodexHint == true || _agents?.Error != null;
        if (!open && _active)
        {
            var done = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.5) };
            done.Tick += (_, _) => { done.Stop(); Finish(); };
            done.Start();
        }
    }

    void Finish()
    {
        _active = false;
        _ctx.Hub.DismissPeek(PeekKey);
        _ctx.Island?.SetPinned(false);
        _ctx.Island?.Collapse();
        _ctx.Island?.RequestLayout();
    }

    void Render()
    {
        var root = new StackPanel();
        root.Children.Add(ExtrasUi.Text("Подключите ИИ-агентов", "TitleText"));
        var sub = ExtrasUi.Text("Остров покажет, что они делают, и позволит отвечать на разрешения.", "BodyText");
        sub.Foreground = ExtrasUi.Res("TextSecondaryBrush");
        sub.Margin = new Thickness(0, 2, 0, 10);
        root.Children.Add(sub);

        double h = 26 + 22 + 10 + 30;       // title, subtitle, gap, autostart caption
        if (_claude) { root.Children.Add(Row("claude", "Claude Code", "ClaudeBrush", "")); h += 48; }
        if (_codex) { root.Children.Add(Row("codex", "Codex", "CodexBrush", "")); h += 48; }

        if (_agents?.Error is { } error)
        {
            var t = ExtrasUi.Text(error, "BodyText");
            t.Foreground = ExtrasUi.Res("RedBrush");
            t.TextWrapping = TextWrapping.Wrap;
            t.Margin = new Thickness(0, 6, 0, 0);
            root.Children.Add(t);
            h += 40;
        }
        if (_agents?.ShowCodexHint == true)
        {
            var t = ExtrasUi.Text(AgentsModule.CodexTrustHint, "CaptionText");
            t.TextWrapping = TextWrapping.Wrap;
            t.Margin = new Thickness(0, 6, 0, 0);
            root.Children.Add(t);
            h += 44;
        }

        var cap = ExtrasUi.Text(AutostartLine, "CaptionText");
        cap.Margin = new Thickness(0, 10, 0, 0);
        root.Children.Add(cap);

        _page.Child = root;
        if (Math.Abs(h - _height) > 0.5) { _height = h; _ctx.Island?.RequestLayout(); }
    }

    FrameworkElement Row(string which, string name, string accent, string _)
    {
        bool connected = Connected(which == "claude");
        bool later = _later.Contains(which);
        var grid = new Grid { Height = 40, Margin = new Thickness(0, 0, 0, 8) };
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var label = ExtrasUi.Text(name, "CompactText");
        label.Foreground = ExtrasUi.Res(accent);
        grid.Children.Add(label);
        var buttons = new StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal };
        if (connected) buttons.Children.Add(ExtrasUi.Text("Подключено", "PeekSubtitleText"));
        else if (later) buttons.Children.Add(ExtrasUi.Text("Позже — в настройках", "PeekSubtitleText"));
        else
        {
            var connect = ExtrasUi.Chip("Подключить", () => Connect(which), 110);
            var skip = ExtrasUi.Chip("Позже", () => { _later.Add(which); OnAgentsChanged(); }, 72);
            skip.Margin = new Thickness(8, 0, 0, 0);
            buttons.Children.Add(connect);
            buttons.Children.Add(skip);
        }
        Grid.SetColumn(buttons, 1);
        buttons.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(buttons);
        return grid;
    }

    void Connect(string which)
    {
        if (_agents == null) return;
        if (which == "claude") _agents.ToggleClaude();
        else _agents.ToggleCodex();
        if (_agents.Error != null) Render();            // Changed was raised already; keep the card on screen
    }
}
