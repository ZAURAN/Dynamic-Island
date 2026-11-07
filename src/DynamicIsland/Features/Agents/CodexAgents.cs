using System.IO;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Hooks;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Agents;

/// <summary>
/// Codex half of the agents module: activity from the rollout files (works with no setup), answers to permissions via an
/// opt-in PermissionRequest hook in <c>&lt;CODEX_HOME&gt;\hooks.json</c>. <c>config.toml</c> (and the user's <c>notify</c>) is
/// never opened for writing; the hook's trust (<c>/hooks</c> in Codex) is the user's to give.
/// </summary>
public sealed partial class AgentsModule
{
    /// <summary>Shown once after connecting (settings, ticket 07) and logged by <c>--connect-codex</c>.</summary>
    public const string CodexTrustHint =
        "В Codex один раз выполните /hooks и доверьте хук Dynamic Island. Пока хук не доверен, Codex спрашивает разрешения как обычно, в терминале.";

    partial void OnCommandLine(FeatureContext ctx)
    {
        try
        {
            if (ctx.Args.DisconnectAll) DisconnectCodex(ctx);
            else if (ctx.Args.ConnectCodex) ConnectCodex(ctx);
        }
        catch (HooksConfigException ex) { Log.Warn(ex, "codex hooks: " + ex.Message); }
    }

    /// <summary>The rollout watcher reads while the «Агенты» toggle is on; demo seeds a Codex row instead of reading.</summary>
    partial void OnCreated(FeatureContext ctx, AgentHub hub)
    {
        if (ctx.IsDemo)
        {
            if (ctx.Args.Demo == "agents") SeedDemo(hub);
            return;
        }
        var join = new CodexSessionJoin(hub);
        var watcher = new CodexRolloutWatcher(ctx.Paths.CodexHome, e => ctx.Ui.InvokeAsync(() =>
        {
            try { join.ApplyFromFile(e); }
            catch (Exception ex) { Log.Error(ex, "codex event"); }
        }));
        watcher.IgnoreCwd(ctx.Paths.ChatWorkspace);
        void Sync()
        {
            if (ctx.Settings().Features.Agents) watcher.Start();
            else watcher.Stop();
        }
        ctx.Store.Changed += _ => Sync();
        Sync();
    }

    static void SeedDemo(AgentHub hub)
    {
        var now = DateTimeOffset.Now;
        const string id = "demo-codex";
        hub.Apply(new AgentEvent(AgentProvider.Codex, id, AgentEventKind.SessionStart, now.AddSeconds(-200), @"C:\Projects\billing"));
        hub.Apply(new AgentEvent(AgentProvider.Codex, id, AgentEventKind.PromptSubmitted, now.AddSeconds(-71)));
        hub.Apply(new AgentEvent(AgentProvider.Codex, id, AgentEventKind.ToolStarted, now.AddSeconds(-2), ToolName: "exec_command", Action: "Запускает cargo test"));
    }

    public static string CodexHooksPath(FeatureContext ctx) => Path.Combine(ctx.Paths.CodexHome, "hooks.json");

    /// <summary>Installs our PermissionRequest hook into <c>&lt;CodexHome&gt;\hooks.json</c>; throws <see cref="HooksConfigException"/> (Russian).</summary>
    public static void ConnectCodex(FeatureContext ctx)
    {
        if (!MayTouchCodex(ctx)) return;
        var s = ctx.Settings();
        var path = CodexHooksPath(ctx);
        HooksJsonInstaller.Install(path, AgentHooks.ForCodex(Port(ctx), s.HookToken));
        Log.Info("codex hooks installed into " + path + " — the user must trust them in Codex (/hooks)");
        if (!s.CodexApprovalsConnected) { s.CodexApprovalsConnected = true; ctx.Store.Save(s); }
    }

    /// <summary>Removes only our entries from <c>&lt;CodexHome&gt;\hooks.json</c>.</summary>
    public static void DisconnectCodex(FeatureContext ctx)
    {
        if (!MayTouchCodex(ctx)) return;
        var path = CodexHooksPath(ctx);
        HooksJsonInstaller.Uninstall(path);
        Log.Info("codex hooks removed from " + path);
        var s = ctx.Settings();
        if (s.CodexApprovalsConnected) { s.CodexApprovalsConnected = false; ctx.Store.Save(s); }
    }

    /// <summary>Demo never; a sandboxed run only with an explicit <c>--codex-home</c> (interfaces «App entry»).</summary>
    static bool MayTouchCodex(FeatureContext ctx)
    {
        if (ctx.IsDemo || (ctx.Paths.IsSandboxed && ctx.Args.CodexHome == null))
        {
            Log.Warn("sandboxed run without --codex-home: the real Codex config is left alone");
            return false;
        }
        return true;
    }
}
