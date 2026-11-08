using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Media;

/// <summary>
/// Media views. Each element re-reads <see cref="MediaFeature.Snapshot"/> on <see cref="MediaFeature.Changed"/>
/// while it is loaded (subscribed on Loaded, dropped on Unloaded — the window throws layers away freely).
/// </summary>
public static class MediaViews
{
    public const double PageHeight = 120, ChipsHeight = 40;
    const double PageArt = 104;

    // ───────────────────────── compact / peek / bubble ─────────────────────────

    public static FrameworkElement CompactArtwork(MediaFeature f) => Artwork(f, 22, 6, glow: false);

    public static FrameworkElement CompactEqualizer(MediaFeature f) => new Equalizer(f);

    public static FrameworkElement Peek(MediaFeature f)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var art = Artwork(f, 44, 10, glow: false);
        art.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(art);
        var title = Text("PeekTitleText");
        var subtitle = Text("PeekSubtitleText");
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(12, 0, 10, 0), Children = { title, subtitle } };
        Grid.SetColumn(texts, 1);
        grid.Children.Add(texts);
        var eq = new Equalizer(f) { VerticalAlignment = VerticalAlignment.Center };
        Grid.SetColumn(eq, 2);
        grid.Children.Add(eq);
        return Live(grid, f, () =>
        {
            var t = f.Snapshot.Track ?? f.LastTrack;
            title.Text = t?.Title ?? "";
            subtitle.Text = t?.Artist ?? "";
            subtitle.Visibility = subtitle.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        });
    }

    public static FrameworkElement BubbleIcon(MediaFeature f)
    {
        var g = IslandIcons.Create(IslandIcons.Note, 16, AccentBrush(f.Snapshot), default)!;
        return Live(g, f, () => g.Fill = AccentBrush(f.Snapshot));
    }

    // ───────────────────────── expanded page ─────────────────────────

    public static FrameworkElement Page(MediaFeature f)
    {
        var root = new StackPanel();
        var top = new Grid { Height = PageHeight };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition());
        var art = Artwork(f, PageArt, 18, glow: true);
        art.VerticalAlignment = VerticalAlignment.Top;
        art.Margin = new Thickness(0, 4, 0, 0);
        top.Children.Add(art);

        var right = new Grid { Margin = new Thickness(18, 0, 0, 0) };
        for (int i = 0; i < 5; i++) right.RowDefinitions.Add(new RowDefinition { Height = i == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        Grid.SetColumn(right, 1);
        top.Children.Add(right);

        var title = Text("TitleText");
        var subtitle = Text("BodyText");
        subtitle.Foreground = Res<Brush>("TextSecondaryBrush");
        subtitle.Margin = new Thickness(0, 1, 0, 0);
        Grid.SetRow(subtitle, 1);
        right.Children.Add(title);
        right.Children.Add(subtitle);

        var bar = new ProgressBarSlim { Margin = new Thickness(0, 0, 0, 1) };
        var elapsed = Text("CaptionText");
        var remaining = Text("CaptionText");
        remaining.HorizontalAlignment = HorizontalAlignment.Right;
        foreach (var t in new[] { elapsed, remaining }) System.Windows.Documents.Typography.SetNumeralAlignment(t, FontNumeralAlignment.Tabular);
        var timeline = new StackPanel { Children = { bar, new Grid { Children = { elapsed, remaining } } } };
        Grid.SetRow(timeline, 3);
        right.Children.Add(timeline);
        bar.Seeked += f.Seek;

        var playIcon = IslandIcons.GeometryFor(IslandIcons.Play, 22);
        var pauseIcon = IslandIcons.GeometryFor(IslandIcons.Pause, 22);
        var prev = new IconButton { Icon = IslandIcons.GeometryFor(IslandIcons.Previous, 20), FontSize = 20, Background = Brushes.Transparent, Margin = new Thickness(8, 0, 8, 0) };
        var play = new IconButton { Icon = playIcon, Width = 42, Height = 42, FontSize = 22, Margin = new Thickness(8, 0, 8, 0) };
        var next = new IconButton { Icon = IslandIcons.GeometryFor(IslandIcons.Next, 20), FontSize = 20, Background = Brushes.Transparent, Margin = new Thickness(8, 0, 8, 0) };
        prev.Click += (_, _) => f.Previous();
        play.Click += (_, _) => f.PlayPause();
        next.Click += (_, _) => f.Next();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, Children = { prev, play, next } };

        var speakerIcon = IslandIcons.GeometryFor(IslandIcons.Speaker, 16);
        var mutedIcon = IslandIcons.GeometryFor(IslandIcons.SpeakerMuted, 16);
        var mute = new IconButton { Icon = speakerIcon, Width = 28, Height = 28, FontSize = 16, Background = Brushes.Transparent };
        mute.Click += (_, _) => f.ToggleMute();
        var volumeBar = new ProgressBarSlim { Width = 72, IsInteractive = true, Cursor = Cursors.Hand, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(4, 0, 0, 0) };
        volumeBar.Dragged += v => f.SetVolume((float)v);
        var volume = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, Children = { mute, volumeBar } };
        volume.MouseWheel += (_, e) =>
        {
            if (f.Volume is { } now) f.SetVolume(now.Level + Math.Sign(e.Delta) * 0.02f);
            e.Handled = true;
        };

        var controls = new Grid { Margin = new Thickness(0, 4, 0, 0), Children = { buttons, volume } };
        Grid.SetRow(controls, 4);
        right.Children.Add(controls);
        root.Children.Add(top);

        var chips = new StackPanel { Orientation = Orientation.Horizontal, Height = 26, Margin = new Thickness(0, ChipsHeight - 26, 0, 0) };
        root.Children.Add(chips);
        string chipsKey = "";

        void Tick()
        {
            var s = f.Snapshot;
            if (s.Duration is not { } d || d <= TimeSpan.Zero) return;
            var p = s.EstimatedPosition(DateTimeOffset.Now) ?? TimeSpan.Zero;
            if (!bar.IsDragging) bar.Value = p.TotalSeconds / d.TotalSeconds;
            else p = TimeSpan.FromSeconds(bar.Value * d.TotalSeconds);
            elapsed.Text = Time(p);
            remaining.Text = "−" + Time(d - p);
        }

        void Update()
        {
            var s = f.Snapshot;
            if (s.Track is { } t)
            {
                title.Text = t.Title;
                subtitle.Text = string.Join(" · ", new[] { t.Artist, t.Album }.Where(x => x.Length > 0));
            }
            else
            {
                title.Text = "Ничего не играет";
                subtitle.Text = f.LastTrack is { } last ? $"{last.Title} · {last.Artist}".TrimEnd(' ', '·') : "Включите музыку в любом плеере";
            }
            subtitle.Visibility = subtitle.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

            bool hasTimeline = s.Track != null && s.Duration is { } d && d > TimeSpan.Zero;
            timeline.Visibility = hasTimeline ? Visibility.Visible : Visibility.Collapsed;
            bar.IsInteractive = hasTimeline && s.CanSeek;
            bar.Cursor = bar.IsInteractive ? Cursors.Hand : null;
            bar.FillBrush = Brushes.White;
            Tick();

            play.Icon = s.IsPlaying ? pauseIcon : playIcon;
            play.IsEnabled = s.CanPlayPause;
            prev.IsEnabled = s.Track != null && s.CanPrevious;
            next.IsEnabled = s.Track != null && s.CanNext;

            var v = f.Volume;
            volume.Visibility = v != null ? Visibility.Visible : Visibility.Collapsed;
            if (v is { } vol)
            {
                bool silent = vol.Muted || vol.Level < 0.005f;
                mute.Icon = silent ? mutedIcon : speakerIcon;
                if (!volumeBar.IsDragging) volumeBar.Value = vol.Muted ? 0 : vol.Level;
            }

            var key = string.Join("\n", s.Sessions.Select(x => x.Id + "\t" + x.AppName)) + "\n" + s.CurrentSessionId;
            if (key != chipsKey)
            {
                chipsKey = key;
                chips.Children.Clear();
                foreach (var info in s.Sessions) chips.Children.Add(Chip(f, info, info.Id == s.CurrentSessionId));
            }
            chips.Visibility = s.Sessions.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        }

        var ticker = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(500) };
        ticker.Tick += (_, _) => { if (f.Snapshot.IsPlaying || bar.IsDragging) Tick(); };
        root.Loaded += (_, _) => ticker.Start();
        root.Unloaded += (_, _) => ticker.Stop();
        return Live(root, f, Update);
    }

    static FrameworkElement Chip(MediaFeature f, MediaSessionInfo info, bool selected)
    {
        var text = new TextBlock
        {
            Text = info.AppName, Style = Res<Style>("BodyText"), FontSize = 12,
            Foreground = selected ? Res<Brush>("TextPrimaryBrush") : Res<Brush>("TextSecondaryBrush"),
        };
        var chip = new Border
        {
            CornerRadius = new CornerRadius(13), Padding = new Thickness(12, 0, 12, 0), Margin = new Thickness(0, 0, 6, 0),
            Background = selected ? Res<Brush>("ButtonFillHoverBrush") : Res<Brush>("ButtonFillBrush"),
            Cursor = selected ? null : Cursors.Hand, Child = text,
        };
        if (!selected)
        {
            chip.MouseLeftButtonUp += (_, _) => f.SelectSession(info.Id);
            _ = new PressScale(chip);
        }
        return chip;
    }

    // ───────────────────────── bits ─────────────────────────

    /// <summary>Rounded artwork (center-cropped); no artwork → a note on gray. The page variant glows in the accent.</summary>
    static FrameworkElement Artwork(MediaFeature f, double size, double radius, bool glow)
    {
        var brush = new ImageBrush { Stretch = Stretch.UniformToFill };
        var image = new Border { CornerRadius = new CornerRadius(radius), Background = brush };
        RenderOptions.SetBitmapScalingMode(image, BitmapScalingMode.HighQuality);
        var placeholder = new Border
        {
            CornerRadius = new CornerRadius(radius), Background = Res<Brush>("ButtonFillBrush"),
            Child = IslandIcons.Create(IslandIcons.Note, Math.Round(size * 0.46), Res<Brush>("TextSecondaryBrush"), default),
        };
        var grid = new Grid { Width = size, Height = size, Children = { placeholder, image } };
        var fx = glow ? new DropShadowEffect { BlurRadius = 44, ShadowDepth = 0, Opacity = 0 } : null;
        if (fx != null) image.Effect = fx;
        return Live(grid, f, () =>
        {
            var s = f.Snapshot;
            bool has = s.Track != null && s.Artwork != null;
            brush.ImageSource = has ? s.Artwork : null;
            image.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
            placeholder.Visibility = has ? Visibility.Collapsed : Visibility.Visible;
            if (fx != null) { fx.Color = Accent(s); fx.Opacity = has ? 0.7 : 0; }
        });
    }

    internal static Color Accent(MediaSnapshot s) => s.Track == null
        ? Res<Color>("NeutralAccentColor")
        : Color.FromRgb(s.Accent.r, s.Accent.g, s.Accent.b);

    static Brush AccentBrush(MediaSnapshot s)
    {
        var b = new SolidColorBrush(Accent(s));
        b.Freeze();
        return b;
    }

    static string Time(TimeSpan t) => t.TotalHours >= 1 ? t.ToString(@"h\:mm\:ss") : $"{(int)t.TotalMinutes}:{t.Seconds:00}";

    static T Live<T>(T element, MediaFeature f, Action update) where T : FrameworkElement
    {
        void OnChanged() => update();
        element.Loaded += (_, _) => { f.Changed -= OnChanged; f.Changed += OnChanged; update(); };
        element.Unloaded += (_, _) => f.Changed -= OnChanged;
        update();
        return element;
    }

    static TextBlock Text(string style) => new() { Style = Res<Style>(style) };

    static TextBlock Glyph(string glyph, double size) => new()
    {
        Text = glyph, FontFamily = Res<FontFamily>("IconFont"), FontSize = size,
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
    };

    static T Res<T>(string key) => (T)Application.Current.FindResource(key);

    /// <summary>Demo check of the «≤ 30 frames/s» budget: logs equalizer redraws per second over 5 s.</summary>
    internal static void LogEqualizerFps(Dispatcher ui)
    {
        int start = 0;
        var t = new DispatcherTimer(DispatcherPriority.Background, ui) { Interval = TimeSpan.FromSeconds(3) };
        t.Tick += (_, _) =>
        {
            if (t.Interval.TotalSeconds < 4) { start = Equalizer.Frames; t.Interval = TimeSpan.FromSeconds(5); return; }
            t.Stop();
            Log.Info($"demo: equalizer {(Equalizer.Frames - start) / 5.0:F1} frames/s");
        };
        t.Start();
    }

    /// <summary>
    /// 4 bars (3 DIP wide, 3…16 DIP tall) driven by the real peak level at 30 Hz, each with its own phase and
    /// smoothing; on pause they fall into dots and dim to 40 %, then the timer stops (0 frames at rest).
    /// </summary>
    sealed class Equalizer : FrameworkElement
    {
        const double BarW = 3, Gap = 2, MinH = 3, MaxH = 16;
        static readonly double[] Omega = [7.3, 9.1, 5.9, 8.4], Phase = [0, 1.7, 3.1, 4.6], Gain = [0.9, 1.2, 1.0, 0.8],
                                 Attack = [0.6, 0.5, 0.55, 0.45], Release = [0.22, 0.3, 0.18, 0.26];
        internal static int Frames;

        readonly MediaFeature _f;
        readonly DispatcherTimer _timer;
        readonly Stopwatch _clock = Stopwatch.StartNew();
        readonly double[] _h = [MinH, MinH, MinH, MinH];
        double _opacity = 0.4;
        Brush _brush = Brushes.White;

        public Equalizer(MediaFeature f)
        {
            _f = f;
            Width = 4 * BarW + 3 * Gap;
            Height = MaxH;
            _timer = new DispatcherTimer(DispatcherPriority.Normal) { Interval = TimeSpan.FromSeconds(1.0 / 30) };
            _timer.Tick += (_, _) => Step();
            if (Playing) { _opacity = 1; for (int i = 0; i < 4; i++) _h[i] = MinH + (MaxH - MinH) * 0.4; }
            Live(this, f, () =>
            {
                _brush = AccentBrush(_f.Snapshot);
                if (IsLoaded && !_timer.IsEnabled) _timer.Start();
                InvalidateVisual();
            });
            Unloaded += (_, _) => _timer.Stop();
        }

        bool Playing => _f.Snapshot.IsPlaying && _f.Snapshot.Track != null;

        void Step()
        {
            bool playing = Playing;
            double t = _clock.Elapsed.TotalSeconds;
            // sqrt: music peaks sit around 0.1–0.5; a small floor keeps them alive when the meter reads silence.
            double level = playing ? Math.Max(0.12, Math.Sqrt(Math.Clamp(_f.Peak(), 0, 1))) : 0;
            bool moving = false;
            for (int i = 0; i < 4; i++)
            {
                double target = playing
                    ? MinH + (MaxH - MinH) * Math.Clamp(level * Gain[i] * (0.55 + 0.45 * Math.Sin(t * Omega[i] + Phase[i])), 0, 1)
                    : MinH;
                double h = _h[i] + (target - _h[i]) * (target > _h[i] ? Attack[i] : Release[i]);
                moving |= Math.Abs(h - _h[i]) > 0.02;
                _h[i] = h;
            }
            double to = playing ? 1 : 0.4;
            _opacity += (to - _opacity) * 0.25;
            moving |= Math.Abs(to - _opacity) > 0.01;
            if (!playing && !moving)
            {
                _timer.Stop();
                for (int i = 0; i < 4; i++) _h[i] = MinH;
                _opacity = 0.4;
            }
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext dc)
        {
            Frames++;
            dc.PushOpacity(_opacity);
            for (int i = 0; i < 4; i++)
            {
                double h = _h[i];
                dc.DrawRoundedRectangle(_brush, null, new Rect(i * (BarW + Gap), (MaxH - h) / 2, BarW, h), BarW / 2, BarW / 2);
            }
            dc.Pop();
        }
    }
}
