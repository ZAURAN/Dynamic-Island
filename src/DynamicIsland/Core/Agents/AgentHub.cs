using System.IO;
using DynamicIsland.Core.Island;

namespace DynamicIsland.Core.Agents;

/// <summary>
/// Agent sessions the island shows, fed by hook / rollout events, plus pending permission requests.
/// UI thread only — not thread-safe (callers marshal to the Dispatcher).
/// </summary>
public sealed class AgentHub
{
    static readonly TimeSpan SilentLimit = TimeSpan.FromMinutes(15), DoneLimit = TimeSpan.FromMinutes(5);

    readonly List<AgentSession> _sessions = new();
    readonly List<string> _ignoredDirs = new();
    readonly HashSet<(AgentProvider, string)> _ignoredSessions = new();
    readonly List<Waiting> _waiting = new();     // arrival order; per session only the first is shown (Pending)

    sealed record Waiting(AgentPermission Request, AgentSession Session, TaskCompletionSource<PermissionDecision> Answer);

    /// <summary>Ordered: waiting for permission, working, waiting for input (and just started), done/error; stable within a group.</summary>
    public IReadOnlyList<AgentSession> Sessions => _sessions.OrderBy(s => Rank(s.State)).ToList();

    public event Action? Changed;
    public event Action<AgentSession>? Completed;          // Stop → the «Готово» peek
    public event Action<AgentPermission>? PermissionRaised;

    public int PresencePriority =>
        _sessions.Any(s => s.State == AgentState.WaitingPermission) ? Priorities.AgentPermission
        : _sessions.Any(s => IsWorking(s.State)) ? Priorities.AgentWorking
        : _sessions.Any(s => s.State is AgentState.WaitingInput or AgentState.Done or AgentState.Error) ? Priorities.AgentDone
        : Priorities.None;

    public static bool IsWorking(AgentState s) => s is AgentState.Thinking or AgentState.RunningTool;

    public void Apply(AgentEvent e)
    {
        if (string.IsNullOrEmpty(e.SessionId)) return;
        var key = (e.Provider, e.SessionId);
        if (_ignoredSessions.Contains(key)) return;
        var s = Find(e.Provider, e.SessionId);
        if (e.Cwd != null && IsIgnoredDir(e.Cwd))
        {
            _ignoredSessions.Add(key);
            if (s != null) { Remove(s); Changed?.Invoke(); }
            return;
        }
        if (e.Kind == AgentEventKind.SessionEnd)
        {
            if (s != null) { Remove(s); Changed?.Invoke(); }
            return;
        }
        if (s == null)
        {
            s = new AgentSession { Id = e.SessionId, Provider = e.Provider, State = AgentState.Starting, TurnStartedAt = e.At };
            _sessions.Add(s);
        }
        if (e.Cwd != null) s.Cwd = e.Cwd;
        if (e.At > s.LastEventAt) s.LastEventAt = e.At;
        bool newTurn = !IsWorking(s.State) && s.State != AgentState.WaitingPermission;
        bool completed = false;

        switch (e.Kind)
        {
            case AgentEventKind.PromptSubmitted:
                Release(s);
                (s.State, s.TurnStartedAt, s.Action, s.LastMessage) = (AgentState.Thinking, e.At, null, null);
                break;
            case AgentEventKind.ToolStarted:
                if (newTurn) s.TurnStartedAt = e.At;
                if (s.Pending == null) s.State = AgentState.RunningTool;
                s.Action = e.Action ?? e.ToolName ?? s.Action;
                break;
            case AgentEventKind.ToolFinished:
                if (newTurn) s.TurnStartedAt = e.At;
                if (s.Pending == null) s.State = AgentState.Thinking;
                break;
            case AgentEventKind.PermissionRequested:
            case AgentEventKind.NeedsPermissionInTerminal:
                if (newTurn) s.TurnStartedAt = e.At;
                s.State = AgentState.WaitingPermission;
                if (e.Action != null) s.Action = e.Action;
                break;
            case AgentEventKind.WaitingInput:
                if (s.Pending == null) s.State = AgentState.WaitingInput;
                break;
            case AgentEventKind.Stopped:
                Release(s);
                (s.State, s.Action, s.LastMessage) = (AgentState.Done, null, e.Message);
                completed = true;
                break;
            case AgentEventKind.Failed:
                Release(s);
                (s.State, s.Action, s.LastMessage) = (AgentState.Error, null, e.Message ?? s.LastMessage);
                break;
            case AgentEventKind.TurnAborted:
                Release(s);
                (s.State, s.Action) = (AgentState.WaitingInput, "Прервано");
                break;
        }
        Changed?.Invoke();
        if (completed) Completed?.Invoke(s);
    }

