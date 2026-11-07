using DynamicIsland.Core.Hooks;
using DynamicIsland.Features.Agents;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.UI.Settings;

/// <summary>
/// «Подключить / Отключить» for Claude Code and Codex, for the settings window. Uses the installers of tasks 03/04 on
/// <c>AppPaths</c> (so <c>--claude-settings</c>/<c>--codex-home</c> apply). A broken config becomes <see cref="Error"/>
/// text; after connecting Codex <see cref="ShowCodexHint"/> says «/hooks» until it is disconnected. Reinstalls
/// connected hooks when <c>HookPort</c> changes. UI thread only.
/// </summary>
public sealed class AgentConnections
{
    readonly FeatureContext _ctx;
    readonly Func<string, string?> _findCli;
    int _lastPort;

    public AgentConnections(FeatureContext ctx, Func<string, string?> findCli)
    {
        _ctx = ctx;
        _findCli = findCli;
        _lastPort = AgentsModule.Port(ctx);
        ctx.Store.Changed += _ => OnSettingsChanged();
    }

    public event Action? Changed;

    public bool ClaudeFound => _findCli("claude") != null;
    public bool CodexFound => _findCli("codex") != null;
    public bool ClaudeConnected => Installed(_ctx.Paths.ClaudeSettingsPath);
    public bool CodexConnected => Installed(AgentsModule.CodexHooksPath(_ctx));

    /// <summary>Demo never; a sandboxed run only with the override path (same rule as the installers).</summary>
    public bool CanTouchClaude => !_ctx.IsDemo && !(_ctx.Paths.IsSandboxed && _ctx.Args.ClaudeSettings == null);
    public bool CanTouchCodex => !_ctx.IsDemo && !(_ctx.Paths.IsSandboxed && _ctx.Args.CodexHome == null);

    /// <summary>Russian text for the last failure (broken JSON…), null when the last action worked.</summary>
    public string? Error { get; private set; }

    public bool ShowCodexHint { get; private set; }

    public void ToggleClaude() => Run(CanTouchClaude, ClaudeConnected, AgentsModule.DisconnectClaude, AgentsModule.ConnectClaude, hint: false);

    public void ToggleCodex() => Run(CanTouchCodex, CodexConnected, AgentsModule.DisconnectCodex, AgentsModule.ConnectCodex, hint: true);

    void Run(bool allowed, bool connected, Action<FeatureContext> disconnect, Action<FeatureContext> connect, bool hint)
    {
        if (!allowed) return;
        Error = null;
        try
        {
            if (connected) { disconnect(_ctx); if (hint) ShowCodexHint = false; }
            else { connect(_ctx); if (hint) ShowCodexHint = true; }
        }
        catch (HooksConfigException ex) { Error = ex.Message; }
        catch (Exception ex)
        {
            Log.Error(ex, "agent connect");
            Error = "Не удалось изменить настройки агента: " + ex.Message;
        }
        Changed?.Invoke();
    }

    void OnSettingsChanged()
    {
        int port = AgentsModule.Port(_ctx);
        if (port == _lastPort) return;
        _lastPort = port;
        Error = null;
        try
        {
            if (CanTouchClaude && ClaudeConnected) AgentsModule.ConnectClaude(_ctx);
            if (CanTouchCodex && CodexConnected) AgentsModule.ConnectCodex(_ctx);
        }
        catch (HooksConfigException ex) { Error = ex.Message; }
        catch (Exception ex) { Log.Error(ex, "hook reinstall after port change"); }
        Changed?.Invoke();
    }

    static bool Installed(string path)
    {
        try { return HooksJsonInstaller.IsInstalled(path); }
        catch { return false; }       // a broken file is reported when the user tries to connect
    }
}
