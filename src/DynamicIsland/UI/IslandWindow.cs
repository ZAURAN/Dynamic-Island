using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Shapes;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.UI;

/// <summary>
/// The transparent topmost overlay and the black island in it: shape geometry, springs (width, height, radius,
/// bubbleX, bubbleScale), content transitions, hover tracking, focus mode, tab strip, fullscreen hiding.
/// UI thread only.
/// </summary>
public sealed partial class IslandWindow : Window
{
    /// <summary>Left/right/bottom padding of the expanded panel; pages are <see cref="PageWidth"/> wide.</summary>
    public const double PagePadding = 20;
    public const double TabStripHeight = 30;
    public static double PageWidth => IslandLayout.Expanded(0).Width - 2 * PagePadding;
    const double CompactPadding = 12;
    const double SwapAt = 0.4;                           // content changes after 40 % of the shape's path
    static readonly TimeSpan ForceGrace = TimeSpan.FromSeconds(1.5);

    static double CenterX => IslandLayout.WindowSize.w / 2;
    // The window hangs from the monitor top; everything drawn sits TopGap lower, so the island floats below the edge.
    const double TopGap = IslandLayout.TopGap;
    /// <summary>How far down from the monitor top a foreground window counts as under the island: the gap plus the compact height.</summary>
    internal static double TuckProbeHeight => TopGap + IslandLayout.Compact(0).Height;

    readonly ActivityHub _hub;
    readonly IReadOnlyList<IIslandFeature> _features;
    readonly Func<AppSettings> _settings;
    readonly MonitorService _monitors = new();
    readonly CursorTracker _cursor = new();
    readonly HoverDwell _dwell = new();
    readonly System.Windows.Threading.DispatcherTimer _fullscreenPoll = new() { Interval = TimeSpan.FromSeconds(1) };
    ForegroundWatcher? _foreground;

    // Springs. Default feel 0.42 / 0.78; expand 0.38 / 0.72; collapse 0.34 / 0.86 (spec «Движение»).
    readonly Spring _w, _h, _r, _bubbleX, _bubbleScale;
    readonly Spring _shadow = new(0, 0.3, 1);
    // Distance from the window top to the shape: TopGap, or 0 for the sliver tucked over a maximized window's tabs.
    readonly Spring _gap = new(TopGap, 0.42, 0.78);
    readonly Func<double, bool> _frame;

    readonly Canvas _root = new();
    readonly Path _shape = new() { Fill = Brushes.Black };
    readonly Canvas _content = new();
    readonly Grid _bubble = new() { Width = 36, Height = 36, Cursor = Cursors.Hand, Visibility = Visibility.Collapsed };
    readonly Border _bubbleIcon = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    readonly ScaleTransform _bubbleTransform = new(0, 0, 18, 18);
    readonly StackPanel _dots = new() { Orientation = Orientation.Horizontal, Visibility = Visibility.Collapsed };
    readonly Ellipse _micDot, _camDot;
    readonly ScaleTransform _alertScale = new(1, 1, CenterX, TopGap);   // center follows the shape (ApplyShape)
    readonly Spring _alert = new(1, 0.32, 0.35);
    readonly DropShadowEffect _alertFx = new() { BlurRadius = 26, ShadowDepth = 0, Opacity = 0 };
    bool _alerting;
    readonly DropShadowEffect _shadowFx = new() { BlurRadius = 24, ShadowDepth = 8, Direction = 270, Opacity = 0, Color = Colors.Black };

    IntPtr _hwnd;
    IslandVisual? _visual;
    Layer? _current;
    Pending? _pending;
    (double W, double H) _swapFrom;
    ActivityKind? _bubbleKind;
    ActivityKind? _requestedPage;
    bool _pinned, _force, _hiddenFs, _hiddenUser, _tucked, _keyboardMode, _dotsWanted, _mic, _cam;
    double _reserve;                                   // strip at each side of the shape kept free for the privacy dots
    DateTimeOffset _forceSince;

