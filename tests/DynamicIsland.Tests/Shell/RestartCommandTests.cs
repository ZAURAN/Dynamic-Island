using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Shell;

public sealed class RestartCommandTests
{
    [Fact]
    public void Waits_for_our_pid_then_starts_the_exe_with_the_same_arguments()
    {
        var psi = RestartCommand.Build(4242, @"C:\Users\O'Neil\DynamicIsland.exe", ["--autostart", "--data-dir", @"C:\tmp dir\d"]);
        Assert.Equal("powershell.exe", psi.FileName);
        Assert.True(psi.CreateNoWindow);
        var cmd = string.Join(' ', psi.ArgumentList);
        Assert.Contains("Wait-Process -Id 4242", cmd);
        Assert.Contains(@"Start-Process -FilePath 'C:\Users\O''Neil\DynamicIsland.exe'", cmd);     // ' doubled inside '…'
        Assert.Contains(@"'--autostart','--data-dir','C:\tmp dir\d'", cmd);
    }

    [Fact]
    public void No_arguments_means_no_ArgumentList_parameter()
    {
        var cmd = string.Join(' ', RestartCommand.Build(1, @"C:\a.exe", []).ArgumentList);
        Assert.DoesNotContain("-ArgumentList", cmd);
    }
}
