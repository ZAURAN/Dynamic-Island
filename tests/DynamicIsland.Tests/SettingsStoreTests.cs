using System.IO;
using System.Text.RegularExpressions;
using DynamicIsland.Core.Settings;

namespace DynamicIsland.Tests;

public sealed class SettingsStoreTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tests-" + Guid.NewGuid().ToString("N"));
    string FilePath => Path.Combine(_dir, "settings.json");

    public SettingsStoreTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    [Fact]
    public void Missing_file_gives_defaults_and_a_persisted_hook_token()
    {
        var store = new SettingsStore(FilePath);
        var s = store.Load();
        Assert.True(s.Autostart);
        Assert.True(s.HideInFullscreen);
        Assert.Equal(IdleStyle.Pill, s.IdleStyle);
        Assert.Equal(60, s.ApprovalTimeoutSec);
        Assert.Equal(47823, s.HookPort);
        Assert.True(s.Features.Media && s.Features.Privacy && s.Features.VolumeHud);
        Assert.Matches(new Regex("^[0-9a-f]{32}$"), s.HookToken);
        Assert.Equal(s.HookToken, new SettingsStore(FilePath).Load().HookToken);   // generated once
    }

    [Fact]
    public void Save_roundtrips_as_camelCase_json_with_string_enums_and_leaves_no_temp_file()
    {
        var store = new SettingsStore(FilePath);
        var s = store.Load();
        s.IdleStyle = IdleStyle.Sliver;
        s.Features.Timer = false;
        s.MonitorDeviceName = @"\\.\DISPLAY2";
        store.Save(s);
        store.Save(s);                                  // replaces an existing file

        var json = File.ReadAllText(FilePath);
        Assert.Contains("\"idleStyle\": \"Sliver\"", json);
        Assert.Contains("\"hookToken\"", json);
        var back = new SettingsStore(FilePath).Load();
        Assert.Equal(IdleStyle.Sliver, back.IdleStyle);
        Assert.False(back.Features.Timer);
        Assert.Equal(@"\\.\DISPLAY2", back.MonitorDeviceName);
        Assert.Equal(new[] { "settings.json" }, Directory.GetFiles(_dir).Select(Path.GetFileName));
    }

    [Fact]
    public void Corrupt_file_is_moved_aside_and_defaults_load()
    {
        File.WriteAllText(FilePath, "{ \"idleStyle\": \"Sliver\", oops");
        var s = new SettingsStore(FilePath).Load();
        Assert.Equal(IdleStyle.Pill, s.IdleStyle);
        var broken = Directory.GetFiles(_dir, "settings.json.broken-*");
        Assert.Single(broken);
        Assert.Equal("{ \"idleStyle\": \"Sliver\", oops", File.ReadAllText(broken[0]));
    }

    [Fact]
    public void Unknown_fields_are_ignored_and_timeout_is_clamped()
    {
        File.WriteAllText(FilePath, "{ \"futureThing\": {\"a\":1}, \"idleStyle\": \"hidden\", \"approvalTimeoutSec\": 5, \"hookToken\": \"0123456789abcdef0123456789abcdef\" }");
        var s = new SettingsStore(FilePath).Load();
        Assert.Equal(IdleStyle.Hidden, s.IdleStyle);
        Assert.Equal(15, s.ApprovalTimeoutSec);
        Assert.Equal("0123456789abcdef0123456789abcdef", s.HookToken);

        File.WriteAllText(FilePath, "{ \"approvalTimeoutSec\": 1000 }");
        Assert.Equal(300, new SettingsStore(FilePath).Load().ApprovalTimeoutSec);
    }

    [Fact]
    public void Changed_is_raised_after_save()
    {
        var store = new SettingsStore(FilePath);
        AppSettings? got = null;
        store.Changed += s => { got = s; Assert.True(File.Exists(FilePath)); };
        var settings = store.Load();
        settings.HideInFullscreen = false;
        store.Save(settings);
        Assert.Same(settings, got);
    }
}
