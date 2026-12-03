using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Demo;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Demo;

/// <summary>
/// The demo tour on the real features and the real IslandWindow: the window is never shown (no HWND, nothing on screen,
/// no input); springs are stepped by hand and the layout is rendered with RenderTargetBitmap. With DI_SHOT_DIR set,
/// every step also writes a PNG for a visual check.
/// </summary>
public sealed class DemoTourTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tour-" + Guid.NewGuid().ToString("N"));

    public DemoTourTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    static readonly string[] Contract =
    [
        "idle", "sliver", "media", "media-peek", "media-expanded", "agents", "permission", "done", "chat", "timer",
        "timer-done", "shelf", "volume", "battery", "download", "layout", "privacy", "bubble", "onboarding",
    ];

    [Fact]
    public void Tour_walks_every_scenario_of_the_contract_three_seconds_each()
    {
        Assert.Equal(Contract, DemoScenarios.TourSteps);
        Assert.Equal(TimeSpan.FromSeconds(3), DemoScenarios.TourStep);
        Assert.All(DemoScenarios.TourSteps, s => Assert.Contains(s, DemoScenarios.All));
    }

    [Fact]
    public void Idle_sliver_and_bubble_run_on_the_real_features_not_on_the_placeholder()
    {
        foreach (var s in new[] { "idle", "sliver", "bubble", "tour" }) Assert.False(DemoScenarios.IsShellScenario(s), s);
        Assert.Equal(["media", "agents-compact"], DemoScenarios.ScenariosFor("bubble"));
    }

    sealed class Env
    {
        public required FeatureContext Ctx;
        public required IslandWindow Window;
        public required IReadOnlyList<IIslandFeature> Features;
        public required Func<double, bool> Frame;
        public readonly HashSet<FrameworkElement> Loaded = [];
    }

    Env Create()
    {
        var args = AppArgs.Parse(["--demo", "tour", "--data-dir", Path.Combine(_dir, "data"),
                                  "--claude-settings", Path.Combine(_dir, "c", "settings.json"), "--codex-home", Path.Combine(_dir, "x")]);
        var paths = new AppPaths(args.DataDir, args.ClaudeSettings, args.CodexHome);
        paths.EnsureCreated();
        var store = new SettingsStore(paths.SettingsFile);
        var settings = store.Load();
        DemoScenarios.PrepareSettings("tour", settings);
        var hub = new ActivityHub();
        var ctx = new FeatureContext(hub, paths, store, settings, Dispatcher.CurrentDispatcher, true, args);
        var manager = new FeatureManager(ctx);
        var window = new IslandWindow(hub, manager.Features, ctx.Settings);
        ctx.Island = window;
        var frame = (Func<double, bool>)typeof(IslandWindow).GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
            .CreateDelegate(typeof(Func<double, bool>), window);
        window.RequestLayout();
        return new Env { Ctx = ctx, Window = window, Features = manager.Features, Frame = frame };
    }

    /// <summary>Real time: timers tick, animations run, springs are stepped at 60 Hz.</summary>
    static void Settle(Env e, double seconds)
    {
        var end = DateTime.UtcNow.AddSeconds(seconds);
        while (DateTime.UtcNow < end)
        {
            var f = new DispatcherFrame();
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, () => f.Continue = false);
            Dispatcher.PushFrame(f);
            e.Frame(1.0 / 60);
            Layout(e.Window, e.Loaded);
            Thread.Sleep(16);
        }
    }

    /// <summary>
    /// The window is never shown, so WPF runs no layout pass and raises no Loaded. Do both by hand (in-process, no input):
    /// pages that wire themselves up in Loaded (chat, the done check mark…) then look as they do on screen.
    /// </summary>
    static void Layout(IslandWindow w, HashSet<FrameworkElement> loaded)
    {
        var root = Root(w);
        root.Measure(new Size(root.Width, root.Height));
        root.Arrange(new Rect(0, 0, root.Width, root.Height));
        root.UpdateLayout();
        foreach (var fe in Descendants(root).OfType<FrameworkElement>().ToList())
            if (!fe.IsLoaded && loaded.Add(fe)) fe.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent, fe));
        root.UpdateLayout();
    }

    static IEnumerable<DependencyObject> Descendants(DependencyObject o)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(o); i++)
        {
            var c = VisualTreeHelper.GetChild(o, i);
            yield return c;
            foreach (var d in Descendants(c)) yield return d;
        }
    }

    static Canvas Root(IslandWindow w) => (Canvas)w.Content;

    static double Spring(IslandWindow w, string field) =>
        ((Spring)typeof(IslandWindow).GetField(field, BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(w)!).Value;

    static BitmapSource Render(IslandWindow w)
    {
        var root = Root(w);
        root.Measure(new Size(root.Width, root.Height));
        root.Arrange(new Rect(0, 0, root.Width, root.Height));
        root.UpdateLayout();
        const double scale = 2, shown = 640;
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x5B, 0x6B, 0x8C)), null, new Rect(0, 0, root.Width, root.Height));
        }
        var rtb = new RenderTargetBitmap((int)(root.Width * scale), (int)(root.Height * scale), 96 * scale, 96 * scale, PixelFormats.Pbgra32);
        rtb.Render(visual);
        rtb.Render(root);
        return new CroppedBitmap(rtb, new Int32Rect((int)((root.Width - shown) / 2 * scale), 0, (int)(shown * scale), (int)(root.Height * scale)));
    }

    static void Save(IslandWindow w, string name)
    {
        var dir = Environment.GetEnvironmentVariable("DI_SHOT_DIR");
        if (string.IsNullOrEmpty(dir)) return;
        Directory.CreateDirectory(dir);
        var enc = new PngBitmapEncoder();
        enc.Frames.Add(BitmapFrame.Create(Render(w)));
        using var fs = File.Create(Path.Combine(dir, name + ".png"));
        enc.Save(fs);
    }

    static void Sta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() =>
        {
            try
            {
                if (Application.Current == null) new App().InitializeComponent();
                body();
            }
            catch (Exception ex) { error = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) throw new Xunit.Sdk.XunitException(error.ToString());
    }

    [Fact]
    public void Every_tour_step_shows_what_it_names_and_leaves_nothing_behind_for_the_next()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                var seen = new Dictionary<string, IslandVisual>();
                foreach (var step in DemoScenarios.TourSteps)
                {
                    DemoScenarios.TourTo(step, e.Ctx, e.Features);
                    Settle(e, step is "timer-done" or "media-peek" ? 2.4 : 1.6);
                    seen[step] = e.Window.Visual!;
                    Save(e.Window, step);
                }
                Assert.Equal(IslandMode.Idle, seen["idle"].Mode);
                Assert.Equal(IslandLayout.IdlePill.Width, seen["idle"].Size.Width);
                Assert.Equal(IslandMode.Idle, seen["sliver"].Mode);
                Assert.Equal(IslandLayout.IdleSliver, seen["sliver"].Size);
                Assert.Equal(IslandMode.Compact, seen["media"].Mode);
                Assert.Equal(ActivityKind.Media, seen["media"].Content);
                Assert.Equal(IslandMode.Peek, seen["media-peek"].Mode);
                Assert.Equal((IslandMode.Expanded, ActivityKind.Media), (seen["media-expanded"].Mode, seen["media-expanded"].Content));
                Assert.Equal((IslandMode.Expanded, ActivityKind.Agents), (seen["agents"].Mode, seen["agents"].Content));
                Assert.Equal(IslandMode.Peek, seen["permission"].Mode);
                Assert.Equal(ActivityKind.Agents, seen["permission"].Content);
                Assert.Equal((IslandMode.Expanded, ActivityKind.Chat), (seen["chat"].Mode, seen["chat"].Content));
                Assert.Equal((IslandMode.Compact, ActivityKind.Timer), (seen["timer"].Mode, seen["timer"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Timer), (seen["timer-done"].Mode, seen["timer-done"].Content));
                Assert.Equal((IslandMode.Expanded, ActivityKind.Shelf), (seen["shelf"].Mode, seen["shelf"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Volume), (seen["volume"].Mode, seen["volume"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Battery), (seen["battery"].Mode, seen["battery"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Downloads), (seen["download"].Mode, seen["download"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Keyboard), (seen["layout"].Mode, seen["layout"].Content));
                Assert.Equal((IslandMode.Peek, ActivityKind.Privacy), (seen["privacy"].Mode, seen["privacy"].Content));
                Assert.Equal(IslandMode.Compact, seen["bubble"].Mode);
                Assert.NotNull(seen["bubble"].Bubble);
                Assert.Equal((IslandMode.Expanded, ActivityKind.Onboarding), (seen["onboarding"].Mode, seen["onboarding"].Content));
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void Clicking_the_bubble_opens_the_page_of_its_activity()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                DemoScenarios.TourTo("bubble", e.Ctx, e.Features);
                Settle(e, 1.2);
                var bubbleKind = e.Window.Visual!.Bubble;
                Assert.NotNull(bubbleKind);
                Assert.Equal(IslandMode.Compact, e.Window.Visual!.Mode);
                Save(e.Window, "bubble-compact");

                // the round bubble sits right of the figure with a 6 DIP gap
                var bubble = Root(e.Window).Children.OfType<Grid>().Single(g => g.Width == 36 && g.Height == 36);
                double figureRight = 380 + Spring(e.Window, "_w") / 2;
                Assert.Equal(figureRight + IslandLayout.BubbleGap, Canvas.GetLeft(bubble), 0.6);

                // the click handler, called from code (no input is synthesized)
                bubble.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
                Settle(e, 1.4);
                Assert.Equal((IslandMode.Expanded, bubbleKind), (e.Window.Visual!.Mode, e.Window.Visual!.Content));
                Save(e.Window, "bubble-clicked");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void A_burst_of_peeks_moves_the_figure_smoothly_one_peek_at_a_time()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                e.Ctx.Hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                Settle(e, 0.8);
                var shown = new List<string>();
                e.Ctx.Hub.PeekChanged += () => { if (e.Ctx.Hub.Peeks.Current is { } c) shown.Add(c.CoalesceKey); };
                for (int i = 0; i < 4; i++)
                {
                    e.Ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Volume, "volume", TimeSpan.FromSeconds(1.5), false, 80, null));
                    e.Ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Keyboard, "keyboard", TimeSpan.FromSeconds(1.2), false, 30, null));
                }
                double prevW = Spring(e.Window, "_w"), prevH = Spring(e.Window, "_h"), maxStep = 0;
                var end = DateTime.UtcNow.AddSeconds(5);
                while (DateTime.UtcNow < end)
                {
                    Settle(e, 0.016);
                    double w = Spring(e.Window, "_w"), h = Spring(e.Window, "_h");
                    maxStep = Math.Max(maxStep, Math.Max(Math.Abs(w - prevW), Math.Abs(h - prevH)));
                    prevW = w; prevH = h;
                }
                Assert.Equal(["volume", "keyboard"], shown.Distinct().ToArray());     // same key twice → coalesced, shown once each
                Assert.True(maxStep < 40, "figure teleported by " + maxStep + " DIP in one frame");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void The_finished_timer_shakes_and_glows_the_figure_itself_then_calms_down()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                e.Ctx.Hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                Settle(e, 0.8);
                var scale = (ScaleTransform)Root(e.Window).RenderTransform;
                var shape = (System.Windows.Shapes.Path)Root(e.Window).Children[0];
                double maxScale = 1, maxGlow = 0;
                e.Window.Alert(Color.FromRgb(0xFF, 0x9F, 0x0A));
                var end = DateTime.UtcNow.AddSeconds(2.2);
                while (DateTime.UtcNow < end)
                {
                    Settle(e, 0.016);
                    maxScale = Math.Max(maxScale, scale.ScaleX);
                    if (shape.Effect is System.Windows.Media.Effects.DropShadowEffect fx && fx.Color == Color.FromRgb(0xFF, 0x9F, 0x0A))
                        maxGlow = Math.Max(maxGlow, fx.Opacity);
                }
                Assert.True(maxScale > 1.03 && maxScale <= 1.041, "figure swelled to " + maxScale);   // 1 → 1.04, spec «Движение»
                Assert.True(maxGlow > 0.5, "orange glow on the shape reached " + maxGlow);
                Assert.Equal(1.0, scale.ScaleX, 3);                                                   // calm again
                Assert.Null(shape.Effect);
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void An_empty_chat_fills_the_smallest_panel_exactly_with_no_dead_space()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                var chat = e.Features.Single(f => f.Kind == ActivityKind.Chat);
                double chrome = 12 + IslandWindow.TabStripHeight + 10 + IslandWindow.PagePadding;      // tab strip + paddings
                Assert.Equal(IslandLayout.Expanded(0).Height, chat.ExpandedPageHeight + chrome);        // 200: the page is the panel
                e.Window.ExpandTo(ActivityKind.Chat);
                Settle(e, 1.4);
                Assert.Equal(200, e.Window.Visual!.Size.Height);
                Save(e.Window, "chat-empty");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void The_empty_agents_page_tells_about_codex_too()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                e.Window.ExpandTo(ActivityKind.Agents);
                Settle(e, 1.4);
                var texts = Descendants(Root(e.Window)).OfType<TextBlock>().Where(t => t.IsVisible || true).Select(t => t.Text).ToList();
                Assert.Contains(texts, s => s.Contains("Codex") && s.Contains("Claude Code"));
                Save(e.Window, "agents-empty");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void Slim_scrollbar_style_has_a_working_template_in_the_given_color()
    {
        Sta(() =>
        {
            var style = DynamicIsland.UI.Controls.SlimScrollBar.Style(Color.FromArgb(0x99, 0xEB, 0xEB, 0xF5));
            var bar = new System.Windows.Controls.Primitives.ScrollBar { Style = style, Height = 100, Maximum = 10, ViewportSize = 5 };
            bar.ApplyTemplate();
            bar.Measure(new Size(10, 100));
            bar.Arrange(new Rect(0, 0, 10, 100));
            bar.UpdateLayout();
            var track = Assert.IsType<System.Windows.Controls.Primitives.Track>(bar.Template.FindName("PART_Track", bar));
            track.Thumb.ApplyTemplate();
            var brush = (SolidColorBrush)Descendants(track.Thumb).OfType<Border>().Single().Background;
            Assert.Equal(Color.FromArgb(0x4C, 0xEB, 0xEB, 0xF5), brush.Color);   // half of the secondary-text alpha, light on dark
            if (Environment.GetEnvironmentVariable("DI_SHOT_DIR") is { Length: > 0 } dir)
            {
                var sv = new ScrollViewer { Width = 220, Height = 140, Background = new SolidColorBrush(Color.FromRgb(0x1C, 0x1C, 0x1E)), VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
                sv.Resources[typeof(System.Windows.Controls.Primitives.ScrollBar)] = style;
                sv.Content = new Border { Height = 500, Margin = new Thickness(0, 0, 14, 0), Background = new SolidColorBrush(Color.FromRgb(0x2C, 0x2C, 0x2E)) };
                sv.Measure(new Size(220, 140)); sv.Arrange(new Rect(0, 0, 220, 140)); sv.UpdateLayout();
                var rtb = new RenderTargetBitmap(440, 280, 192, 192, PixelFormats.Pbgra32);
                rtb.Render(sv);
                var enc = new PngBitmapEncoder(); enc.Frames.Add(BitmapFrame.Create(rtb));
                Directory.CreateDirectory(dir);
                using var fs = File.Create(Path.Combine(dir, "scrollbar-dark.png")); enc.Save(fs);
            }
            Assert.Equal(10.0, (double)style.Setters.OfType<Setter>().First(s => s.Property == FrameworkElement.WidthProperty).Value);
        });
    }

    [Fact]
    public void The_welcome_card_can_be_put_into_a_new_panel_while_the_old_one_still_holds_it()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                var card = e.Features.Single(f => f.Kind == ActivityKind.Onboarding);
                var first = new DockPanel();
                first.Children.Add(card.CreateExpandedPage()!);         // what IslandWindow.BuildExpanded does on every expand
                var second = new DockPanel();
                second.Children.Add(card.CreateExpandedPage()!);        // used to throw: still a logical child of the first panel
                Assert.Single(second.Children);
                Assert.Empty(first.Children);
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void A_timer_that_finishes_shakes_the_island_figure()
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                var scale = (ScaleTransform)Root(e.Window).RenderTransform;
                DemoScenarios.TourTo("timer-done", e.Ctx, e.Features);
                double max = 1;
                var end = DateTime.UtcNow.AddSeconds(1.8);
                while (DateTime.UtcNow < end) { Settle(e, 0.016); max = Math.Max(max, scale.ScaleX); }
                Assert.True(max > 1.03, "the figure never swelled, max scale " + max);
            }
            finally { e.Window.Close(); }
        });
    }
}
