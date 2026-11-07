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
