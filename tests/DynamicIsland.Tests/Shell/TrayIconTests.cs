using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Shell;

public sealed class TrayIconTests
{
    [Fact]
    public void Menu_handlers_call_their_actions_and_hide_toggles_the_label()
    {
        bool hidden = false;
        var calls = new List<string>();
        using var tray = new TrayIcon(() => calls.Add("settings"), () => hidden, h => { hidden = h; calls.Add("hidden=" + h); },
                                      () => calls.Add("restart"), () => calls.Add("exit"));
        Assert.Equal("Скрыть остров", tray.HideItemText);

        tray.OnSettings();
        tray.OnToggleHidden();
        Assert.Equal("Показать остров", tray.HideItemText);
        tray.OnToggleHidden();
        Assert.Equal("Скрыть остров", tray.HideItemText);
        tray.OnRestart();
        tray.OnExit();

        Assert.Equal(new[] { "settings", "hidden=True", "hidden=False", "restart", "exit" }, calls);
    }

    [Fact]
    public void A_failing_handler_does_not_throw_out_of_the_menu()
    {
        using var tray = new TrayIcon(() => throw new InvalidOperationException("boom"), () => false, _ => { }, () => { }, () => { });
        tray.OnSettings();
    }

    [Theory]
    [InlineData(16)]
    [InlineData(20)]
    [InlineData(24)]
    [InlineData(32)]
    public void The_tray_icon_is_the_app_icon_at_the_requested_size(int size)
    {
        using var icon = TrayIcon.Load(size);
        using var bmp = icon.ToBitmap();
        Assert.Equal(size, bmp.Width);
        Assert.True(bmp.GetPixel(0, 0).A < 20);                                    // corner transparent (resampling leaves a trace)
        var mid = bmp.GetPixel(size / 4, size / 2);
        Assert.True(mid.A > 200 && mid.R < 60);                                    // black island on the tile
    }
}
