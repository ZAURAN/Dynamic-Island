using DynamicIsland.Core.Hooks;

namespace DynamicIsland.Core.Agents;

public static partial class AgentHooks
{
    /// <summary>
    /// Only PermissionRequest: activity comes from the rollout files. How Codex 0.160 runs it on Windows
    /// (codex-rs/hooks/src/engine/command_runner.rs, core/src/session/mod.rs): it takes <c>commandWindows</c> (else
    /// <c>command</c>) and starts the session shell — <c>pwsh|powershell.exe -NoProfile -Command &lt;cmd&gt;</c>, the Windows
    /// default — or <c>%COMSPEC% /C "&lt;cmd&gt;"</c> when the session has none. A non-zero exit makes Codex drop the decision
    /// and show a hook error, and cmd.exe has no <c>;</c> separator (curl would take <c>; exit 0</c> for URLs and fail with 7).
    /// So the Windows line goes through <c>cmd.exe /d /c "… &amp; exit /b 0"</c>: the same in PowerShell and in cmd,
    /// stdin passes through to curl, exit is always 0. <c>command</c> stays the PowerShell/sh form for other launchers.
    /// </summary>
    public static IReadOnlyList<HookEntry> ForCodex(int port, string token)
    {
        string url = $"http://127.0.0.1:{port}/di-hook/codex/{token}";
        string windows = $"cmd.exe /d /c \"curl.exe -s --connect-timeout 1 -m {PermissionCurlSec} --data-binary @- {url} & exit /b 0\"";
        return [new("PermissionRequest", "*", Command(port, token, "codex", PermissionCurlSec), windows, PermissionTimeoutSec)];
    }
}
