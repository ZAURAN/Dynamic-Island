using System.IO;
using System.Text.Json.Nodes;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Hooks;

namespace DynamicIsland.Tests.Agents;

public sealed class HooksJsonInstallerTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-hooks-" + Guid.NewGuid().ToString("N"));
    string SettingsPath => Path.Combine(_dir, "sub", "settings.json");

    static readonly IReadOnlyList<HookEntry> Ours = AgentHooks.ForClaude(51234, "0123456789abcdef0123456789abcdef");

    // A user's settings.json with foreign hooks, other keys, unicode, odd numbers and an empty event list.
    const string Foreign = """
    {
      "permissions": { "allow": ["Bash(npm test:*)"], "deny": [] },
      "env": { "GREETING": "Привет <мир> & \"кавычки\"", "RATIO": 1.50, "BIG": 12345678901234567890 },
      "model": "opus",
      "hooks": {
        "PreToolUse": [
          { "matcher": "Bash", "hooks": [ { "type": "command", "command": "echo pre", "timeout": 7 } ] }
        ],
        "Stop": [
          { "hooks": [ { "type": "command", "command": "notify-send done" } ] }
        ],
        "SubagentStop": []
      },
      "statusLine": { "type": "command", "command": "status.sh" }
    }
    """;

    public HooksJsonInstallerTests() => Directory.CreateDirectory(_dir);

    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    static string Canonical(string json) => JsonNode.Parse(json)!.ToJsonString();

    void WriteSettings(string text)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(SettingsPath)!);
        File.WriteAllText(SettingsPath, text);
    }

    JsonObject ReadSettings() => (JsonObject)JsonNode.Parse(File.ReadAllText(SettingsPath))!;

    static IEnumerable<string> Commands(JsonObject root, string evt) =>
        root["hooks"]?[evt] is JsonArray groups
            ? groups.SelectMany(g => g!["hooks"]!.AsArray()).Select(h => (string)h!["command"]!)
            : [];

    string[] Backups() => Directory.GetFiles(Path.GetDirectoryName(SettingsPath)!, "settings.json.dynamic-island-*.bak");

    [Fact]
    public void Missing_file_is_created_with_every_entry()
    {
        HooksJsonInstaller.Install(SettingsPath, Ours);

        var root = ReadSettings();
        foreach (var e in Ours)
            Assert.Contains(e.Command, Commands(root, e.EventName));
        var perm = root["hooks"]!["PermissionRequest"]![0]!["hooks"]![0]!;
        Assert.Equal("command", (string)perm["type"]!);
        Assert.Equal(330, (int)perm["timeout"]!);
        Assert.Empty(Backups());   // nothing to back up
        Assert.True(HooksJsonInstaller.IsInstalled(SettingsPath));
    }

    [Fact]
    public void Foreign_hooks_and_keys_survive_install_and_uninstall_restores_the_meaning()
    {
        WriteSettings(Foreign);

        HooksJsonInstaller.Install(SettingsPath, Ours);
        var root = ReadSettings();
        Assert.Contains("echo pre", Commands(root, "PreToolUse"));
        Assert.Contains("notify-send done", Commands(root, "Stop"));
        Assert.Equal("Привет <мир> & \"кавычки\"", (string)root["env"]!["GREETING"]!);
        Assert.Equal("1.50", root["env"]!["RATIO"]!.ToJsonString());
        Assert.Equal("12345678901234567890", root["env"]!["BIG"]!.ToJsonString());
        Assert.Equal(Canonical(Foreign), Canonical(Foreign));   // sanity of the helper
        Assert.True(HooksJsonInstaller.IsInstalled(SettingsPath));

        HooksJsonInstaller.Uninstall(SettingsPath);
        Assert.Equal(Canonical(Foreign), Canonical(File.ReadAllText(SettingsPath)));
        Assert.False(HooksJsonInstaller.IsInstalled(SettingsPath));
    }

    [Fact]
    public void Reinstall_does_not_duplicate_and_replaces_old_port()
    {
        WriteSettings(Foreign);
        HooksJsonInstaller.Install(SettingsPath, AgentHooks.ForClaude(40000, "ffffffffffffffffffffffffffffffff"));
        HooksJsonInstaller.Install(SettingsPath, Ours);
        HooksJsonInstaller.Install(SettingsPath, Ours);

        var root = ReadSettings();
        foreach (var e in Ours)
            Assert.Single(Commands(root, e.EventName), c => c.Contains(HooksJsonInstaller.Marker));
        Assert.DoesNotContain(root["hooks"]!.AsObject().SelectMany(p => Commands(root, p.Key)), c => c.Contains(":40000/"));
        Assert.Single(Commands(root, "PreToolUse"), c => c == "echo pre");
    }

    [Fact]
    public void Reconnect_replaces_the_old_quick_hooks_that_printed_the_reply_without_duplicates()
    {
        WriteSettings(Foreign);
        // what an earlier build installed: the quick hooks printed the server's reply to Claude Code
        const string old = "curl.exe -s --connect-timeout 1 -m 2 --data-binary \"@-\" http://127.0.0.1:51234/di-hook/claude/0123456789abcdef0123456789abcdef ; exit 0";
        HooksJsonInstaller.Install(SettingsPath, Ours.Select(e => e.EventName == "PermissionRequest" ? e : e with { Command = old }).ToList());

        HooksJsonInstaller.Install(SettingsPath, Ours);

        var root = ReadSettings();
        foreach (var e in Ours)
            Assert.Equal([e.Command], Commands(root, e.EventName).Where(c => c.Contains(HooksJsonInstaller.Marker)));
        Assert.DoesNotContain(root["hooks"]!.AsObject().SelectMany(p => Commands(root, p.Key)), c => c == old);
        Assert.Single(Commands(root, "PreToolUse"), c => c == "echo pre");
    }

    [Fact]
    public void Existing_file_is_backed_up_byte_for_byte_before_the_change()
    {
        WriteSettings(Foreign);
        var original = File.ReadAllBytes(SettingsPath);

        HooksJsonInstaller.Install(SettingsPath, Ours);

        var bak = Assert.Single(Backups());
        Assert.Matches(@"settings\.json\.dynamic-island-\d{8}-\d{6}.*\.bak$", bak);
        Assert.Equal(original, File.ReadAllBytes(bak));
    }

    [Theory]
    [InlineData("{ \"model\": \"opus\", ")]          // truncated
    [InlineData("[1, 2, 3]")]                        // not an object
    [InlineData("{ \"hooks\": \"oops\" }")]          // hooks of an unexpected shape
    public void Broken_json_is_refused_in_russian_and_the_file_is_untouched(string text)
    {
        WriteSettings(text);
        var before = File.ReadAllBytes(SettingsPath);

        var ex = Assert.Throws<HooksConfigException>(() => HooksJsonInstaller.Install(SettingsPath, Ours));
        Assert.Matches("[А-Яа-я]", ex.Message);
        Assert.Throws<HooksConfigException>(() => HooksJsonInstaller.Uninstall(SettingsPath));

        Assert.Equal(before, File.ReadAllBytes(SettingsPath));
        Assert.Empty(Backups());
    }

    [Fact]
    public void Uninstall_removes_only_marked_entries_and_groups_left_empty()
    {
        // our entry shares a group with a foreign one; another group is ours alone
        WriteSettings("""
        { "hooks": { "Notification": [
            { "matcher": "", "hooks": [
                { "type": "command", "command": "curl.exe -s http://127.0.0.1:1/di-hook/claude/x ; exit 0" },
                { "type": "command", "command": "say hi" } ] },
            { "hooks": [ { "type": "command", "command": "curl.exe http://127.0.0.1:1/di-hook/claude/x" } ] } ],
          "SessionEnd": [ { "hooks": [ { "type": "command", "command": "x /di-hook/ y" } ] } ] } }
        """);

        HooksJsonInstaller.Uninstall(SettingsPath);

        Assert.Equal(
            Canonical("""{ "hooks": { "Notification": [ { "matcher": "", "hooks": [ { "type": "command", "command": "say hi" } ] } ] } }"""),
            Canonical(File.ReadAllText(SettingsPath)));
    }

    [Fact]
    public void Uninstall_of_a_missing_file_or_without_our_entries_writes_nothing()
    {
        HooksJsonInstaller.Uninstall(SettingsPath);
        Assert.False(File.Exists(SettingsPath));
        Assert.False(HooksJsonInstaller.IsInstalled(SettingsPath));

        WriteSettings(Foreign);
        HooksJsonInstaller.Uninstall(SettingsPath);
        Assert.Equal(Foreign, File.ReadAllText(SettingsPath));
        Assert.Empty(Backups());
    }

    [Fact]
    public void A_symlinked_settings_file_stays_a_link_and_its_target_gets_the_hooks()
    {
        var target = Path.Combine(_dir, "dotfiles", "settings.json");
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        File.WriteAllText(target, Foreign);
        Directory.CreateDirectory(Path.GetDirectoryName(SettingsPath)!);
        try { File.CreateSymbolicLink(SettingsPath, target); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return; }   // no symlink privilege here

        HooksJsonInstaller.Install(SettingsPath, Ours);

        Assert.NotNull(new FileInfo(SettingsPath).LinkTarget);
        Assert.True(HooksJsonInstaller.IsInstalled(target));
    }

    [Fact]
    public void Claude_hook_commands_match_the_contract()
    {
        Assert.Equal(
            ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "Notification", "Stop", "SessionEnd", "PermissionRequest"],
            Ours.Select(e => e.EventName));
        foreach (var e in Ours.Where(e => e.EventName != "PermissionRequest"))
        {
            // -o NUL: the reply never reaches Claude Code — whoever holds the port cannot answer a quick hook
            Assert.Equal("curl.exe -s -o NUL --connect-timeout 1 -m 2 --data-binary \"@-\" http://127.0.0.1:51234/di-hook/claude/0123456789abcdef0123456789abcdef ; exit 0", e.Command);
            Assert.Equal(5, e.TimeoutSec);
        }
        var perm = Ours.Single(e => e.EventName == "PermissionRequest");
        Assert.Equal("curl.exe -s --connect-timeout 1 -m 320 --data-binary \"@-\" http://127.0.0.1:51234/di-hook/claude/0123456789abcdef0123456789abcdef ; exit 0", perm.Command);
        Assert.Equal(330, perm.TimeoutSec);
    }
}
