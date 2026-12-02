using System.Reflection;
using System.Runtime.ExceptionServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.UI;

namespace DynamicIsland.Tests;

public sealed class IslandWindowLayoutTests
{
    [Fact]
    public void RequestLayout_resizes_the_shape_and_the_content_already_shown()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();   // theme resources
            var feature = new PageFeature();
            var settings = new AppSettings();
            var window = new IslandWindow(new ActivityHub(), [feature], () => settings);
            try
            {
                window.ExpandTo(ActivityKind.Agents);
                double before = window.Visual!.Size.Height;
                Assert.Equal(before, ContentHeight(window));

                feature.PageHeight += 100;                      // e.g. the agents list got two more rows
                window.RequestLayout();

                Assert.Equal(before + 100, window.Visual!.Size.Height);
                Assert.Equal(before + 100, ContentHeight(window));   // same "e:Agents" layer, new size
            }
            finally { window.Close(); }
        });
    }

    [Fact]
    public void RequestLayout_during_a_transition_reaches_the_layer_built_at_the_swap()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var feature = new PageFeature();
            var settings = new AppSettings();
            var window = new IslandWindow(new ActivityHub(), [feature], () => settings);
            try
            {
                window.RequestLayout();                         // first layout: idle pill, snapped
                window.ExpandTo(ActivityKind.Agents);           // transition starts, swap pending
                feature.PageHeight += 100;                      // agent finished mid-expand: one more row
                window.RequestLayout();

                // drive frames as CompositionTarget.Rendering would, until the content swap happens
                var frame = (Func<double, bool>)typeof(IslandWindow)
                    .GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
                    .CreateDelegate(typeof(Func<double, bool>), window);
                for (int i = 0; i < 600 && ContentLayers(window) == 0; i++) frame(1.0 / 60);

                Assert.Equal(1, ContentLayers(window));
                Assert.Equal(window.Visual!.Size.Height, ContentHeight(window));
            }
            finally { window.Close(); }
        });
    }

    [Fact]
    public void Everything_drawn_floats_TopGap_below_the_window_top()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var window = new IslandWindow(new ActivityHub(), [new PageFeature()], () => settings);
            try
            {
                window.ExpandTo(ActivityKind.Agents);
                var root = (Canvas)window.Content;
                Assert.Equal(IslandLayout.WindowSize.h, window.Height);
                Assert.Equal(460 + 8, window.Height);              // taller by the gap: shadow and glow fit
                foreach (UIElement child in root.Children)         // shape, content, bubble, privacy dots
                    Assert.True(Canvas.GetTop(child) >= 8, $"{child.GetType().Name} at {Canvas.GetTop(child)}");
                Assert.Equal(8, Canvas.GetTop(root.Children[0]));  // the shape
                Assert.Equal(8, Canvas.GetTop(root.Children[1]));  // the clipped content canvas
            }
            finally { window.Close(); }
        });
    }

    [Fact]
    public void Hover_zone_reaches_the_screen_edge_over_the_gap_in_every_state()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var window = new IslandWindow(new ActivityHub(), [new PageFeature()], () => settings);
            try
            {
                var zoneOf = typeof(IslandWindow).GetMethod("HoverZone", BindingFlags.Instance | BindingFlags.NonPublic)!;
                window.RequestLayout();                                   // idle pill, snapped
                var idle = (Rect)zoneOf.Invoke(window, null)!;
                Assert.Equal(new Rect(380 - 90, 0, 180, 8 + 30), idle);   // mouse at y = 0 over the pill hovers it

                window.ExpandTo(ActivityKind.Agents);
                var frame = (Func<double, bool>)typeof(IslandWindow)
                    .GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
                    .CreateDelegate(typeof(Func<double, bool>), window);
                for (int i = 0; i < 600 && frame(1.0 / 60); i++) { }
                var size = window.Visual!.Size;
                var expanded = (Rect)zoneOf.Invoke(window, null)!;
                Assert.Equal(0, expanded.Top);
                Assert.Equal(8 + size.Height, expanded.Bottom, 1);
                Assert.Equal(size.Width, expanded.Width, 1);
            }
            finally { window.Close(); }
        });
    }

    [Theory]
    [InlineData(IdleStyle.Sliver, 5)]
    [InlineData(IdleStyle.Hidden, 0)]
    public void Sliver_and_hidden_idle_hover_strip_runs_from_the_screen_edge_past_the_shape(IdleStyle style, double h)
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings { IdleStyle = style };
            var window = new IslandWindow(new ActivityHub(), [new PageFeature()], () => settings);
            try
            {
                window.RequestLayout();
                Assert.Equal(new Rect(380 - 90, 0, 180, 8 + h + 10), Zone(window));
            }
            finally { window.Close(); }
        });
    }

    [Fact]
    public void Tuck_probe_covers_the_gap_and_the_compact_height()
    {
        Assert.Equal(8 + 36, IslandWindow.TuckProbeHeight);
    }

    [Fact]
    public void Tucked_sliver_touches_the_screen_edge_and_untucking_springs_back_below_it()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var window = new IslandWindow(new ActivityHub(), [new PageFeature()], () => settings);
            try
            {
                var root = (Canvas)window.Content;
                var tucked = typeof(IslandWindow).GetField("_tucked", BindingFlags.Instance | BindingFlags.NonPublic)!;
                window.RequestLayout();                       // idle pill, 8 DIP below the edge
                tucked.SetValue(window, true);                // a maximized window reaches under the island
                window.RequestLayout();
                Settle(window);
                Assert.Equal(IslandLayout.IdleSliver, window.Visual!.Size);
                Assert.Equal(0, Canvas.GetTop(root.Children[0]), 2);   // the sliver sits on the edge, over no browser tab
                Assert.Equal(0, Canvas.GetTop(root.Children[1]), 2);
                Assert.Equal(new Rect(380 - 90, 0, 180, 5 + 10), Zone(window));

                tucked.SetValue(window, false);
                window.RequestLayout();
                Frames(window)(1.0 / 60);
                double mid = Canvas.GetTop(root.Children[0]);
                Assert.InRange(mid, 0.01, 7.99);              // springs, does not jump
                Settle(window);
                Assert.Equal(8, Canvas.GetTop(root.Children[0]), 2);
            }
            finally { window.Close(); }
        });
    }

    static Rect Zone(IslandWindow w) =>
        (Rect)typeof(IslandWindow).GetMethod("HoverZone", BindingFlags.Instance | BindingFlags.NonPublic)!.Invoke(w, null)!;

    static Func<double, bool> Frames(IslandWindow w) => (Func<double, bool>)typeof(IslandWindow)
        .GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
        .CreateDelegate(typeof(Func<double, bool>), w);

    static void Settle(IslandWindow w)
    {
        var frame = Frames(w);
        for (int i = 0; i < 600 && frame(1.0 / 60); i++) { }
    }

    static int ContentLayers(IslandWindow w) => ((Canvas)((Canvas)w.Content).Children[1]).Children.Count;

    // Window.Content is the root canvas; its second child is the clipped content canvas with the shown layer.
    static double ContentHeight(IslandWindow w) =>
        ((Canvas)((Canvas)w.Content).Children[1]).Children.OfType<Border>().Single().Height;

    static void RunSta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) ExceptionDispatchInfo.Throw(error);
    }

    sealed class PageFeature : IIslandFeature
    {
        public double PageHeight = 200;
        public ActivityKind Kind => ActivityKind.Agents;
        public string Title => "Агенты";
        public string Glyph => "";
        public bool HasExpandedPage => true;
        public double CompactContentWidth => 320;
        public double ExpandedPageHeight => PageHeight;
        public FrameworkElement CreateCompactLeft() => new Border();
        public FrameworkElement CreateCompactRight() => new Border();
        public FrameworkElement CreatePeek(PeekRequest request) => new Border();
        public FrameworkElement? CreateExpandedPage() => new Border();
        public FrameworkElement CreateBubbleIcon() => new Border();
        public void Start() { }
        public void Stop() { }
        public void ApplyDemo(string scenario) { }
    }
}
