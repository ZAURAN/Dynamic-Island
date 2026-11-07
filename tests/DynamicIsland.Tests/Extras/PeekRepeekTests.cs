using System.Reflection;
using System.Runtime.ExceptionServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.UI;

namespace DynamicIsland.Tests.Extras;

public sealed class PeekRepeekTests
{
    [Fact]
    public void Repeek_with_the_same_key_keeps_the_same_padding_as_the_first_peek()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var hub = new ActivityHub();
            var window = new IslandWindow(hub, [new PeekFeature()], () => settings);
            try
            {
                window.RequestLayout();
                hub.RequestPeek(new PeekRequest(ActivityKind.Timer, "k", TimeSpan.FromSeconds(30), false, 10, 1));
                var frame = (Func<double, bool>)typeof(IslandWindow)
                    .GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
                    .CreateDelegate(typeof(Func<double, bool>), window);
                for (int i = 0; i < 600 && Layers(window).Count == 0; i++) frame(1.0 / 60);
                var first = Padding(window);

                hub.RequestPeek(new PeekRequest(ActivityKind.Timer, "k", TimeSpan.FromSeconds(30), false, 10, 2));

                Assert.Equal(new Thickness(18, 10, 18, 10), first);
                Assert.Equal(first, Padding(window));
            }
            finally { window.Close(); }
        });
    }

    static List<Border> Layers(IslandWindow w) =>
        ((Canvas)((Canvas)w.Content).Children[1]).Children.OfType<Border>().ToList();

    // layer root → its child is the padding border (null child → default thickness)
    static Thickness Padding(IslandWindow w) => (Layers(w).Single().Child as Border)?.Padding ?? default;

    static void RunSta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) ExceptionDispatchInfo.Throw(error);
    }

    sealed class PeekFeature : IIslandFeature
    {
        public ActivityKind Kind => ActivityKind.Timer;
        public string Title => "Таймер";
        public string Glyph => "";
        public bool HasExpandedPage => false;
        public double CompactContentWidth => 300;
        public double ExpandedPageHeight => 100;
        public FrameworkElement CreateCompactLeft() => new Border();
        public FrameworkElement CreateCompactRight() => new Border();
        public FrameworkElement CreatePeek(PeekRequest request) => new Border();
        public FrameworkElement? CreateExpandedPage() => null;
        public FrameworkElement CreateBubbleIcon() => new Border();
        public void Start() { }
        public void Stop() { }
        public void ApplyDemo(string scenario) { }
    }
}
