using DynamicIsland.Core.Hooks;

namespace DynamicIsland.Core.Agents;

/// <summary>Our hook commands per agent. Partial: Codex (<c>ForCodex</c>) lives in its own file.</summary>
public static partial class AgentHooks
{
    /// <summary>Longest a PermissionRequest hook waits for the island (≥ ApprovalTimeoutSec max 300 + slack).</summary>
    public const int PermissionCurlSec = 320, PermissionTimeoutSec = 330;

    /// <summary>
    /// curl posts the hook's stdin JSON to the island; works the same in Git Bash and PowerShell (the shells Claude Code
    /// uses on Windows). <c>-m</c> bounds the wait, <c>; exit 0</c> keeps Claude Code unaffected when the island is off.
    /// <c>--connect-timeout 1</c>: Windows retries a refused loopback connect for ~2 s — without it «island off» costs 2.2 s
    /// per hook; with it ~1.2 s (a running island completes the handshake in-kernel, instantly, even when busy).
    /// <paramref name="dropReply"/> → <c>-o NUL</c> (the null device for curl in Git Bash and PowerShell alike): stdout stays
    /// empty, so whoever holds the port when the island is off cannot answer the hook for the user (e.g. PreToolUse «allow»).
    /// </summary>
    public static string Command(int port, string token, string provider, int maxSec, bool dropReply = false) =>
        $"curl.exe -s {(dropReply ? "-o NUL " : "")}--connect-timeout 1 -m {maxSec} --data-binary \"@-\" http://127.0.0.1:{port}/di-hook/{provider}/{token} ; exit 0";

    public static IReadOnlyList<HookEntry> ForClaude(int port, string token)
    {
        string quick = Command(port, token, "claude", 2, dropReply: true);    // the island answers these with an empty body anyway
        // matcher only where Claude Code matches tool names; the other events match everything without one
        return
        [
            new("SessionStart", null, quick, null, 5),
            new("UserPromptSubmit", null, quick, null, 5),
            new("PreToolUse", "*", quick, null, 5),
            new("PostToolUse", "*", quick, null, 5),
            new("Notification", null, quick, null, 5),
            new("Stop", null, quick, null, 5),
            new("SessionEnd", null, quick, null, 5),
            new("PermissionRequest", "*", Command(port, token, "claude", PermissionCurlSec), null, PermissionTimeoutSec),
        ];
    }
}
