using System.IO;
using DynamicIsland.Platform;
using Microsoft.Win32;

namespace DynamicIsland.Tests.Shell;

/// <summary>Only the isolated key HKCU\Software\DynamicIsland.Tests\Run — never the real Run key.</summary>
public sealed class AutostartServiceTests : IDisposable
{
    const string TestKey = @"Software\DynamicIsland.Tests\Run";
    const string TestRoot = @"Software\DynamicIsland.Tests";

    public AutostartServiceTests() => Registry.CurrentUser.DeleteSubKeyTree(TestRoot, throwOnMissingSubKey: false);
    public void Dispose() => Registry.CurrentUser.DeleteSubKeyTree(TestRoot, throwOnMissingSubKey: false);

    [Fact]
    public void Enable_writes_quoted_exe_with_autostart_flag_and_Disable_removes_it()
    {
        var s = new AutostartService(TestKey);
        Assert.False(s.IsEnabled());

        s.Enable(@"C:\Program Files\Dynamic Island\DynamicIsland.exe");
        Assert.True(s.IsEnabled());
        using (var key = Registry.CurrentUser.OpenSubKey(TestKey))
            Assert.Equal("\"C:\\Program Files\\Dynamic Island\\DynamicIsland.exe\" --autostart", key!.GetValue("DynamicIsland"));

        s.Disable();
        Assert.False(s.IsEnabled());
        s.Disable();                                  // idempotent
    }

    [Fact]
    public void Enable_twice_with_a_new_path_replaces_the_value()
    {
        var s = new AutostartService(TestKey);
        s.Enable(@"C:\a\DynamicIsland.exe");
        s.Enable(@"C:\b\DynamicIsland.exe");
        Assert.Equal("\"C:\\b\\DynamicIsland.exe\" --autostart", s.Current());
    }

    [Fact]
    public void A_sandboxed_run_gets_no_service_so_the_real_Run_key_is_never_reachable()
    {
        Assert.Null(AutostartService.For(new AppPaths(Path.Combine(Path.GetTempPath(), "di-sbx"))));
        Assert.NotNull(AutostartService.For(new AppPaths(null)));      // construction touches nothing
        AutostartService.Apply(null, true, @"C:\x.exe");               // no-op, no throw
    }
}
