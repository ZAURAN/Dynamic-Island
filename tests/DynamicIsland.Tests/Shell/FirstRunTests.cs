using System.IO;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.Onboarding;
using DynamicIsland.Platform;
using Microsoft.Win32;

namespace DynamicIsland.Tests.Shell;

public sealed class FirstRunTests : IDisposable
{
    const string TestKey = @"Software\DynamicIsland.Tests\Run";
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tests-" + Guid.NewGuid().ToString("N"));

    public FirstRunTests() { Directory.CreateDirectory(_dir); Registry.CurrentUser.DeleteSubKeyTree(@"Software\DynamicIsland.Tests", false); }
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } Registry.CurrentUser.DeleteSubKeyTree(@"Software\DynamicIsland.Tests", false); }

    [Fact]
    public void First_run_turns_autostart_on_marks_done_saves_and_reports_found_clis()
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var s = store.Load();
        s.Autostart = false;
        var svc = new AutostartService(TestKey);

        var r = FirstRun.Run(store, s, svc, @"C:\x\DynamicIsland.exe", name => name == "claude");

        Assert.True(r.Ran);
        Assert.True(r.ClaudeFound);
        Assert.False(r.CodexFound);
        Assert.True(svc.IsEnabled());
        var saved = store.Load();
        Assert.True(saved.FirstRunDone);
        Assert.True(saved.Autostart);
    }

    [Fact]
    public void A_second_start_changes_nothing()
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var s = store.Load();
        s.FirstRunDone = true;
        s.Autostart = false;                             // the user turned it off in settings
        var svc = new AutostartService(TestKey);

        var r = FirstRun.Run(store, s, svc, @"C:\x\DynamicIsland.exe", _ => true);

        Assert.False(r.Ran);
        Assert.False(svc.IsEnabled());
        Assert.False(s.Autostart);
    }

    [Fact]
    public void A_sandboxed_first_run_has_no_autostart_service_and_still_completes()
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var s = store.Load();
        var r = FirstRun.Run(store, s, null, @"C:\x\DynamicIsland.exe", _ => false);
        Assert.True(r.Ran);
        Assert.True(store.Load().FirstRunDone);
    }
}