    /// <summary>
    /// Shows the request (session → WaitingPermission, <see cref="PermissionRaised"/>) and waits for <see cref="Resolve"/>.
    /// Timeout, cancel, the session stopping or ending → <see cref="PermissionDecision.Terminal"/>.
    /// A second request of a session that already shows one waits its turn: it is shown (and raised) once the first is answered.
    /// </summary>
    public async Task<PermissionDecision> RequestPermissionAsync(AgentPermission p, TimeSpan timeout, CancellationToken ct)
    {
        if (_ignoredSessions.Contains((p.Provider, p.SessionId))) return PermissionDecision.Terminal;
        var s = Find(p.Provider, p.SessionId);
        if (s == null)
        {
            s = new AgentSession { Id = p.SessionId, Provider = p.Provider, TurnStartedAt = p.At };
            _sessions.Add(s);
        }
        s.Cwd ??= p.Cwd;
        if (p.At > s.LastEventAt) s.LastEventAt = p.At;
        var answer = new TaskCompletionSource<PermissionDecision>(TaskCreationOptions.RunContinuationsAsynchronously);
        _waiting.Add(new Waiting(p, s, answer));
        if (s.Pending == null) Show(s, p);

        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(timeout);
        // the callback runs on a timer/caller thread: it only completes the task; state changes happen after the await
        using (limit.Token.Register(() => answer.TrySetResult(PermissionDecision.Terminal)))
        {
            var d = await answer.Task;
            Finish(p.RequestId, d);
            return d;
        }
    }

    public void Resolve(string requestId, PermissionDecision d) => Finish(requestId, d);

    /// <summary>Sessions in <paramref name="cwd"/> or below are never shown (the island's own chat workspace).</summary>
    public void IgnoreCwd(string cwd)
    {
        var dir = Normalize(cwd);
        if (dir.Length == 0 || _ignoredDirs.Contains(dir, StringComparer.OrdinalIgnoreCase)) return;
        _ignoredDirs.Add(dir);
        var gone = _sessions.Where(s => s.Cwd != null && IsIgnoredDir(s.Cwd)).ToList();
        foreach (var s in gone) { _ignoredSessions.Add((s.Provider, s.Id)); Remove(s); }
        if (gone.Count > 0) Changed?.Invoke();
    }

    /// <summary>Working/waiting with no event for 15 min → removed (crashed without Stop); Done/Error after 5 min.</summary>
    public void Sweep(DateTimeOffset now)
    {
        var gone = _sessions.Where(s => s.Pending == null &&
            now - s.LastEventAt >= (s.State is AgentState.Done or AgentState.Error ? DoneLimit : SilentLimit)).ToList();
        foreach (var s in gone) Remove(s);
        if (gone.Count > 0) Changed?.Invoke();
    }

    // ───────────────────────────── internals ─────────────────────────────

    static int Rank(AgentState s) => s switch
    {
        AgentState.WaitingPermission => 0,
        AgentState.Thinking or AgentState.RunningTool => 1,
        AgentState.WaitingInput or AgentState.Starting => 2,
        _ => 3,
    };

    AgentSession? Find(AgentProvider provider, string id) => _sessions.Find(s => s.Provider == provider && s.Id == id);

    void Show(AgentSession s, AgentPermission p)
    {
        (s.Pending, s.State, s.Action) = (p, AgentState.WaitingPermission, p.Action);
        Changed?.Invoke();
        PermissionRaised?.Invoke(p);
    }

    void Finish(string requestId, PermissionDecision d)
    {
        int i = _waiting.FindIndex(w => w.Request.RequestId == requestId);
        if (i < 0) return;
        var (_, s, answer) = _waiting[i];
        _waiting.RemoveAt(i);
        answer.TrySetResult(d);
        if (s.Pending?.RequestId != requestId) return;   // a queued one ended: what is on screen stays
        s.Pending = null;
        if (s.State == AgentState.WaitingPermission && _sessions.Contains(s))
            s.State = d switch
            {
                PermissionDecision.Allow => AgentState.RunningTool,
                PermissionDecision.Deny => AgentState.Thinking,
                _ => AgentState.WaitingPermission,   // Terminal: the agent now asks in its terminal
            };
        if (_waiting.Find(w => w.Session == s) is { } next) Show(s, next.Request);   // the next one of this session, freshly
        else Changed?.Invoke();
    }

    /// <summary>Pending requests of a session that moved on are answered «Terminal» (no Changed — the caller raises it).</summary>
    void Release(AgentSession s)
    {
        foreach (var w in _waiting.Where(w => w.Session == s).ToList())
        {
            _waiting.Remove(w);
            w.Answer.TrySetResult(PermissionDecision.Terminal);
        }
        s.Pending = null;
    }

    void Remove(AgentSession s)
    {
        Release(s);
        _sessions.Remove(s);
    }

    bool IsIgnoredDir(string cwd)
    {
        var dir = Normalize(cwd);
        return _ignoredDirs.Any(d => dir.Equals(d, StringComparison.OrdinalIgnoreCase)
                                  || dir.StartsWith(d + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase));
    }

    static string Normalize(string path)
    {
        try { path = Path.GetFullPath(path); } catch { /* keep as given */ }
        return path.Replace('/', '\\').TrimEnd('\\');
    }
}
