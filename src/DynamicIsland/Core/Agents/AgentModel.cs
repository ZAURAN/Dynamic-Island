using System.IO;

namespace DynamicIsland.Core.Agents;

public enum AgentProvider { Claude, Codex }

public enum AgentState { Starting, Thinking, RunningTool, WaitingPermission, WaitingInput, Done, Error }

public enum AgentEventKind
{
    SessionStart, PromptSubmitted, ToolStarted, ToolFinished, PermissionRequested,
    NeedsPermissionInTerminal, WaitingInput, Stopped, Failed, TurnAborted, SessionEnd,
}

/// <summary>One thing an agent did. <c>Action</c> is the Russian summary (see <see cref="AgentActions"/>).</summary>
public sealed record AgentEvent(AgentProvider Provider, string SessionId, AgentEventKind Kind, DateTimeOffset At,
    string? Cwd = null, string? ToolName = null, string? Action = null, string? Message = null);

/// <summary>A running Claude Code / Codex session as the island tracks it. Mutated by <see cref="AgentHub"/> only.</summary>
public sealed class AgentSession
{
    public string Id { get; set; } = "";
    public AgentProvider Provider { get; set; }
    public string? Cwd { get; set; }

    /// <summary>Folder name of <see cref="Cwd"/>, else «Сессия».</summary>
    public string ProjectName
    {
        get
        {
            var name = string.IsNullOrWhiteSpace(Cwd) ? "" : Path.GetFileName(Cwd.TrimEnd('\\', '/'));
            return string.IsNullOrEmpty(name) ? "Сессия" : name;
        }
    }

    public AgentState State { get; set; }
    public string? Action { get; set; }
    public DateTimeOffset TurnStartedAt { get; set; }
    public DateTimeOffset LastEventAt { get; set; }
    public string? LastMessage { get; set; }
    public AgentPermission? Pending { get; set; }
}

/// <summary><c>Cwd</c> (from the hook payload) names a session the permission creates; Codex sessions are also joined by it.</summary>
public sealed record AgentPermission(string RequestId, AgentProvider Provider, string SessionId,
                                     string ToolName, string Action, DateTimeOffset At, string? Cwd = null);

public enum PermissionDecision { Allow, Deny, Terminal }
