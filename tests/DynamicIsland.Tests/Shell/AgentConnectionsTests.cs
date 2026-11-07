using System.IO;
using System.Windows.Threading;
using DynamicIsland.Core.Hooks;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.Agents;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Settings;

namespace DynamicIsland.Tests.Shell;

/// <summary>Everything in a temp dir through --claude-settings / --codex-home; the real configs are never opened.</summary>
public sealed class AgentConnectionsTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tests-" + Guid.NewGuid().ToString("N"));
    readonly string _claude, _codex;
    readonly SettingsStore _store;
    readonly FeatureContext _ctx;

    public AgentConnectionsTests()
    {
        Directory.CreateDirectory(_dir);
        _claude = Path.Combine(_dir, "claude", "settings.json");
        _codex = Path.Combine(_dir, "codex");
        _store = new SettingsStore(Path.Combine(_dir, "data", "settings.json"));
        var args = AppArgs.Parse(["--data-dir", Path.Combine(_dir, "data"), "--claude-settings", _claude, "--codex-home", _codex]);
        _ctx = new FeatureContext(new ActivityHub(), new AppPaths(args.DataDir, args.ClaudeSettings, args.CodexHome), _store,
                                  _store.Load(), Dispatcher.CurrentDispatcher, isDemo: false, args);
    }

    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    AgentConnections Make(bool claudeFound = true, bool codexFound = true) =>
        new(_ctx, name => (name == "claude" ? claudeFound : codexFound) ? @"C:\fake\" + name : null);

    [Fact]
    public void Claude_connects_into_the_overridden_file_and_disconnects_leaving_the_rest()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(_claude)!);
        File.WriteAllText(_claude, "{\"theme\":\"dark\"}");
        var c = Make();
        Assert.True(c.ClaudeFound);
        Assert.False(c.ClaudeConnected);

        c.ToggleClaude();
        Assert.True(c.ClaudeConnected);
        Assert.True(HooksJsonInstaller.IsInstalled(_claude));
        Assert.True(_ctx.Settings().ClaudeConnected);

        c.ToggleClaude();
        Assert.False(c.ClaudeConnected);
        Assert.False(HooksJsonInstaller.IsInstalled(_claude));
        Assert.Contains("\"theme\"", File.ReadAllText(_claude));
        Assert.Null(c.Error);
    }

    [Fact]
    public void A_broken_config_gives_a_Russian_error_text_and_the_file_is_untouched()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(_claude)!);
        File.WriteAllText(_claude, "{ not json");
        var c = Make();
        int changed = 0;
        c.Changed += () => changed++;

        c.ToggleClaude();

        Assert.False(c.ClaudeConnected);
        Assert.False(string.IsNullOrWhiteSpace(c.Error));
        Assert.Matches("[А-Яа-я]", c.Error!);
        Assert.Equal("{ not json", File.ReadAllText(_claude));
        Assert.True(changed > 0);
    }

    [Fact]
    public void Codex_connect_shows_the_trust_hint_until_it_is_disconnected()
    {
        var c = Make();
        Assert.False(c.ShowCodexHint);

        c.ToggleCodex();
        Assert.True(c.CodexConnected);
        Assert.True(c.ShowCodexHint);
        Assert.True(File.Exists(Path.Combine(_codex, "hooks.json")));
        Assert.Contains("/hooks", AgentsModule.CodexTrustHint);

        c.ToggleCodex();
        Assert.False(c.CodexConnected);
        Assert.False(c.ShowCodexHint);
    }

    [Fact]
    public void Changing_the_hook_port_reinstalls_the_connected_hooks_with_the_new_port()
    {
        var c = Make();
        c.ToggleClaude();
        c.ToggleCodex();
        Assert.Contains(":47823/", File.ReadAllText(_claude));

        var s = _ctx.Settings();
        s.HookPort = 47900;
        _store.Save(s);

        Assert.Contains(":47900/", File.ReadAllText(_claude));
        Assert.DoesNotContain(":47823/", File.ReadAllText(_claude));
        Assert.Contains(":47900/", File.ReadAllText(Path.Combine(_codex, "hooks.json")));
    }

    [Fact]
    public void Changing_the_port_leaves_a_disconnected_agent_alone()
    {
        var c = Make();
        var s = _ctx.Settings();
        s.HookPort = 47901;
        _store.Save(s);
        Assert.False(File.Exists(_claude));
        Assert.False(File.Exists(Path.Combine(_codex, "hooks.json")));
    }

    [Fact]
    public void Without_override_paths_a_sandboxed_run_may_not_touch_the_agent_configs()
    {
        var args = AppArgs.Parse(["--data-dir", Path.Combine(_dir, "d2")]);
        var store = new SettingsStore(Path.Combine(_dir, "d2", "settings.json"));
        var ctx = new FeatureContext(new ActivityHub(), new AppPaths(args.DataDir), store, store.Load(), Dispatcher.CurrentDispatcher, false, args);
        var c = new AgentConnections(ctx, _ => @"C:\x");
        Assert.False(c.CanTouchClaude);
        Assert.False(c.CanTouchCodex);
        c.ToggleClaude();
        c.ToggleCodex();
        Assert.False(c.ClaudeConnected);
        Assert.False(c.CodexConnected);
    }
}
