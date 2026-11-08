using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Countdown;
using DynamicIsland.Features.Battery;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.TimerHud;

/// <summary>
/// Countdown in the island: presets and ±1 min on the page, a ring + remaining time in the compact view, and on
/// the end a sticky peek that shakes, glows and rings every 3 s until a click (at most 30 s). UI thread only.
/// </summary>
public sealed class TimerFeature : IIslandFeature
{
    const string PeekKey = "timer-finished";
    static readonly TimeSpan RingEvery = TimeSpan.FromSeconds(3), GiveUpAfter = TimeSpan.FromSeconds(30);

    readonly FeatureContext _ctx;
    readonly Func<DateTimeOffset> _clock;
    readonly Action _ring;
    readonly TimerModel _model;
    readonly TimerViewModel _vm = new();
    readonly DispatcherTimer _tick;
    TimeSpan _skew;                                  // demo only: pretend time has passed
    DateTimeOffset? _finishedAt, _lastRing;

    public TimerFeature(FeatureContext ctx) : this(ctx, null, null) { }

    /// <param name="clock">Test seam; null = system clock.</param>
    /// <param name="ring">Test seam for the end sound; null = system «Exclamation» (silent in demo mode).</param>
    internal TimerFeature(FeatureContext ctx, Func<DateTimeOffset>? clock, Action? ring)
    {
        _ctx = ctx;
        _clock = clock ?? (() => DateTimeOffset.Now);
        _ring = ring ?? (ctx.IsDemo ? () => { } : () => System.Media.SystemSounds.Exclamation.Play());
        _model = new TimerModel(Now);
        _tick = new DispatcherTimer(TimeSpan.FromMilliseconds(250), DispatcherPriority.Normal, (_, _) => Refresh(), ctx.Ui);
        _tick.Stop();
    }

    DateTimeOffset Now() => _clock() + _skew;

    public ActivityKind Kind => ActivityKind.Timer;
    public string Title => "Таймер";
    public string Glyph => "";
    public bool HasExpandedPage => true;
    public double CompactContentWidth => 220;
    public double ExpandedPageHeight => 112;

    internal TimerModel Model => _model;

    // ───────────────────────────── commands ─────────────────────────────

    internal void StartTimer(TimeSpan duration)
    {
        _finishedAt = null;
        _ctx.Hub.DismissPeek(PeekKey);
        _model.Start(duration);
        Refresh();
    }

    internal void TogglePause()
    {
        if (_model.IsRunning) _model.Pause();
        else if (!_model.IsFinished && _model.Remaining > TimeSpan.Zero) _model.Resume();
        Refresh();
    }

    internal void Add(TimeSpan delta)
    {
        _model.Add(delta);
        Refresh();
    }

    /// <summary>Back to idle: also what a click on the finished peek does.</summary>
    internal void ResetTimer()
    {
        _finishedAt = null;
        _model.Reset();
        _ctx.Hub.DismissPeek(PeekKey);
        Refresh();
    }

    internal void Acknowledge() => ResetTimer();

    // ───────────────────────────── state sync (ticks) ─────────────────────────────

    /// <summary>Pulls the model into the view model, the hub presence, the end peek and the sound. Cheap; idempotent.</summary>
    internal void Refresh()
    {
        try
        {
            var now = Now();
            if (_model.IsFinished)
            {
                if (_finishedAt == null)
                {
                    _finishedAt = _lastRing = now;
                    SafeRing();
                    Alert();
                    _ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Timer, PeekKey, GiveUpAfter, true,
                                                         Priorities.TimerFinished, _model.Duration));
                }
                else if (now - _finishedAt >= GiveUpAfter) { ResetTimer(); return; }
                else if (now - _lastRing >= RingEvery) { _lastRing = now; SafeRing(); Alert(); }
            }

            bool paused = !_model.IsRunning && !_model.IsFinished && _model.Remaining > TimeSpan.Zero;
            _vm.Update(_model, paused);
            _ctx.Hub.SetPresence(ActivityKind.Timer,
                _model.IsFinished ? Priorities.TimerFinished : _model.IsRunning || paused ? Priorities.TimerRunning : 0);

