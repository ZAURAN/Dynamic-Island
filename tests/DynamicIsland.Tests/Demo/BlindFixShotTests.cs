using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Demo;
using DynamicIsland.Features.Onboarding;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Demo;

/// <summary>
/// F2: the real IslandWindow with the real demo features, never shown (no HWND, no input); springs are stepped by hand.
/// Checks that the privacy dots sit beside the shown content, and that the welcome card does not cover a working agent.
/// With DI_SHOT_DIR set, every check also writes a PNG.
/// </summary>
public sealed class BlindFixShotTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-f2-" + Guid.NewGuid().ToString("N"));
    public BlindFixShotTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    sealed record Env(FeatureContext Ctx, IReadOnlyList<IIslandFeature> Demo, IslandWindow Window, Func<double, bool> Frame, IIslandFeature? Card);

    Env Create(bool withCard = false)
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
        var features = manager.Features.Where(f => !withCard || f.Kind != ActivityKind.Onboarding).ToList();
        IIslandFeature? card = null;
        if (withCard)
        {
            // the card as App starts it: not a demo, with the result of the first-run check in the services
            var real = new FeatureContext(hub, paths, store, settings, Dispatcher.CurrentDispatcher, false, args);
            real.Services.Get(() => new FirstRunResult(true, true, true));
            card = new OnboardingModule().Create(real);
            features.Add(card);
            ctx.Island = real.Island = null;
            var window0 = new IslandWindow(hub, features, ctx.Settings);
            ctx.Island = real.Island = window0;
            return Finish(ctx, features, window0, card);
        }
        var window = new IslandWindow(hub, features, ctx.Settings);
        ctx.Island = window;
        return Finish(ctx, features, window, card);
    }

    static Env Finish(FeatureContext ctx, IReadOnlyList<IIslandFeature> features, IslandWindow window, IIslandFeature? card)
    {
        var frame = (Func<double, bool>)typeof(IslandWindow).GetMethod("OnFrame", BindingFlags.Instance | BindingFlags.NonPublic)!
            .CreateDelegate(typeof(Func<double, bool>), window);
        window.RequestLayout();
        return new Env(ctx, features, window, frame, card);
    }

    static readonly HashSet<FrameworkElement> Loaded = [];

    static void Settle(Env e, double seconds)
    {
        var end = DateTime.UtcNow.AddSeconds(seconds);
        while (DateTime.UtcNow < end)
        {
            var f = new DispatcherFrame();
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, () => f.Continue = false);
            Dispatcher.PushFrame(f);
            e.Frame(1.0 / 60);
            var root = (Canvas)e.Window.Content;
            root.Measure(new Size(root.Width, root.Height));
            root.Arrange(new Rect(0, 0, root.Width, root.Height));
            root.UpdateLayout();
            foreach (var fe in Descendants(root).OfType<FrameworkElement>().ToList())
                if (!fe.IsLoaded && Loaded.Add(fe)) fe.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent, fe));
            root.UpdateLayout();
            Thread.Sleep(16);
        }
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

    static void Save(IslandWindow w, string name)
    {
        if (Environment.GetEnvironmentVariable("DI_SHOT_DIR") is not { Length: > 0 } dir) return;
        var root = (Canvas)w.Content;
        const double scale = 2, shown = 640;
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x5B, 0x6B, 0x8C)), null, new Rect(0, 0, root.Width, root.Height));
        var rtb = new RenderTargetBitmap((int)(root.Width * scale), (int)(root.Height * scale), 96 * scale, 96 * scale, PixelFormats.Pbgra32);
        rtb.Render(visual);
        rtb.Render(root);
        var crop = new CroppedBitmap(rtb, new Int32Rect((int)((root.Width - shown) / 2 * scale), 0, (int)(shown * scale), (int)(Math.Min(root.Height, 200) * scale)));
        Directory.CreateDirectory(dir);
        var enc = new PngBitmapEncoder();
        enc.Frames.Add(BitmapFrame.Create(crop));
        using var fs = File.Create(Path.Combine(dir, name + ".png"));
        enc.Save(fs);
    }

    static void Sta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() =>
        {
            try { if (Application.Current == null) new App().InitializeComponent(); body(); }
            catch (Exception ex) { error = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) throw new Xunit.Sdk.XunitException(error.ToString());
    }

    /// <summary>Right edge of the content layer, the dots and the shape as they are laid out in the window.</summary>
    static (double contentRight, double dotsLeft, double dotsRight, double shapeRight) Edges(IslandWindow w)
    {
        var root = (Canvas)w.Content;
        var layer = ((Canvas)root.Children[1]).Children.OfType<Border>().Last();
        var dots = root.Children.OfType<StackPanel>().Single();
        double left = Canvas.GetLeft(dots);
        return (Canvas.GetLeft(layer) + layer.Width, left, left + dots.DesiredSize.Width, 380 + w.Visual!.Size.Width / 2);
    }

    [Theory]
    [InlineData("agents-compact", true, false)]
    [InlineData("agents-compact", true, true)]
    [InlineData("media", false, true)]
    [InlineData("media", true, false)]
    public void Compact_view_with_dots_keeps_the_content_clear_of_them(string scenario, bool mic, bool cam)
    {
        Sta(() =>
        {
            var e = Create();
            try
            {
                DemoScenarios.TourTo(scenario, e.Ctx, e.Demo);
                Settle(e, 1.2);
                var bare = e.Window.Visual!.Size.Width;
                e.Window.SetPrivacyDots(mic, cam);
                Settle(e, 1.4);
                var (contentRight, dotsLeft, dotsRight, shapeRight) = Edges(e.Window);
                Assert.Equal(IslandMode.Compact, e.Window.Visual!.Mode);
                Assert.True(e.Window.Visual.Size.Width > bare, "the island did not grow");
                Assert.True(contentRight <= dotsLeft, $"content ends at {contentRight}, dots start at {dotsLeft}");
                Assert.True(dotsRight <= shapeRight, "dots stick out of the island");
                Save(e.Window, $"compact-{scenario}-{(mic ? "mic" : "")}{(cam ? "cam" : "")}");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void First_run_card_next_to_a_working_agent_leaves_the_agent_on_screen()
    {
        Sta(() =>
        {
            var e = Create(withCard: true);
            try
            {
                DemoScenarios.TourTo("agents-compact", e.Ctx, e.Demo.Where(f => f.Kind != ActivityKind.Onboarding).ToList());
                e.Window.SetPrivacyDots(true, false);
                e.Card!.Start();
                Settle(e, 2.0);
                Assert.Equal(IslandMode.Compact, e.Window.Visual!.Mode);
                Assert.Equal(ActivityKind.Agents, e.Window.Visual.Content);
                Save(e.Window, "first-run-next-to-agent");
            }
            finally { e.Window.Close(); }
        });
    }

    [Fact]
    public void First_run_card_on_a_quiet_island_still_greets()
    {
        Sta(() =>
        {
            var e = Create(withCard: true);
            try
            {
                e.Card!.Start();
                Settle(e, 2.0);
                Assert.Equal((IslandMode.Peek, ActivityKind.Onboarding), (e.Window.Visual!.Mode, e.Window.Visual.Content));
                Save(e.Window, "first-run-quiet");
            }
            finally { e.Window.Close(); }
        });
    }
}