    public IslandWindow(ActivityHub hub, IReadOnlyList<IIslandFeature> features, Func<AppSettings> settings)
    {
        _hub = hub;
        _features = features;
        _settings = settings;
        _frame = OnFrame;
        var idle = IslandLayout.IdlePill;
        _w = new Spring(idle.Width, 0.42, 0.78);
        _h = new Spring(idle.Height, 0.42, 0.78);
        _r = new Spring(idle.BottomRadius, 0.42, 0.78);
        _bubbleX = new Spring(CenterX, 0.42, 0.78);
        _bubbleScale = new Spring(0, 0.45, 0.68);
        Monitor = _monitors.Resolve(settings().MonitorDeviceName);

        Title = "Dynamic Island";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        ResizeMode = ResizeMode.NoResize;
        WindowStartupLocation = WindowStartupLocation.Manual;
        Width = IslandLayout.WindowSize.w;
        Height = IslandLayout.WindowSize.h;
        Left = (SystemParameters.PrimaryScreenWidth - Width) / 2;
        Top = 0;
        Focusable = false;
        AllowDrop = true;

        _root.Width = Width;
        _root.Height = Height;
        _root.UseLayoutRounding = true;
        TextOptions.SetTextFormattingMode(_root, TextFormattingMode.Ideal);
        TextOptions.SetTextRenderingMode(_root, TextRenderingMode.Grayscale);   // layered windows can't do ClearType
        RenderOptions.SetEdgeMode(_shape, EdgeMode.Unspecified);                  // antialiased outline

        _root.RenderTransform = _alertScale;
        _content.Width = Width;
        _content.Height = Height;
        PlaceAtGap();
        _root.Children.Add(_shape);
        _root.Children.Add(_content);

        _bubble.Children.Add(new Ellipse { Fill = Brushes.Black });
        _bubble.Children.Add(_bubbleIcon);
        _bubble.RenderTransform = _bubbleTransform;
        _bubble.MouseLeftButtonUp += (_, _) => { if (_bubbleKind is { } k) ExpandTo(k); };
        _root.Children.Add(_bubble);

        _micDot = Dot("OrangeBrush");
        _camDot = Dot("GreenBrush");
        _dots.Children.Add(_micDot);
        _dots.Children.Add(_camDot);
        _root.Children.Add(_dots);

        Content = _root;

        _shape.PreviewMouseLeftButtonDown += OnIslandPressed;
        _content.PreviewMouseLeftButtonDown += OnIslandPressed;
        Drop += OnDrop;

        _hub.PresenceChanged += Recompute;
        _hub.PeekChanged += Recompute;
        _monitors.DisplaysChanged += () => MoveToMonitor(_settings().MonitorDeviceName);
        _cursor.Moved += OnCursor;
        _fullscreenPoll.Tick += (_, _) => EvaluateFullscreen();
        SourceInitialized += OnSourceInitialized;
        Closed += (_, _) => { _cursor.Stop(); _fullscreenPoll.Stop(); _foreground?.Dispose(); _monitors.Dispose(); };
    }

    /// <summary>The monitor the island sits on.</summary>
    public MonitorInfo Monitor { get; private set; }

    /// <summary>What the island currently targets (null before the first layout).</summary>
    public IslandVisual? Visual => _visual;

    public event Action<IReadOnlyList<string>>? FilesDropped;

    // ───────────────────────────── public API ─────────────────────────────

    /// <summary>Opens the expanded panel on <paramref name="page"/> (hotkey, bubble click).</summary>
    public void ExpandTo(ActivityKind page)
    {
        _requestedPage = page;
        _force = true;
        _forceSince = DateTimeOffset.Now;
        _dwell.Enter();
        Recompute();
    }

    public void Collapse()
    {
        _force = false;
        _requestedPage = null;
        _dwell.Reset(requireExit: true);
        Recompute();
    }

    /// <summary>Chat focus / drag in progress: the panel doesn't collapse while pinned.</summary>
    public void SetPinned(bool pinned)
    {
        if (_pinned == pinned) return;
        _pinned = pinned;
        if (!pinned && !_dwell.IsHovering) { _force = false; _requestedPage = null; }
        Recompute();
    }

    /// <summary>Lets the window take keyboard focus (chat input): drops WS_EX_NOACTIVATE and activates.</summary>
    public void EnterKeyboardMode()
    {
        _keyboardMode = true;
        ApplyExStyle();
        Activate();
    }

    public void LeaveKeyboardMode()
    {
        _keyboardMode = false;
        ApplyExStyle();
    }

    public void SetHiddenByFullscreen(bool hidden)
    {
        if (_hiddenFs == hidden) return;
        _hiddenFs = hidden;
        Log.Info($"island hidden by fullscreen: {hidden}");
        // Leaving fullscreen doesn't always change the foreground (window closed → nothing active),
        // so re-check once a second while hidden — and only then.
        if (hidden) _fullscreenPoll.Start(); else _fullscreenPoll.Stop();
        Recompute();
    }

    public void SetHiddenByUser(bool hidden)
    {
        if (_hiddenUser == hidden) return;
        _hiddenUser = hidden;
        Recompute();
    }