            bool needTick = _model.IsRunning || _model.IsFinished;
            if (needTick && !_tick.IsEnabled) _tick.Start();
            else if (!needTick && _tick.IsEnabled) _tick.Stop();
        }
        catch (Exception ex) { Log.Error(ex, "timer refresh"); }
    }

    // The figure itself shakes and glows orange (spec «Движение»: «фигура трижды вздрагивает»).
    void Alert() => _ctx.Island?.Alert(((SolidColorBrush)ExtrasUi.Res("OrangeBrush")).Color);

    void SafeRing()
    {
        try { _ring(); }
        catch (Exception ex) { Log.Error(ex, "timer sound"); }
    }

    public void Start() => Refresh();

    public void Stop()
    {
        ResetTimer();
        _tick.Stop();
    }

    // ───────────────────────────── views ─────────────────────────────

    public FrameworkElement CreateCompactLeft()
    {
        var ring = new ProgressRing { Width = 20, Height = 20, Thickness = 3 };
        ring.SetBinding(ProgressRing.ValueProperty, new Binding(nameof(TimerViewModel.Progress)) { Source = _vm });
        return ring;
    }

    public FrameworkElement CreateCompactRight()
    {
        var t = ExtrasUi.Text("", "TabularText");
        t.SetBinding(TextBlock.TextProperty, new Binding(nameof(TimerViewModel.TimeText)) { Source = _vm });
        return t;
    }

    public FrameworkElement CreatePeek(PeekRequest request)
    {
        var length = request.Payload is TimeSpan d ? Describe(d) : "";
        var grid = new Grid { Background = Brushes.Transparent, Cursor = System.Windows.Input.Cursors.Hand };
        var content = ExtrasUi.HudPeek(new HudPayload("", "OrangeBrush", "Время вышло", $"Таймер · {length}"));
        grid.Children.Add(content);

        // the badge pulses orange; the shake belongs to the island figure (IslandWindow.Alert)
        var glow = new DropShadowEffect { Color = ((SolidColorBrush)ExtrasUi.Res("OrangeBrush")).Color, BlurRadius = 20, ShadowDepth = 0, Opacity = 0.9 };
        ((Grid)content).Children[0].Effect = glow;
        glow.BeginAnimation(DropShadowEffect.OpacityProperty, new DoubleAnimation(0.25, 0.95, TimeSpan.FromMilliseconds(500))
        {
            AutoReverse = true, RepeatBehavior = new RepeatBehavior(30), EasingFunction = new SineEase(),
        });

        grid.MouseLeftButtonDown += (_, _) => Acknowledge();
        return grid;
    }

    public FrameworkElement? CreateExpandedPage()
    {
        var grid = new Grid { Height = ExpandedPageHeight };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(112) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());

        var ring = new ProgressRing { Width = 104, Height = 104, Thickness = 6, HorizontalAlignment = HorizontalAlignment.Left };
        ring.SetBinding(ProgressRing.ValueProperty, new Binding(nameof(TimerViewModel.Progress)) { Source = _vm });
        var time = ExtrasUi.Text("", "TabularText");
        time.FontSize = 24;
        time.HorizontalAlignment = HorizontalAlignment.Left;
        time.Width = 104;
        time.TextAlignment = TextAlignment.Center;
        time.SetBinding(TextBlock.TextProperty, new Binding(nameof(TimerViewModel.TimeText)) { Source = _vm });
        grid.Children.Add(ring);
        grid.Children.Add(time);

        var right = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var status = ExtrasUi.Text("", "CaptionText");
        status.Margin = new Thickness(2, 0, 0, 8);
        status.SetBinding(TextBlock.TextProperty, new Binding(nameof(TimerViewModel.StatusText)) { Source = _vm });
        right.Children.Add(status);

        var presets = new StackPanel { Orientation = Orientation.Horizontal };
        foreach (int m in new[] { 1, 5, 10, 25, 45 })
        {
            var chip = ExtrasUi.Chip($"{m} мин", () => StartTimer(TimeSpan.FromMinutes(m)), 70);
            chip.Margin = new Thickness(0, 0, 8, 0);
            presets.Children.Add(chip);
        }
        right.Children.Add(presets);

        var controls = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 10, 0, 0) };
        controls.Children.Add(Dimmed(ExtrasUi.Chip("−1 мин", () => Add(TimeSpan.FromMinutes(-1)), 70), nameof(TimerViewModel.HasTimer)));
        var play = new IconButton { Margin = new Thickness(8, 0, 0, 0), Width = 32, Height = 32, FontSize = 14 };
        play.SetBinding(IconButton.GlyphProperty, new Binding(nameof(TimerViewModel.PlayPauseGlyph)) { Source = _vm });
        play.SetBinding(UIElement.IsEnabledProperty, new Binding(nameof(TimerViewModel.CanToggle)) { Source = _vm });
        play.Click += (_, _) => TogglePause();
        controls.Children.Add(play);
        var reset = new IconButton { Glyph = "", Margin = new Thickness(8, 0, 8, 0), Width = 32, Height = 32, FontSize = 14 };
        reset.SetBinding(UIElement.IsEnabledProperty, new Binding(nameof(TimerViewModel.HasTimer)) { Source = _vm });
        reset.Click += (_, _) => ResetTimer();
        controls.Children.Add(reset);
        controls.Children.Add(Dimmed(ExtrasUi.Chip("+1 мин", () => Add(TimeSpan.FromMinutes(1)), 70), nameof(TimerViewModel.HasTimer)));
        right.Children.Add(controls);

        Grid.SetColumn(right, 1);
        grid.Children.Add(right);
        return grid;
    }

    Border Dimmed(Border chip, string property)
    {
        var b = new Binding(property) { Source = _vm };
        chip.SetBinding(UIElement.IsEnabledProperty, b);
        chip.SetBinding(UIElement.OpacityProperty, new Binding(property) { Source = _vm, Converter = DimConverter.Instance });
        return chip;
    }

    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText("", 15, ExtrasUi.Res("OrangeBrush"));

    static string Describe(TimeSpan d) => d.TotalMinutes >= 1 && d.TotalSeconds % 60 == 0
        ? $"{(int)d.TotalMinutes} мин" : TimerViewModel.Format(d);

    // ───────────────────────────── demo ─────────────────────────────

    public void ApplyDemo(string scenario)
    {
        if (scenario.StartsWith("timer")) _skew = TimeSpan.Zero;   // a second pass (tour) must start from the real clock
        switch (scenario)
        {
            case "timer":
            case "timer-expanded":
                StartTimer(TimeSpan.FromMinutes(25));
                _skew = TimeSpan.FromMinutes(25) - TimeSpan.FromSeconds(12 * 60 + 34);   // shows 12:34
                Refresh();
                if (scenario == "timer-expanded") { _ctx.Island?.ExpandTo(ActivityKind.Timer); _ctx.Island?.SetPinned(true); }
                break;
            case "timer-done":
                StartTimer(TimeSpan.FromMinutes(5));
                _skew = TimeSpan.FromMinutes(5);
                Refresh();
                break;
        }
    }
}

