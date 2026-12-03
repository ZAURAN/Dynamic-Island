using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.Onboarding;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;
using DynamicIsland.UI.Settings;

namespace DynamicIsland.Tests.Shell;

/// <summary>
/// The real SettingsWindow, shown far off-screen without activation and rendered with RenderTargetBitmap — no input,
/// nothing on the user's screen. With DI_SHOT_DIR set it also writes PNGs for a visual check.
/// </summary>
public sealed class SettingsWindowTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tests-" + Guid.NewGuid().ToString("N"));

    public SettingsWindowTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    (FeatureContext ctx, SettingsStore store, AgentConnections agents) Env(bool withOverrides = true)
    {
        var args = AppArgs.Parse(["--data-dir", Path.Combine(_dir, "data"), "--claude-settings", Path.Combine(_dir, "c", "settings.json"), "--codex-home", Path.Combine(_dir, "x")]);
        var store = new SettingsStore(Path.Combine(_dir, "data", "settings.json"));
        var ctx = new FeatureContext(new ActivityHub(), new AppPaths(args.DataDir, args.ClaudeSettings, args.CodexHome), store, store.Load(),
                                     Dispatcher.CurrentDispatcher, false, args);
        return (ctx, store, new AgentConnections(ctx, n => @"C:\fake\" + n));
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

    static void Pump() => Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);

    static IEnumerable<T> Descendants<T>(DependencyObject root) where T : DependencyObject
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
        {
            var c = VisualTreeHelper.GetChild(root, i);
            if (c is T t) yield return t;
            foreach (var d in Descendants<T>(c)) yield return d;
        }
    }

    static BitmapSource Render(FrameworkElement el)
    {
        var rtb = new RenderTargetBitmap((int)Math.Ceiling(el.ActualWidth), (int)Math.Ceiling(el.ActualHeight), 96, 96, PixelFormats.Pbgra32);
        rtb.Render(el);
        return rtb;
    }

    static Color Pixel(BitmapSource b, int x, int y)
    {
        var px = new byte[4];
        b.CopyPixels(new Int32Rect(x, y, 1, 1), px, 4, 0);
        return Color.FromRgb(px[2], px[1], px[0]);
    }

    static void Save(BitmapSource b, string name)
    {
        var dir = Environment.GetEnvironmentVariable("DI_SHOT_DIR");
        if (string.IsNullOrEmpty(dir)) return;
        Directory.CreateDirectory(dir);
        var enc = new PngBitmapEncoder();
        enc.Frames.Add(BitmapFrame.Create(b));
        using var f = File.Create(Path.Combine(dir, name));
        enc.Save(f);
    }

    SettingsWindow Open(FeatureContext ctx, AgentConnections agents, bool light) =>
        new(ctx, agents, () => [new MonitorInfo(@"\\.\DISPLAY1", "Монитор 1 (2560×1440)", new Int32Rect(0, 0, 2560, 1440), 1, true)], () => light)
        {
            WindowStartupLocation = WindowStartupLocation.Manual, Left = -12000, Top = 0, Height = 1450, ShowActivated = false, ShowInTaskbar = false,
        };

    [Fact]
    public void Light_and_dark_windows_render_with_their_card_colors()
    {
        Sta(() =>
        {
            var (ctx, _, agents) = Env();
            var shots = new Dictionary<bool, BitmapSource>();
            foreach (var light in new[] { true, false })
            {
                var w = Open(ctx, agents, light);
                w.Show();
                Pump();
                shots[light] = Render(w);
                Save(shots[light], light ? "settings-light.png" : "settings-dark.png");
                var bgWindow = Pixel(shots[light], 4, 4);
                Assert.Equal(light ? SettingsPalette.Light.Window : SettingsPalette.Dark.Window, bgWindow);
                // A card exists: somewhere in the first column of pixels the card color shows up.
                var card = (light ? SettingsPalette.Light : SettingsPalette.Dark).Card;
                bool found = Enumerable.Range(60, 400).Any(y => Pixel(shots[light], 40, y) == card);
                Assert.True(found, "card color not found");
                w.Close();
            }
        });
    }

    [Fact]
    public void Switches_save_at_once_and_the_idle_style_control_has_three_segments()
    {
        Sta(() =>
        {
            var (ctx, store, agents) = Env();
            var w = Open(ctx, agents, light: true);
            w.Show();
            Pump();

            var switches = Descendants<ToggleSwitch>(w).ToList();
            Assert.Equal(1 + 2 + 10 + 1 + 1, switches.Count);         // autostart, fullscreen + tuck, 10 activities, approvals, hotkey
            var autostart = switches[0];
            Assert.True(autostart.IsChecked);
            autostart.IsChecked = false;                              // what a click does
            Assert.False(store.Load().Autostart);

            var segments = Descendants<SegmentedControl>(w).ToList();
            Assert.Equal(2, segments.Count);
            Assert.Equal(new[] { "Капсула", "Полоска", "Скрыт" }, segments[0].Items);
            w.Close();
        });
    }

    [Fact]
    public void A_broken_claude_config_shows_the_error_in_the_window()
    {
        Sta(() =>
        {
            var (ctx, _, agents) = Env();
            Directory.CreateDirectory(Path.GetDirectoryName(ctx.Paths.ClaudeSettingsPath)!);
            File.WriteAllText(ctx.Paths.ClaudeSettingsPath, "{ broken");
            var w = Open(ctx, agents, light: true);
            w.Show();
            Pump();

            agents.ToggleClaude();
            Pump();                                                    // Changed → queued rebuild
            Pump();
            var texts = Descendants<TextBlock>(w).Select(t => t.Text).ToList();
            Assert.Contains(agents.Error!, texts);
            Save(Render(w), "settings-error.png");
            w.Close();
        });
    }

    [Fact]
    public void The_hotkey_row_names_the_active_combo_and_marks_busy_ones()
    {
        Sta(() =>
        {
            var (ctx, _, agents) = Env();
            var state = ctx.Services.Get(() => new ChatHotkeyState());
            HotkeyChoices.Claim(HotkeyChoices.Order(null), c => c.Id == "Ctrl+Shift+Space", state);      // Ctrl+Alt+Space taken by another app
            var w = Open(ctx, agents, light: false);
            w.Show();
            Pump();

            var texts = Descendants<TextBlock>(w).Select(t => t.Text).ToList();
            Assert.Contains(texts, t => t.StartsWith("Сейчас активно: Ctrl+Shift+Space"));
            Assert.Contains("Ctrl+Alt+Space — занято", texts);                                          // listed in the (closed) picker popup
            w.Close();
        });
    }

    [Fact]
    public void Onboarding_card_and_greeting_render()
    {
        Sta(() =>
        {
            var (ctx, _, agents) = Env();
            ctx.Services.Get(() => agents);
            var feature = new OnboardingModule().Create(ctx);
            feature.ApplyDemo("onboarding");
            Assert.True(feature.HasExpandedPage);

            foreach (var (name, el) in new[] { ("onboarding-card.png", feature.CreateExpandedPage()!), ("onboarding-peek.png", feature.CreatePeek(new PeekRequest(ActivityKind.Onboarding, "onboarding", TimeSpan.Zero, true, 30, null))) })
            {
                var host = new Border
                {
                    Background = Brushes.Black, Padding = new Thickness(20), CornerRadius = new CornerRadius(30),
                    Width = name.Contains("card") ? 560 : 400, Child = el,
                };
                host.Measure(new Size(host.Width, 600));
                host.Arrange(new Rect(host.DesiredSize));
                host.UpdateLayout();
                var shot = Render(host);
                Assert.True(host.ActualHeight > 60);
                Save(shot, name);
            }
        });
    }
}
