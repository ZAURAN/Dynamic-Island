using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using DynamicIsland.Core.Agents;

namespace DynamicIsland.Platform;

/// <summary>
/// Codex activity from <c>&lt;CODEX_HOME&gt;\sessions\**\rollout-*.jsonl</c> — read only, nothing to set up.
/// FileSystemWatcher for speed plus a 2 s poll for correctness. A file seen for the first time: line 1 (<c>session_meta</c>)
/// gives id and folder (subagents and ignored folders are skipped for good), then the last 64 KB restore the state —
/// an open turn is replayed, a turn closed before <see cref="Start"/> is not (no stale «Готово»). After that only
/// appended bytes are read; a partial last line waits for its newline. Files not written for 15 min are left alone until
/// they grow again (<c>codex resume</c> appends to the old file).
/// <c>onEvent</c> runs on a worker thread under the watcher's lock — the caller marshals, and must not block.
/// </summary>
public sealed class CodexRolloutWatcher
{
    static readonly TimeSpan PollEvery = TimeSpan.FromSeconds(2), Quiet = TimeSpan.FromMinutes(15);
    const int TailBytes = 64 * 1024, MaxMetaBytes = 1024 * 1024, MaxCatchUp = 4 * 1024 * 1024;
    static readonly Regex IdInName = new(@"([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\.jsonl$");

    readonly string _sessions;
    readonly Action<AgentEvent> _onEvent;
    readonly Func<DateTimeOffset> _now;
    readonly object _gate = new();
    readonly Dictionary<string, FileState> _files = new(StringComparer.OrdinalIgnoreCase);
    readonly List<string> _ignored = new();
    FileSystemWatcher? _fsw;
    Timer? _timer;
    DateTimeOffset _startedAt;
    bool _running, _reported;

    sealed class FileState
    {
        public long Offset = -1;          // bytes consumed (end of the last complete line); -1 = not read yet → restore from the tail
        public string? SessionId;         // null until line 1 was read
        public bool Skip;                 // subagent / ignored folder / unreadable: never shown
    }

    public CodexRolloutWatcher(string codexHome, Action<AgentEvent> onEvent) : this(codexHome, onEvent, () => DateTimeOffset.Now) { }

    public CodexRolloutWatcher(string codexHome, Action<AgentEvent> onEvent, Func<DateTimeOffset> now)
    {
        _sessions = Path.Combine(codexHome, "sessions");
        _onEvent = onEvent;
        _now = now;
    }

    /// <summary>Sessions in <paramref name="dir"/> or below are never read (the island's own chat workspace).</summary>
    public void IgnoreCwd(string dir)
    {
        lock (_gate) _ignored.Add(Normalize(dir));
    }

    public void Start()
    {
        lock (_gate)
        {
            if (_running) return;
            _running = true;
            _startedAt = _now();
            _files.Clear();
            _reported = false;
            Log.Info("codex watcher: " + _sessions);
            _timer = new Timer(_ => Poll(), null, TimeSpan.Zero, PollEvery);
        }
    }

    public void Stop()
    {
        lock (_gate)
        {
            if (!_running) return;
            _running = false;
            _timer?.Dispose();
            _timer = null;
            _fsw?.Dispose();
            _fsw = null;
            _files.Clear();
        }
    }

