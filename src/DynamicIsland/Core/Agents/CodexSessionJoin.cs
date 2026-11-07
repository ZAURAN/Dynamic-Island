using System.IO;

namespace DynamicIsland.Core.Agents;

/// <summary>
/// One Codex session reaches the hub from two sources: rollout-file events (activity) and the PermissionRequest hook.
/// Codex gives both the same id (hook <c>session_id</c> = root thread id = rollout <c>session_meta.id</c> of a top-level
/// session), so the hub joins them by id. If the ids ever differ, a hook-born session and a file session in the same
/// folder are joined by cwd — only when exactly one candidate fits; two file sessions are never joined.
/// UI thread only, like the hub.
/// </summary>
public sealed class CodexSessionJoin
{
    readonly AgentHub _hub;
    readonly Dictionary<string, string?> _fileCwd = new();   // file session id → its folder
    readonly Dictionary<string, string> _alias = new();      // file session id → the hook-born hub session it joined
    bool _folding;

    public CodexSessionJoin(AgentHub hub)
    {
        _hub = hub;
        hub.Changed += FoldDuplicates;
    }

    /// <summary>A rollout event → the hub, under the id of the session it belongs to.</summary>
    public void ApplyFromFile(AgentEvent e)
    {
        if (e.Cwd != null || !_fileCwd.ContainsKey(e.SessionId)) _fileCwd[e.SessionId] = e.Cwd ?? _fileCwd.GetValueOrDefault(e.SessionId);
        var id = Target(e.SessionId);
        _hub.Apply(id == e.SessionId ? e : e with { SessionId = id });
    }

    string Target(string fileId)
    {
        if (_alias.TryGetValue(fileId, out var joined)) return joined;
        var sessions = _hub.Sessions;
        if (sessions.Any(s => s.Provider == AgentProvider.Codex && s.Id == fileId)) return fileId;
        var hook = HookBorn(sessions).Where(s => SameDir(s.Cwd, _fileCwd[fileId])).ToList();
        return hook.Count == 1 ? _alias[fileId] = hook[0].Id : fileId;
    }

    /// <summary>A hook-born session appeared next to a file session of its folder: the file session folds into it.</summary>
    void FoldDuplicates()
    {
        if (_folding) return;
        var sessions = _hub.Sessions;
        var folded = new List<string>();
        foreach (var hook in HookBorn(sessions).ToList())
        {
            var twins = sessions.Where(s => s.Provider == AgentProvider.Codex && _fileCwd.ContainsKey(s.Id) && !_alias.ContainsKey(s.Id)
                                         && SameDir(s.Cwd, hook.Cwd)).ToList();
            if (twins.Count != 1) continue;
            _alias[twins[0].Id] = hook.Id;
            folded.Add(twins[0].Id);
        }
        _folding = true;
        try
        {
            foreach (var id in folded) _hub.Apply(new AgentEvent(AgentProvider.Codex, id, AgentEventKind.SessionEnd, DateTimeOffset.Now));
        }
        finally { _folding = false; }
    }

    // ponytail: «hook-born» = an id no rollout event used yet; a hook that beats its own file's discovery (< 2 s) by luck could
    // fold another session of the same folder. Codex writes the file before any tool call, so this needs two sessions in one repo.
    IEnumerable<AgentSession> HookBorn(IEnumerable<AgentSession> sessions) =>
        sessions.Where(s => s.Provider == AgentProvider.Codex && s.Cwd != null && !_fileCwd.ContainsKey(s.Id) && !_alias.ContainsValue(s.Id));

    static bool SameDir(string? a, string? b) => a != null && b != null && Normalize(a).Equals(Normalize(b), StringComparison.OrdinalIgnoreCase);

    static string Normalize(string path)
    {
        try { path = Path.GetFullPath(path); } catch { /* keep as given */ }
        return path.Replace('/', '\\').TrimEnd('\\');
    }
}
