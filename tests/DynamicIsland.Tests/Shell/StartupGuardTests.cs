using System.IO;
using System.Windows;
using System.Windows.Threading;
using DynamicIsland.Platform;
using Microsoft.Win32;

namespace DynamicIsland.Tests.Shell;

/// <summary>
/// `new App()` queues OnStartup on the dispatcher; any test that pumps it (a window shown, Dispatcher.Invoke at idle)
/// used to run the real startup inside testhost.exe — real Run key, real %APPDATA%. These guards fail if that comes back.
/// </summary>
public sealed class StartupGuardTests
{
    static void Sta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) throw new Xunit.Sdk.XunitException(error.ToString());
    }

    [Fact]
    public void Pumping_the_dispatcher_of_a_test_never_runs_the_real_app_startup()
    {
        Sta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();     // queues OnStartup, as the other tests do
            Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
            Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        });
        Assert.False(App.StartupRan);
        Assert.Null(App.Args.Port);                                              // testhost's own --port was not parsed
    }

    [Fact]
    public void The_real_Run_key_never_points_at_a_test_host()
    {
        // Read-only look at the user's real key: a leak from any test run would show up here.
        using var key = Registry.CurrentUser.OpenSubKey(AutostartService.RealRunKey);
        var value = key?.GetValue(AutostartService.ValueName) as string;
        Assert.True(value == null || !value.Contains("testhost", StringComparison.OrdinalIgnoreCase), "Run key points at testhost: " + value);
    }

    [Fact]
    public void Autostart_refuses_to_register_anything_but_DynamicIsland_exe()
    {
        const string testKey = @"Software\DynamicIsland.Tests\GuardRun";
        try
        {
            var s = new AutostartService(testKey);
            s.Enable(@"C:\x\testhost.exe");
            s.Enable(@"C:\x\dotnet.exe");
            Assert.False(s.IsEnabled());
            s.Enable(@"C:\x\dynamicisland.EXE");                                  // the real name, any case
            Assert.True(s.IsEnabled());
        }
        finally { Registry.CurrentUser.DeleteSubKeyTree(@"Software\DynamicIsland.Tests", false); }
    }
}
