using System.Diagnostics;
using System.IO;
using System.Text;
using Microsoft.Win32;

namespace DynamicIsland.Tests.Shell;

/// <summary>
/// uninstall.ps1 with every T08 override pointed into temp: never the real Run key, «Пуск», %APPDATA% or ~/.claude.
/// The program is a renamed where.exe — it only prints an error for --disconnect-all, nothing of ours runs.
/// </summary>
public sealed class UninstallScriptTests : IDisposable
{
    const string TestKey = @"Software\DynamicIsland.Tests\UninstallRun";
    readonly string _root = Path.Combine(Path.GetTempPath(), "di-uninstall-" + Guid.NewGuid().ToString("N"));
    string Dest => Path.Combine(_root, "app");
    string Data => Path.Combine(_root, "data");
    string Shortcut => Path.Combine(_root, "Dynamic Island.lnk");

    public UninstallScriptTests()
    {
        Directory.CreateDirectory(Dest);
        Directory.CreateDirectory(Data);
        File.WriteAllText(Path.Combine(Dest, "keep.txt"), "x");
        File.WriteAllText(Path.Combine(Data, "keep.txt"), "x");
        File.WriteAllText(Shortcut, "lnk");
        using var key = Registry.CurrentUser.CreateSubKey(TestKey);
        key.SetValue("DynamicIsland", "\"C:\\x\\DynamicIsland.exe\" --autostart");
    }

    public void Dispose()
    {
        Registry.CurrentUser.DeleteSubKeyTree(@"Software\DynamicIsland.Tests", false);
        try { Directory.Delete(_root, true); } catch { }
    }

    static string Script()
    {
        for (var d = new DirectoryInfo(AppContext.BaseDirectory); d != null; d = d.Parent)
            if (File.Exists(Path.Combine(d.FullName, "uninstall.ps1"))) return Path.Combine(d.FullName, "uninstall.ps1");
        throw new FileNotFoundException("uninstall.ps1");
    }

    void InstallFakeProgram() => File.Copy(Path.Combine(Environment.SystemDirectory, "where.exe"), Path.Combine(Dest, "DynamicIsland.exe"));

    void IslandSettings() => File.WriteAllText(Path.Combine(Data, "settings.json"), """{ "hookPort": 47823, "hookToken": "0123456789abcdef0123456789abcdef" }""");

    (int Exit, string Output) Uninstall(bool purge)
    {
        static string Q(string s) => "'" + s.Replace("'", "''") + "'";
        var args = $"-Destination {Q(Dest)} -RunKeyPath {Q(@"HKCU:\" + TestKey)} -ShortcutPath {Q(Shortcut)} " +
                   $"-ClaudeSettings {Q(Path.Combine(_root, "claude", "settings.json"))} -CodexHome {Q(Path.Combine(_root, "codex"))} -DataDir {Q(Data)}" +
                   (purge ? " -Purge" : "");
        var psi = new ProcessStartInfo("powershell.exe")
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var a in new[] { "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command",
                     $"[Console]::OutputEncoding = [Text.Encoding]::UTF8; & {Q(Script())} {args}; exit $LASTEXITCODE" })
            psi.ArgumentList.Add(a);
        using var p = Process.Start(psi)!;
        var err = p.StandardError.ReadToEndAsync();
        var output = p.StandardOutput.ReadToEnd() + err.Result;
        Assert.True(p.WaitForExit(60_000), "uninstall.ps1 hung");
        return (p.ExitCode, output);
    }

    bool RunValueLeft()
    {
        using var key = Registry.CurrentUser.OpenSubKey(TestKey);
        return key?.GetValue("DynamicIsland") != null;
    }

    [Fact]
    public void A_destination_without_the_program_is_left_alone_and_nothing_else_is_touched()
    {
        // e.g. -Destination $HOME\Documents or «.» in the source folder
        var (exit, output) = Uninstall(purge: true);

        Assert.Contains("не папка программы", output);
        Assert.NotEqual(0, exit);
        Assert.True(File.Exists(Path.Combine(Dest, "keep.txt")));
        Assert.True(File.Exists(Path.Combine(Data, "keep.txt")));
        Assert.True(File.Exists(Shortcut));
        Assert.True(RunValueLeft());
    }

    [Fact]
    public void A_data_dir_without_the_island_settings_is_left_alone()
    {
        InstallFakeProgram();
        File.WriteAllText(Path.Combine(Data, "settings.json"), """{ "editor.fontSize": 14 }""");   // someone else's settings.json

        var (exit, output) = Uninstall(purge: true);

        Assert.Contains("не папка данных программы", output);
        Assert.NotEqual(0, exit);
        Assert.Equal("""{ "editor.fontSize": 14 }""", File.ReadAllText(Path.Combine(Data, "settings.json")));
        Assert.True(File.Exists(Path.Combine(Data, "keep.txt")));
        Assert.True(File.Exists(Path.Combine(Dest, "DynamicIsland.exe")));
        Assert.True(RunValueLeft());
    }

    [Fact]
    public void The_program_folder_and_its_data_are_removed_when_they_are_ours()
    {
        InstallFakeProgram();
        IslandSettings();

        var (exit, output) = Uninstall(purge: true);

        Assert.True(exit == 0, output);
        Assert.False(Directory.Exists(Dest));
        Assert.False(Directory.Exists(Data));
        Assert.False(File.Exists(Shortcut));
        Assert.False(RunValueLeft());
    }
}