    /// <summary>One pass over the sessions folder (the timer runs it every 2 s; tests call it directly).</summary>
    public void Poll()
    {
        lock (_gate)
        {
            if (!_running) return;
            try
            {
                if (!Directory.Exists(_sessions)) return;
                Watch();
                // ponytail: one FileInfo per rollout file per poll (196 real files ≈ 10 ms every 2 s); prune by date folder if it grows to thousands
                int count = 0;
                foreach (var path in Directory.EnumerateFiles(_sessions, "rollout-*.jsonl", new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true }))
                {
                    Process(path);
                    count++;
                }
                if (!_reported)
                {
                    _reported = true;
                    Log.Info($"codex watcher: {count} rollout files, {_files.Values.Count(f => f.SessionId != null && !f.Skip)} recent session(s)");
                }
            }
            catch (Exception ex) { Log.Warn(ex, "codex watcher poll"); }
        }
    }

    void Watch()
    {
        if (_fsw != null) return;
        try
        {
            var fsw = new FileSystemWatcher(_sessions, "rollout-*.jsonl")
            {
                IncludeSubdirectories = true, InternalBufferSize = 64 * 1024,
                NotifyFilter = NotifyFilters.FileName | NotifyFilters.Size | NotifyFilters.LastWrite,
            };
            fsw.Created += OnChanged;
            fsw.Changed += OnChanged;
            fsw.Error += (_, e) => Log.Warn(e.GetException(), "codex watcher: events lost, the poll catches up");
            fsw.EnableRaisingEvents = true;
            _fsw = fsw;
        }
        catch (Exception ex) { Log.Warn(ex, "codex watcher: no FileSystemWatcher, polling only"); }
    }

    void OnChanged(object sender, FileSystemEventArgs e)
    {
        lock (_gate)
        {
            if (!_running) return;
            try { Process(e.FullPath); }
            catch (Exception ex) { Log.Warn(ex, "codex watcher event"); }
        }
    }

    // ───────────────────────────── one file ─────────────────────────────

    void Process(string path)
    {
        // FileInfo asks the file itself; a directory listing shows stale size/time while Codex holds the file open
        var info = new FileInfo(path);
        if (!info.Exists) { _files.Remove(path); return; }
        long length = info.Length;
        if (_files.TryGetValue(path, out var st))
        {
            if (st.Skip) return;
            if (length == st.Offset) return;
            if (length < st.Offset) { _files.Remove(path); st = null; }     // rewritten: start over
        }
        if (st == null)
        {
            st = new FileState();
            _files[path] = st;
            if (_now() - new DateTimeOffset(info.LastWriteTimeUtc) > Quiet) { st.Offset = length; return; }   // quiet: wait for growth
        }

        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            length = fs.Length;
            long metaEnd = 0;
            if (st.SessionId == null && !ReadHead(path, fs, st, info, out metaEnd)) return;
            if (st.Skip) return;

            bool restore = st.Offset < 0;
            long from = restore ? Math.Max(metaEnd, length - TailBytes) : st.Offset;
            if (!restore && length - from > MaxCatchUp) { from = length - TailBytes; restore = true; }
            var (lines, consumedTo) = ReadLines(fs, from, length, dropFirst: from > metaEnd && (restore || from != st.Offset));
            st.Offset = consumedTo;

            var events = lines.Select(l => CodexRolloutParser.Parse(l, st.SessionId!, _now())).OfType<AgentEvent>().ToList();
            foreach (var e in restore ? Restore(events) : events) _onEvent(e);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            // locked for a moment or gone; the next poll tries again
        }
    }

    /// <summary>Line 1 → session id, folder, skip; emits SessionStart. false = line 1 isn't complete yet.</summary>
    bool ReadHead(string path, FileStream fs, FileState st, FileInfo info, out long metaEnd)
    {
        metaEnd = 0;
        var head = new byte[Math.Min(fs.Length, MaxMetaBytes)];
        fs.Position = 0;
        fs.ReadExactly(head);
        int nl = Array.IndexOf(head, (byte)'\n');
        if (nl < 0)
        {
            if (head.Length < MaxMetaBytes) return false;
            st.Skip = true;
            Log.Warn("codex watcher: no line break in the first 1 MB, skipped " + Path.GetFileName(path));
            return true;
        }
        var line = Encoding.UTF8.GetString(head, 0, nl).TrimEnd('\r');
        var meta = CodexRolloutParser.ReadMeta(line);
        if (meta == null)                          // not a session_meta first line: id from the name, read everything
        {
            st.SessionId = IdInName.Match(path) is { Success: true } m ? m.Groups[1].Value : Path.GetFileNameWithoutExtension(path);
            return true;
        }
        st.SessionId = meta.Id;
        metaEnd = nl + 1;
        if (meta.IsSubagent || (meta.Cwd != null && IsIgnored(meta.Cwd))) { st.Skip = true; return true; }
        if (st.Offset > metaEnd) metaEnd = st.Offset;    // a quiet file that grew: everything after the old end is new
        if (CodexRolloutParser.Parse(line, meta.Id, _now()) is { } start)
            _onEvent(start with { At = new DateTimeOffset(info.LastWriteTimeUtc) });   // «seen now»: the hub's sweep counts from here
        Log.Info($"codex session {Short(meta.Id)} in {Path.GetFileName(meta.Cwd?.TrimEnd('\\', '/')) ?? "?"}");
        return true;
    }

    /// <summary>Complete lines of [from, to); the bytes after the last newline are left for next time.</summary>
    static (List<string> Lines, long ConsumedTo) ReadLines(FileStream fs, long from, long to, bool dropFirst)
    {
        var lines = new List<string>();
        if (to <= from) return (lines, from);
        var bytes = new byte[to - from];
        fs.Position = from;
        fs.ReadExactly(bytes);
        int start = 0;
        if (dropFirst)                                  // landed mid-line: that line is incomplete for us
        {
            int first = Array.IndexOf(bytes, (byte)'\n');
            if (first < 0) return (lines, from);
            start = first + 1;
        }
        int last = start;
        for (int i = start; i < bytes.Length; i++)
        {
            if (bytes[i] != '\n') continue;
            var line = Encoding.UTF8.GetString(bytes, last, i - last).TrimEnd('\r');
            if (line.Length > 0) lines.Add(line);
            last = i + 1;
        }
        return (lines, from + last);
    }

    /// <summary>
    /// Events read on discovery: those after <see cref="Start"/> are news and replayed; the older ones only say whether a turn
    /// is still open — then its start and the latest tool event are replayed, a closed turn adds nothing.
    /// </summary>
    IEnumerable<AgentEvent> Restore(List<AgentEvent> events)
    {
        var old = events.Where(e => e.At < _startedAt).ToList();
        int boundary = old.FindLastIndex(e => e.Kind is AgentEventKind.PromptSubmitted or AgentEventKind.Stopped
                                                    or AgentEventKind.Failed or AgentEventKind.TurnAborted);
        if (boundary < 0 || old[boundary].Kind == AgentEventKind.PromptSubmitted)
        {
            if (boundary >= 0) yield return old[boundary];
            var tool = old.Skip(boundary + 1).LastOrDefault(e => e.Kind is AgentEventKind.ToolStarted or AgentEventKind.ToolFinished);
            if (tool != null) yield return tool;
        }
        foreach (var e in events.Where(e => e.At >= _startedAt)) yield return e;
    }

    bool IsIgnored(string cwd)
    {
        var dir = Normalize(cwd);
        return _ignored.Any(d => dir.Equals(d, StringComparison.OrdinalIgnoreCase)
                              || dir.StartsWith(d + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase));
    }

    static string Normalize(string path)
    {
        try { path = Path.GetFullPath(path); } catch { /* keep as given */ }
        return path.Replace('/', '\\').TrimEnd('\\');
    }

    static string Short(string id) => id.Length > 8 ? id[..8] : id;
}
