using System.Text.Json;

namespace DynamicIsland.Core.Agents;

/// <summary>Hook stdin JSON (Claude Code; Codex uses the same shape) → <see cref="AgentEvent"/>, and our answer to PermissionRequest.</summary>
public static class HookPayloadMapper
{
    /// <summary>null for unknown events or a payload without a session id / event name. Never throws.</summary>
    public static AgentEvent? Map(AgentProvider provider, JsonElement payload, DateTimeOffset now)
    {
        if (payload.ValueKind != JsonValueKind.Object) return null;
        var session = Str(payload, "session_id");
        var name = Str(payload, "hook_event_name");
        if (session == null || name == null) return null;

        var tool = Str(payload, "tool_name");
        string? action = tool == null ? null
            : AgentActions.Describe(tool, payload.TryGetProperty("tool_input", out var input) ? input : default);
        AgentEventKind? kind = name switch
        {
            "SessionStart" => AgentEventKind.SessionStart,
            "UserPromptSubmit" => AgentEventKind.PromptSubmitted,
            "PreToolUse" => AgentEventKind.ToolStarted,
            "PostToolUse" => AgentEventKind.ToolFinished,
            "PermissionRequest" => AgentEventKind.PermissionRequested,
            "Notification" => Str(payload, "notification_type") switch
            {
                "permission_prompt" => AgentEventKind.NeedsPermissionInTerminal,
                "idle_prompt" or "agent_needs_input" => AgentEventKind.WaitingInput,
                _ => null,
            },
            "Stop" => AgentEventKind.Stopped,
            "StopFailure" => AgentEventKind.Failed,
            "SessionEnd" => AgentEventKind.SessionEnd,
            _ => null,
        };
        if (kind == null) return null;

        string? message = kind switch
        {
            AgentEventKind.Stopped => Str(payload, "last_assistant_message"),
            AgentEventKind.Failed => Str(payload, "error") ?? Str(payload, "message"),
            AgentEventKind.NeedsPermissionInTerminal or AgentEventKind.WaitingInput => Str(payload, "message"),
            _ => null,
        };
        return new AgentEvent(provider, session, kind.Value, now, Str(payload, "cwd"), tool, action, message);
    }

    const string AllowJson = """{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}""";
    // message «Отклонено в Dynamic Island», \u-escaped: the body stays ASCII whatever code page the hook shell uses
    const string DenyJson = """{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"Отклонено в Dynamic Island"}}}""";

    /// <summary>Body for the PermissionRequest hook; Terminal → "" (no decision: the agent asks in its terminal as usual).</summary>
    public static string PermissionResponse(PermissionDecision d) => d switch
    {
        PermissionDecision.Allow => AllowJson,
        PermissionDecision.Deny => DenyJson,
        _ => "",
    };

    static string? Str(JsonElement o, string name) =>
        o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String && !string.IsNullOrEmpty(v.GetString()) ? v.GetString() : null;
}
