using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Hooks;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Agents;

/// <summary>
/// Agents: the shared <see cref="AgentHub"/>, the hook server (runs whatever the «Агенты» toggle says — not in demo),
/// Claude hooks for <c>--connect-claude</c> / <c>--disconnect-all</c>. Partial: Codex plugs in through
/// <see cref="OnCommandLine"/> / <see cref="OnCreated"/> from its own file.
/// </summary>
public sealed partial class AgentsModule : IFeatureModule
{
    public int Order => 20;

    public void HandleCommandLine(FeatureContext ctx)
    {
        try
        {
            if (ctx.Args.DisconnectAll) DisconnectClaude(ctx);
            else if (ctx.Args.ConnectClaude) ConnectClaude(ctx);
        }
        catch (HooksConfigException ex) { Log.Warn(ex, "claude hooks: " + ex.Message); }
        OnCommandLine(ctx);
    }

    public IIslandFeature Create(FeatureContext ctx)
    {
        var hub = ctx.Services.Get(() => new AgentHub());
        hub.IgnoreCwd(ctx.Paths.ChatWorkspace);
        if (!ctx.IsDemo)
        {
            var s = ctx.Settings();
            var server = ctx.Services.Get(() => new HookServer(Port(ctx), s.HookToken, hub, ctx.Settings, ctx.Ui, () => ctx.ShowSettings()));
            server.CanShowPermission = () => ctx.Settings().Features.Agents && IslandShown(ctx);
            server.Start();
        }
        OnCreated(ctx, hub);
        return new AgentsFeature(ctx, hub);
    }

    partial void OnCommandLine(FeatureContext ctx);
    partial void OnCreated(FeatureContext ctx, AgentHub hub);

    /// <summary>Installs our Claude Code hooks into <c>Paths.ClaudeSettingsPath</c>; throws <see cref="HooksConfigException"/> (Russian) for the UI.</summary>
    public static void ConnectClaude(FeatureContext ctx)
    {
        if (!MayTouchClaude(ctx)) return;
        var s = ctx.Settings();
        HooksJsonInstaller.Install(ctx.Paths.ClaudeSettingsPath, AgentHooks.ForClaude(Port(ctx), s.HookToken));
        Log.Info("claude hooks installed into " + ctx.Paths.ClaudeSettingsPath);
        if (!s.ClaudeConnected) { s.ClaudeConnected = true; ctx.Store.Save(s); }
    }

    /// <summary>Removes only our entries from <c>Paths.ClaudeSettingsPath</c>.</summary>
    public static void DisconnectClaude(FeatureContext ctx)
    {
        if (!MayTouchClaude(ctx)) return;
        HooksJsonInstaller.Uninstall(ctx.Paths.ClaudeSettingsPath);
        Log.Info("claude hooks removed from " + ctx.Paths.ClaudeSettingsPath);
        var s = ctx.Settings();
        if (s.ClaudeConnected) { s.ClaudeConnected = false; ctx.Store.Save(s); }
    }

    /// <summary>The hook port: <c>--port</c> wins over settings (same rule as the second-instance call in App).</summary>
    public static int Port(FeatureContext ctx) => ctx.Args.Port ?? ctx.Settings().HookPort;

    /// <summary>Demo never; a sandboxed run only with an explicit <c>--claude-settings</c> (interfaces «App entry»).</summary>
    static bool MayTouchClaude(FeatureContext ctx)
    {
        if (ctx.IsDemo || (ctx.Paths.IsSandboxed && ctx.Args.ClaudeSettings == null))
        {
            Log.Warn("sandboxed run without --claude-settings: the real Claude settings are left alone");
            return false;
        }
        return true;
    }

    /// <summary>Not hidden by the user / a fullscreen app (the window hides itself then).</summary>
    static bool IslandShown(FeatureContext ctx) =>
        ctx.Island is { } w && w.IsVisible
        && !(w.Visual?.Mode == IslandMode.Hidden && ctx.Settings().IdleStyle != IdleStyle.Hidden);
}