/// <summary>What the timer views bind to (bindings hold it weakly, so dropped layers don't leak).</summary>
internal sealed class TimerViewModel : INotifyPropertyChanged
{
    string _timeText = "0:00", _status = "Выберите время", _glyph = "";
    double _progress;
    bool _hasTimer, _canToggle;

    public event PropertyChangedEventHandler? PropertyChanged;

    public string TimeText { get => _timeText; private set => Set(ref _timeText, value); }
    public string StatusText { get => _status; private set => Set(ref _status, value); }
    public string PlayPauseGlyph { get => _glyph; private set => Set(ref _glyph, value); }
    public double Progress { get => _progress; private set => Set(ref _progress, value); }
    public bool HasTimer { get => _hasTimer; private set => Set(ref _hasTimer, value); }
    public bool CanToggle { get => _canToggle; private set => Set(ref _canToggle, value); }

    public void Update(TimerModel m, bool paused)
    {
        var left = m.Remaining;
        TimeText = Format(left);
        Progress = m.Duration > TimeSpan.Zero ? Math.Clamp(left / m.Duration, 0, 1) : 0;
        if (m.IsFinished) Progress = 1;
        HasTimer = m.IsRunning || paused || m.IsFinished;
        CanToggle = m.IsRunning || paused;
        PlayPauseGlyph = m.IsRunning ? "" : "";
        StatusText = m.IsFinished ? "Время вышло" : m.IsRunning ? "Идёт" : paused ? "Пауза" : "Выберите время";
    }

    /// <summary>m:ss, h:mm:ss from an hour; a started second counts (ceiling) so 0:00 means done.</summary>
    public static string Format(TimeSpan t)
    {
        int s = Math.Max(0, (int)Math.Ceiling(t.TotalSeconds));
        return s >= 3600 ? $"{s / 3600}:{s % 3600 / 60:00}:{s % 60:00}" : $"{s / 60}:{s % 60:00}";
    }

    void Set<T>(ref T field, T value, [CallerMemberName] string? name = null)
    {
        if (EqualityComparer<T>.Default.Equals(field, value)) return;
        field = value;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
    }
}