    public void SetPrivacyDots(bool mic, bool cam)
    {
        _micDot.Visibility = mic ? Visibility.Visible : Visibility.Collapsed;
        _camDot.Visibility = cam ? Visibility.Visible : Visibility.Collapsed;
        _dotsWanted = mic || cam;
        _mic = mic; _cam = cam;
        Recompute();                                   // the island widens (or shrinks back) around the dots
    }

    /// <summary>Re-centers on the named monitor (null = primary) and re-reads the settings.</summary>
    public void MoveToMonitor(string? deviceName)
    {
        Monitor = _monitors.Resolve(deviceName);
        Position();
        EvaluateFullscreen();
        Recompute();
    }

    /// <summary>
    /// A feature's <c>CompactContentWidth</c> / <c>ExpandedPageHeight</c> changed (list grew, chat got a line…):
    /// re-run the layout; the shape springs to the new size and the shown content takes it without a transition.
    /// </summary>
    public void RequestLayout() => Recompute();

    /// <summary>
    /// «Вздрагивание»: the whole figure (shape and content) swells 1→1.04→1 three times and glows in <paramref name="glow"/>
    /// (timer finished). Re-calling restarts it from the current value, no jump.
    /// </summary>
    public void Alert(Color glow)
    {
        var begin = TimeSpan.FromMilliseconds(300);              // the shape is still growing to the peek: start as it arrives
        if (!IslandMotion.Reduced)
        {
            var kick = new System.Windows.Threading.DispatcherTimer { Interval = begin };
            kick.Tick += (_, _) => { kick.Stop(); _alert.Kick(1.17); SpringDriver.Run(_frame); };
            kick.Start();
        }

        _alertFx.Color = glow;
        _alerting = true;
        var pulse = new DoubleAnimation(0, 0.9, TimeSpan.FromMilliseconds(420))
        {
            AutoReverse = true, RepeatBehavior = new RepeatBehavior(2), BeginTime = begin, EasingFunction = new SineEase(),
        };
        pulse.Completed += (_, _) => { _alerting = false; _alertFx.BeginAnimation(DropShadowEffect.OpacityProperty, null); _alertFx.Opacity = 0; ApplyShape(); };
        _alertFx.BeginAnimation(DropShadowEffect.OpacityProperty, pulse);
        ApplyShape();
    }

    /// <summary>First-run entrance: grows from a 0×0 point with a pronounced bounce (damping 0.6).</summary>
    public void PlayIntro()
    {
        foreach (var s in new[] { _w, _h, _r }) { s.Snap(0); s.Retune(0.5, IslandMotion.Reduced ? 1 : 0.6); }
        _visual = null;
        Recompute(keepTune: true);
    }

    // ───────────────────────────── window plumbing ─────────────────────────────

    void OnSourceInitialized(object? sender, EventArgs e)
    {
        _hwnd = new WindowInteropHelper(this).Handle;
        ApplyExStyle();
        Position();
        _foreground = new ForegroundWatcher(_hwnd);
        _foreground.ForegroundChanged += EvaluateFullscreen;
        _cursor.Start(20);
        EvaluateFullscreen();
        Recompute();
    }

