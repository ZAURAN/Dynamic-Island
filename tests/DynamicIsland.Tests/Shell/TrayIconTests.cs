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
    public void The_drawn_icon_is_a_white_capsule_on_transparent_with_a_dark_edge(int size)
    {
        using var bmp = TrayIcon.DrawBitmap(size);
        Assert.Equal(size, bmp.Width);
        Assert.Equal(0, bmp.GetPixel(0, 0).A);                                     // corner transparent
        var mid = bmp.GetPixel(size / 2, size / 2);
        Assert.Equal((255, 255, 255, 255), (mid.R, mid.G, mid.B, mid.A));          // white body
        bool darkEdge = false;                                                      // visible on a light taskbar
        for (int y = 0; y < size; y++)
        {
            var p = bmp.GetPixel(size / 2, y);
            if (p.A > 100 && p.R < 130) darkEdge = true;
        }
        Assert.True(darkEdge);
    }
}
