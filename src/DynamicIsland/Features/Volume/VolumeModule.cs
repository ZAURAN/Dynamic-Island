using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Volume;

public sealed class VolumeModule : IFeatureModule
{
    public int Order => 100;
    public IIslandFeature Create(FeatureContext ctx) => new VolumeFeature(ctx);
}

/// <summary>Master volume 0..1 and mute.</summary>
public sealed record VolumeLevel(float Level, bool Muted);

/// <summary>HUD only (no page, no presence): master volume changed → 1.5 s peek with a speaker and a level bar.</summary>
public sealed class VolumeFeature(FeatureContext ctx) : IIslandFeature
{
    public const string PeekKey = "volume";
    const int PeekPriority = 80;            // above a track peek (60), below a finished timer (90) / permission (100)
    static readonly TimeSpan Shown = TimeSpan.FromSeconds(1.5);

    AudioService? _audio;
    VolumeLevel? _last;

    public ActivityKind Kind => ActivityKind.Volume;
    public string Title => "Громкость";
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 0;

    public FrameworkElement CreateCompactLeft() => new Border();
    public FrameworkElement CreateCompactRight() => new Border();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => Speaker(_last ?? new VolumeLevel(1, false), 15);

    /// <summary>Live while loaded: follows every change of the level without being rebuilt.</summary>
    public FrameworkElement CreatePeek(PeekRequest request)
    {
        var grid = new Grid { VerticalAlignment = VerticalAlignment.Center };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        var icon = new Border { HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center };
        grid.Children.Add(icon);
        var bar = new ProgressBarSlim { Thickness = 6, Height = 20, Margin = new Thickness(0, 0, 6, 0) };
        Grid.SetColumn(bar, 1);
        grid.Children.Add(bar);
        VolumeLevel? shown = null;
        void Update()
        {
            var v = _last ?? new VolumeLevel(0, false);
            if (v == shown) return;
            shown = v;
            icon.Child = Speaker(v, 20);
            bar.Value = v.Level;
            bar.FillBrush = v.Muted ? (Brush)Application.Current.FindResource("TextTertiaryBrush") : Brushes.White;
        }
        grid.Loaded += (_, _) => { Changed -= Update; Changed += Update; Update(); };
        grid.Unloaded += (_, _) => Changed -= Update;
        Update();
        return grid;
    }

    event Action? Changed;
    PeekRequest? _peek;

    public void Start()
    {
        _audio = ctx.Services.Get(() => new AudioService(ctx.Ui));
        _audio.VolumeChanged += OnVolumeChanged;
        _audio.Start();
    }

    DispatcherTimer? _demoTimer;   // demo only

    public void Stop()
    {
        _demoTimer?.Stop();
        if (_audio != null)
        {
            _audio.VolumeChanged -= OnVolumeChanged;
            _audio.Stop();
        }
        ctx.Hub.DismissPeek(PeekKey);
    }

    void OnVolumeChanged(float level, bool muted)
    {
        var v = new VolumeLevel(level, muted);
        // Endpoint notifications repeat for per-channel changes; only a visible change re-peeks.
        if (_last is { } l && l.Muted == muted && Math.Abs(l.Level - level) < 0.005f) return;
        _last = v;
        Changed?.Invoke();
        // Same instance every time: the shown peek restarts its 1.5 s and keeps its layer (no rebuild per tick).
        ctx.Hub.RequestPeek(_peek ??= new PeekRequest(Kind, PeekKey, Shown, false, PeekPriority, null));
    }

    /// <summary>Speaker with 1–3 waves by level; muted (or 0) → the speaker struck through, like iOS.</summary>
    static FrameworkElement Speaker(VolumeLevel v, double size)
    {
        bool off = v.Muted || v.Level < 0.005f;
        string glyph = off ? "" : v.Level < 0.34f ? "" : v.Level < 0.67f ? "" : "";
        var text = new TextBlock
        {
            Text = glyph, FontSize = size, Foreground = Brushes.White,
            FontFamily = (FontFamily)Application.Current.FindResource("IconFont"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        if (!off) return text;
        var grid = new Grid { Width = size * 1.1, Height = size * 1.1, Children = { text } };
        // black under-stroke separates the slash from the glyph
        grid.Children.Add(new Line { X1 = size * 0.12, Y1 = size * 0.12, X2 = size * 0.98, Y2 = size * 0.98, Stroke = Brushes.Black, StrokeThickness = 4.5, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round });
        grid.Children.Add(new Line { X1 = size * 0.12, Y1 = size * 0.12, X2 = size * 0.98, Y2 = size * 0.98, Stroke = Brushes.White, StrokeThickness = 1.8, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round });
        return grid;
    }

    /// <summary><c>--demo volume</c>: the level sweeps like a dragged slider, with a short mute at the bottom.</summary>
    public void ApplyDemo(string scenario)
    {
        if (scenario != "volume") return;
        var started = DateTimeOffset.Now;
        void Push()
        {
            double s = (DateTimeOffset.Now - started).TotalSeconds;
            float level = (float)(0.62 + 0.3 * Math.Sin(s * 0.9));
            bool muted = s % 12 > 10;
            OnVolumeChanged(level, muted);
        }
        Push();
        _demoTimer?.Stop();
        _demoTimer = new DispatcherTimer(DispatcherPriority.Normal, ctx.Ui) { Interval = TimeSpan.FromMilliseconds(250) };
        _demoTimer.Tick += (_, _) => Push();
        _demoTimer.Start();
    }
}