    void ApplyExStyle()
    {
        if (_hwnd == IntPtr.Zero) return;
        long ex = Native.GetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE).ToInt64();
        ex = (ex | Native.WS_EX_TOOLWINDOW) & ~Native.WS_EX_APPWINDOW;
        ex = _keyboardMode ? ex & ~Native.WS_EX_NOACTIVATE : ex | Native.WS_EX_NOACTIVATE;
        Native.SetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE, new IntPtr(ex));
    }

    /// <summary>Top edge at the monitor top (the shape floats <see cref="TopGap"/> lower), centered, size <see cref="IslandLayout.WindowSize"/> at the monitor's DPI.</summary>
    void Position()
    {
        if (_hwnd == IntPtr.Zero) return;
        var m = Monitor;
        int w = (int)Math.Round(IslandLayout.WindowSize.w * m.DpiScale);
        int h = (int)Math.Round(IslandLayout.WindowSize.h * m.DpiScale);
        int x = m.BoundsPx.X + (m.BoundsPx.Width - w) / 2;
        Native.SetWindowPos(_hwnd, Native.HWND_TOPMOST, x, m.BoundsPx.Y, w, h, Native.SWP_NOACTIVATE);
    }

    protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi)
    {
        base.OnDpiChanged(oldDpi, newDpi);
        Dispatcher.BeginInvoke(() => { Monitor = _monitors.Resolve(Monitor.DeviceName); Position(); });
    }

    void EvaluateFullscreen()
    {
        if (_foreground == null) return;
        SetHiddenByFullscreen(_settings().HideInFullscreen && _foreground.IsFullscreenOn(Monitor));
        double compact = IslandLayout.Compact(double.MaxValue).Width;
        bool tucked = _settings().TuckOverWindows
            && _foreground.IsUnderIsland(Monitor, (int)(compact / 2 * Monitor.DpiScale), (int)(TuckProbeHeight * Monitor.DpiScale));
        if (tucked != _tucked) { _tucked = tucked; Recompute(); }
    }

    void OnDrop(object sender, DragEventArgs e)
    {
        if (e.Data.GetData(DataFormats.FileDrop) is string[] files && files.Length > 0)
            FilesDropped?.Invoke(files);
    }

    void OnIslandPressed(object sender, MouseButtonEventArgs e)
    {
        if (_visual?.Mode is IslandMode.Expanded or IslandMode.Hidden) return;
        PreferPeekPage();
        _dwell.Enter();
        Recompute();
    }

    // ───────────────────────────── hover ─────────────────────────────

    void OnCursor(Point px)
    {
        if (_hwnd == IntPtr.Zero || _visual == null || _hiddenFs || _hiddenUser) return;
        var now = DateTimeOffset.Now;
        if (_force && now - _forceSince < ForceGrace) return;      // hotkey-opened panel: give the user a moment

        Native.GetWindowRect(_hwnd, out var wr);
        var dpi = VisualTreeHelper.GetDpi(this);
        var p = new Point((px.X - wr.Left) / dpi.DpiScaleX, (px.Y - wr.Top) / dpi.DpiScaleY);

        var zone = HoverZone();
        var nearZone = zone;
        nearZone.Inflate(IslandLayout.HoverMargin, IslandLayout.HoverMargin);
        bool near = nearZone.Contains(p) || (_bubbleKind != null && BubbleRect(IslandLayout.HoverMargin).Contains(p));
        bool wasHovering = _dwell.IsHovering;
        if (!_dwell.Update(zone.Contains(p), near, now)) return;

        if (!wasHovering) PreferPeekPage();
        else if (!_pinned) { _force = false; _requestedPage = null; }   // pinned (chat focus) keeps its page
        Recompute();
    }

    /// <summary>Hovering a peek opens that activity's page.</summary>
    void PreferPeekPage()
    {
        if (_visual?.Mode == IslandMode.Peek && _visual.Content is { } k && Feature(k)?.HasExpandedPage == true && IsOn(k))
            _requestedPage = k;
    }

    Rect HoverZone()
    {
        double w = Math.Max(0, _w.Value), h = Math.Max(0, _h.Value);
        // The sliver and the invisible «hidden» idle keep a pill-wide strip from the screen edge down past the shape.
        if (_visual is { Mode: IslandMode.Hidden or IslandMode.Idle } && h < 10)
            return new Rect(CenterX - IslandLayout.IdlePill.Width / 2, 0, IslandLayout.IdlePill.Width, _gap.Value + h + 10);
        // From the screen edge: the transparent gap above the shape still catches hover, as when the island touched the edge.
        return new Rect(CenterX - w / 2, 0, w, _gap.Value + h);
    }

    Rect BubbleRect(double inflate)
    {
        var r = new Rect(_bubbleX.Value - 18, _gap.Value, 36, 36);
        r.Inflate(inflate, inflate);
        return r;
    }

    // ───────────────────────────── state → targets ─────────────────────────────

    IIslandFeature? Feature(ActivityKind? kind) => kind == null ? null : _features.FirstOrDefault(f => f.Kind == kind);

    bool IsOn(ActivityKind kind) => _settings().Features.IsEnabled(kind);

    List<IIslandFeature> Pages() => _features.Where(f => f.HasExpandedPage && IsOn(f.Kind)).ToList();

    static double Chrome(int pageCount) => pageCount > 1 ? 12 + TabStripHeight + 10 + PagePadding : 16 + PagePadding;

    void Recompute() => Recompute(keepTune: false);

    void Recompute(bool keepTune)
    {
        var pages = Pages();
        ActivityKind? page = null;
        if (pages.Count > 0)
        {
            var want = _requestedPage ?? _hub.Primary ?? ActivityKind.Media;
            page = pages.Any(p => p.Kind == want) ? want
                 : pages.FirstOrDefault(p => p.Kind == _hub.Primary)?.Kind ?? pages[0].Kind;
        }
        // The welcome card stands alone: no tab strip (six tabs overflow the 560 DIP panel, and it is not a place to browse from).
        if (page == ActivityKind.Onboarding) pages = pages.Where(p => p.Kind == page).ToList();
        var input = new PresenterInput(
            _hub.Primary, _hub.Secondary, _hub.Peeks.Current,
            Hovering: _dwell.IsHovering && pages.Count > 0,
            Pinned: _pinned,
            ForceExpanded: _force && pages.Count > 0,
            RequestedPage: page,
            HiddenByFullscreen: _hiddenFs, HiddenByUser: _hiddenUser,
            IdleStyle: _settings().IdleStyle,
            CompactContentWidth: Feature(_hub.Primary)?.CompactContentWidth ?? 300,
            ExpandedPageHeight: (Feature(page)?.ExpandedPageHeight ?? 160) + Chrome(pages.Count),
            Tucked: _tucked);
        var visual = IslandPresenter.Compute(input);
        _reserve = PrivacyDotsLayout.Reserve(_mic, _cam, visual.Mode);
        Apply(PrivacyDotsLayout.Widen(visual, _reserve), pages, keepTune);
    }

    void Apply(IslandVisual v, List<IIslandFeature> pages, bool keepTune)
    {
        var prev = _visual;
        _visual = v;

        if (!keepTune)
        {
            bool expanding = v.Mode == IslandMode.Expanded && prev?.Mode != IslandMode.Expanded;
            bool collapsing = prev?.Mode == IslandMode.Expanded && v.Mode != IslandMode.Expanded || v.Mode == IslandMode.Hidden;
            var (response, damping) = expanding ? (0.38, 0.72) : collapsing ? (0.34, 0.86) : (0.42, 0.78);
            foreach (var s in new[] { _w, _h, _r, _bubbleX }) s.Retune(response, IslandMotion.Reduced ? 1 : damping);
        }
        _w.Target = v.Size.Width;
        _h.Target = v.Size.Height;
        _r.Target = v.Size.BottomRadius;
        _shadow.Target = v.Mode == IslandMode.Expanded ? 1 : 0;
        _gap.Target = _tucked && v.Mode == IslandMode.Idle ? 0 : TopGap;   // tucked sliver hugs the edge, clear of browser tabs
        if (prev == null && !keepTune) { _w.Snap(v.Size.Width); _h.Snap(v.Size.Height); _r.Snap(v.Size.BottomRadius); _gap.Snap(_gap.Target); }

        UpdateBubble(v);
        UpdateContent(v, pages, snap: prev == null && !keepTune);

        if (!IsVisible && _hwnd != IntPtr.Zero && !(v.Mode == IslandMode.Hidden && (_hiddenFs || _hiddenUser)))
        {
            Show();
            _foreground?.ReassertTopmost();
        }
        SpringDriver.Run(_frame);
    }

    void UpdateBubble(IslandVisual v)
    {
        double right = CenterX + v.Size.Width / 2;
        if (v.Bubble is { } kind)
        {
            if (_bubbleKind != kind)
            {
                if (_bubbleScale.Value < 0.05)
                {
                    // split off the island's right side like a droplet
                    _bubbleX.Snap(CenterX + Math.Max(_w.Value, 36) / 2 - 18);
                    _bubbleScale.Snap(0.3);
                }
                _bubbleIcon.Child = Safe(() => Feature(kind)?.CreateBubbleIcon(), "bubble icon") ?? Glyph("", 15);
                _bubbleKind = kind;
            }
            _bubbleX.Target = right + IslandLayout.BubbleGap + 18;
            _bubbleScale.Target = 1;
            _bubble.Visibility = Visibility.Visible;
        }
        else
        {
            _bubbleKind = null;
            _bubbleX.Target = Math.Max(CenterX, right - 18);   // merge back into the island
            _bubbleScale.Target = 0;
        }
    }

    // ───────────────────────────── frames ─────────────────────────────

    bool OnFrame(double dt)
    {
        bool moving = false;
        moving |= _w.Step(dt);
        moving |= _h.Step(dt);
        moving |= _r.Step(dt);
        moving |= _bubbleX.Step(dt);
        moving |= _bubbleScale.Step(dt);
        moving |= _shadow.Step(dt);
        moving |= _gap.Step(dt);
        moving |= _alert.Step(dt);
        _alertScale.ScaleX = _alertScale.ScaleY = _alert.Value;
        ApplyShape();

        if (_pending != null && Progress() >= SwapAt) SwapContent();

        if (!moving && _pending == null && _visual?.Mode == IslandMode.Hidden && (_hiddenFs || _hiddenUser) && IsVisible)
            Hide();                                   // nothing left to draw: get out of the way of fullscreen apps
        return moving || _pending != null;
    }

    double Progress()
    {
        double dw = Math.Abs(_swapFrom.W - _w.Target), dh = Math.Abs(_swapFrom.H - _h.Target);
        if (dw < 1 && dh < 1) return 1;
        return dh >= dw ? 1 - Math.Abs(_h.Value - _h.Target) / dh
                        : 1 - Math.Abs(_w.Value - _w.Target) / dw;
    }

    void ApplyShape()
    {
        double w = Math.Max(0, _w.Value);
        var geometry = IslandShapeGeometry.Build(new IslandSize(w, _h.Value, _r.Value), CenterX);
        _shape.Data = geometry;
        _content.Clip = geometry;
        PlaceAtGap();
        _alertScale.CenterY = _gap.Value + Math.Max(0, _h.Value) / 2;   // the alert shake scales from the shape's center

        double shadow = _shadow.Value;
        if (_alerting) _shape.Effect = _alertFx;
        else if (shadow > 0.01) { _shape.Effect ??= _shadowFx; _shadowFx.Opacity = 0.35 * Math.Min(shadow, 1); }
        else _shape.Effect = null;

        if (_current is { TracksWidth: true } c)
        {
            double cw = Math.Max(0, w - 2 * _reserve);
            c.Root.Width = cw;
            Canvas.SetLeft(c.Root, CenterX - cw / 2);
        }

        double scale = Math.Max(0, _bubbleScale.Value);
        _bubbleTransform.ScaleX = _bubbleTransform.ScaleY = scale;
        _bubbleIcon.Opacity = Math.Clamp((scale - 0.6) / 0.4, 0, 1);
        Canvas.SetLeft(_bubble, _bubbleX.Value - 18);
        if (scale < 0.02 && _bubbleScale.Target == 0) _bubble.Visibility = Visibility.Collapsed;

        PlaceDots();
    }

    void PlaceDots()
    {
        double h = Math.Max(0, _h.Value);
        _dots.Visibility = _dotsWanted && h > 12 ? Visibility.Visible : Visibility.Collapsed;
        if (_dots.Visibility != Visibility.Visible) return;
        _dots.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var box = PrivacyDotsLayout.Dots(new IslandSize(Math.Max(0, _w.Value), h, 0), CenterX, _mic, _cam, _reserve);
        Canvas.SetLeft(_dots, box.Left);
        Canvas.SetTop(_dots, _gap.Value + box.Top);
    }

    void PlaceAtGap()
    {
        double gap = _gap.Value;
        Canvas.SetTop(_shape, gap);
        Canvas.SetTop(_content, gap);
        Canvas.SetTop(_bubble, gap);
        Canvas.SetTop(_dots, gap);                    // PlaceDots refines it when the dots show
    }

    // ───────────────────────────── content ─────────────────────────────

    sealed class Layer
    {
        public required string Key;
        public required Border Root;
        public PeekRequest? Peek;
        public bool TracksWidth;
    }

    sealed record Pending(string Key, IslandVisual Visual, List<IIslandFeature> Pages);

    string KeyFor(IslandVisual v) => v.Mode switch
    {
        IslandMode.Compact => "c:" + v.Content,
        IslandMode.Peek => "p:" + v.Content + ":" + _hub.Peeks.Current?.CoalesceKey,
        IslandMode.Expanded => "e:" + v.Content,
        _ => "",
    };

    void UpdateContent(IslandVisual v, List<IIslandFeature> pages, bool snap)
    {
        var key = KeyFor(v);
        if (key == (_current?.Key ?? ""))
        {
            _pending = null;                                   // came back before the swap: keep what's shown
            if (_current != null)
            {
                _current.Root.Height = v.Size.Height;          // feature size changed (RequestLayout): same layer, new size
                if (!_current.TracksWidth)
                {
                    double cw = v.Size.Width - 2 * _reserve;
                    _current.Root.Width = cw;
                    Canvas.SetLeft(_current.Root, CenterX - cw / 2);
                }
            }
            var peek = _hub.Peeks.Current;
            if (_current != null && v.Mode == IslandMode.Peek && peek != null && !ReferenceEquals(peek, _current.Peek))
            {
                _current.Peek = peek;                          // same key re-peeked: new payload, no transition
                var inner = Safe(() => Feature(peek.Kind)?.CreatePeek(peek), "peek");
                _current.Root.Child = new Border { Padding = new Thickness(18, 10, 18, 10), Child = inner };   // as in Build
            }
            return;
        }
        if (_pending?.Key == key)
        {
            _pending = _pending with { Visual = v, Pages = pages };   // re-layout mid-transition: build at the latest size
            return;
        }
        _pending = new Pending(key, v, pages);
        _swapFrom = (_w.Value, _h.Value);
        if (snap) SwapContent(animate: false);
    }

    void SwapContent() => SwapContent(animate: true);

    void SwapContent(bool animate)
    {
        var p = _pending!;
        _pending = null;
        if (_current != null)
        {
            var old = _current;
            if (animate) AnimateOut(old); else _content.Children.Remove(old.Root);
        }
        _current = Build(p);
        if (_current == null) return;
        _content.Children.Add(_current.Root);
        if (animate) AnimateIn(_current);
    }

    Layer? Build(Pending p)
    {
        var v = p.Visual;
        if (v.Content is not { } kind || p.Key.Length == 0) return null;
        var f = Feature(kind);
        FrameworkElement? child;
        double width = v.Size.Width - 2 * _reserve, height = v.Size.Height;
        PeekRequest? peek = null;
        bool tracks = false;
        switch (v.Mode)
        {
            case IslandMode.Compact:
                child = BuildCompact(f);
                tracks = true;
                break;
            case IslandMode.Peek:
                peek = _hub.Peeks.Current;
                child = peek == null ? null : Safe(() => f?.CreatePeek(peek), "peek");
                if (child != null) child = new Border { Padding = new Thickness(18, 10, 18, 10), Child = child };
                break;
            case IslandMode.Expanded:
                child = BuildExpanded(kind, f, p.Pages);
                break;
            default:
                return null;
        }
        var root = new Border
        {
            Width = width, Height = height, Child = child,
            RenderTransformOrigin = new Point(0.5, 0),
            RenderTransform = new ScaleTransform(1, 1),
        };
        Canvas.SetLeft(root, CenterX - width / 2);
        Canvas.SetTop(root, 0);
        return new Layer { Key = p.Key, Root = root, Peek = peek, TracksWidth = tracks };
    }

    FrameworkElement BuildCompact(IIslandFeature? f)
    {
        var grid = new Grid { Margin = new Thickness(CompactPadding, 0, CompactPadding, 0), Height = IslandLayout.Compact(0).Height, VerticalAlignment = VerticalAlignment.Top };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        if (f == null) return grid;
        var left = Safe(f.CreateCompactLeft, "compact left");
        var right = Safe(f.CreateCompactRight, "compact right");
        if (left != null) { left.VerticalAlignment = VerticalAlignment.Center; grid.Children.Add(left); }
        if (right != null) { right.VerticalAlignment = VerticalAlignment.Center; Grid.SetColumn(right, 2); grid.Children.Add(right); }
        return grid;
    }

    FrameworkElement BuildExpanded(ActivityKind kind, IIslandFeature? f, List<IIslandFeature> pages)
    {
        var dock = new DockPanel
        {
            LastChildFill = true,
            Margin = new Thickness(PagePadding, pages.Count > 1 ? 12 : 16, PagePadding, PagePadding),
        };
        if (pages.Count > 1)
        {
            var tabs = BuildTabs(pages, kind);
            DockPanel.SetDock(tabs, Dock.Top);
            dock.Children.Add(tabs);
        }
        var page = (f?.HasExpandedPage == true ? Safe(f.CreateExpandedPage, "expanded page") : null)
                   ?? new TextBlock { Text = "Здесь пока пусто", Style = TextStyle("CaptionText"), HorizontalAlignment = HorizontalAlignment.Center };
        page.VerticalAlignment = VerticalAlignment.Top;
        dock.Children.Add(page);
        return dock;
    }

    FrameworkElement BuildTabs(List<IIslandFeature> pages, ActivityKind selected)
    {
        var strip = new StackPanel { Orientation = Orientation.Horizontal, Height = TabStripHeight, Margin = new Thickness(0, 0, 0, 10) };
        foreach (var p in pages)
        {
            bool on = p.Kind == selected;
            var fg = on ? Brush("TextPrimaryBrush") : Brush("TextSecondaryBrush");
            var tab = new Border
            {
                CornerRadius = new CornerRadius(TabStripHeight / 2),
                Padding = new Thickness(11, 0, 13, 0),
                Margin = new Thickness(0, 0, 4, 0),
                Background = on ? Brush("ButtonFillBrush") : Brushes.Transparent,
                Cursor = Cursors.Hand,
                Child = new StackPanel
                {
                    Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center,
                    Children =
                    {
                        (UIElement?)IslandIcons.Create(p.Glyph, 15, fg, new Thickness(0, 0, 6, 0)) ?? new TextBlock { Text = p.Glyph, FontFamily = Font("IconFont"), FontSize = 13, Foreground = fg, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 1, 6, 0) },
                        new TextBlock { Text = p.Title, Style = TextStyle("CompactText"), Foreground = fg },
                    },
                },
            };
            var kind = p.Kind;
            if (!on)
            {
                tab.MouseEnter += (_, _) => tab.Background = new SolidColorBrush(Color.FromArgb(0x29, 0x76, 0x76, 0x80));
                tab.MouseLeave += (_, _) => tab.Background = Brushes.Transparent;
                tab.MouseLeftButtonUp += (_, _) => { _requestedPage = kind; Recompute(); };
            }
            _ = new PressScale(tab);
            strip.Children.Add(tab);
        }
        return strip;
    }

    // Old content: 120 ms opacity 1→0, blur 0→6, scale 1→0.96. New: 220 ms 0→1, 8→0, 0.92→1 after 60 ms.
    void AnimateOut(Layer layer)
    {
        var root = layer.Root;
        var blur = root.Effect as BlurEffect ?? new BlurEffect { Radius = 0, KernelType = KernelType.Gaussian };
        root.Effect = blur;
        root.IsHitTestVisible = false;
        var d = TimeSpan.FromMilliseconds(120);
        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
        var fade = new DoubleAnimation { To = 0, Duration = d, EasingFunction = ease };
        fade.Completed += (_, _) => _content.Children.Remove(root);
        root.BeginAnimation(OpacityProperty, fade);
        blur.BeginAnimation(BlurEffect.RadiusProperty, new DoubleAnimation { To = 6, Duration = d, EasingFunction = ease });
        var st = (ScaleTransform)root.RenderTransform;
        st.BeginAnimation(ScaleTransform.ScaleXProperty, new DoubleAnimation { To = 0.96, Duration = d, EasingFunction = ease });
        st.BeginAnimation(ScaleTransform.ScaleYProperty, new DoubleAnimation { To = 0.96, Duration = d, EasingFunction = ease });
    }

    void AnimateIn(Layer layer)
    {
        var root = layer.Root;
        var blur = new BlurEffect { Radius = 8, KernelType = KernelType.Gaussian };
        root.Effect = blur;
        root.Opacity = 0;
        var d = TimeSpan.FromMilliseconds(220);
        var delay = TimeSpan.FromMilliseconds(60);
        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
        var st = (ScaleTransform)root.RenderTransform;
        st.ScaleX = st.ScaleY = 0.92;
        var fade = new DoubleAnimation(0, 1, d) { BeginTime = delay, EasingFunction = ease };
        fade.Completed += (_, _) =>
        {
            if (!ReferenceEquals(_current, layer)) return;      // already leaving again
            root.BeginAnimation(OpacityProperty, null); root.Opacity = 1;
            st.BeginAnimation(ScaleTransform.ScaleXProperty, null);
            st.BeginAnimation(ScaleTransform.ScaleYProperty, null);
            st.ScaleX = st.ScaleY = 1;
            root.Effect = null;                                   // crisp text again, no effect cost at rest
        };
        root.BeginAnimation(OpacityProperty, fade);
        blur.BeginAnimation(BlurEffect.RadiusProperty, new DoubleAnimation(8, 0, d) { BeginTime = delay, EasingFunction = ease });
        st.BeginAnimation(ScaleTransform.ScaleXProperty, new DoubleAnimation(0.92, 1, d) { BeginTime = delay, EasingFunction = ease });
        st.BeginAnimation(ScaleTransform.ScaleYProperty, new DoubleAnimation(0.92, 1, d) { BeginTime = delay, EasingFunction = ease });
    }

    // ───────────────────────────── helpers ─────────────────────────────

    static T? Safe<T>(Func<T?> create, string what) where T : class
    {
        try { return create(); }
        catch (Exception ex) { Log.Error(ex, "feature " + what); return null; }
    }

    static Brush Brush(string key) => (Brush)Application.Current.FindResource(key);
    static FontFamily Font(string key) => (FontFamily)Application.Current.FindResource(key);
    static Style TextStyle(string key) => (Style)Application.Current.FindResource(key);

    static TextBlock Glyph(string glyph, double size) =>
        new() { Text = glyph, FontFamily = Font("IconFont"), FontSize = size, Foreground = Brushes.White };

    static Ellipse Dot(string brush) => new()
    {
        Width = 6, Height = 6, Margin = new Thickness(2, 0, 2, 0), Fill = Brush(brush), Visibility = Visibility.Collapsed,
    };
}
