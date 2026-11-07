using System.Collections.Concurrent;
using System.Diagnostics;
using System.IO;
using System.Text;
using DynamicIsland.Core.Agents;
using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Agents;

/// <summary>Temp <c>codex-home\sessions\2026\11\07\</c> with synthetic rollout files written the way Codex does (append, handle kept open).</summary>
public sealed class CodexRolloutWatcherTests : IDisposable
{
    readonly string _home = Path.Combine(Path.GetTempPath(), "di-codex-watch-" + Guid.NewGuid().ToString("N"));
    readonly string _day;
    readonly ConcurrentQueue<AgentEvent> _events = new();
    readonly CodexRolloutWatcher _watcher;
    readonly List<FileStream> _open = new();

    public CodexRolloutWatcherTests()
    {
        _day = Path.Combine(_home, "sessions", "2026", "11", "07");
        Directory.CreateDirectory(_day);
        _watcher = new CodexRolloutWatcher(_home, _events.Enqueue);
    }

    public void Dispose()
    {
        _watcher.Stop();
        foreach (var f in _open) f.Dispose();
        try { Directory.Delete(_home, true); } catch { }
    }

    static string Ts(DateTimeOffset t) => t.UtcDateTime.ToString("yyyy-MM-ddTHH:mm:ss.fffZ");

    static string Meta(string id, string cwd, DateTimeOffset at, string source = "\"cli\"") =>
        $$"""{"timestamp":"{{Ts(at)}}","ordinal":0,"type":"session_meta","payload":{"id":"{{id}}","session_id":"{{id}}","cwd":{{System.Text.Json.JsonSerializer.Serialize(cwd)}},"originator":"codex_cli_rs","cli_version":"0.160.0","source":{{source}},"base_instructions":{"text":"synthetic"} } }""";

    static string Event(string type, DateTimeOffset at, string extra = "") =>
        $$"""{"timestamp":"{{Ts(at)}}","ordinal":1,"type":"event_msg","payload":{"type":"{{type}}"{{extra}} } }""";

    static string Call(string cmd, DateTimeOffset at) =>
        $$"""{"timestamp":"{{Ts(at)}}","ordinal":2,"type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":{{System.Text.Json.JsonSerializer.Serialize("{\"cmd\":\"" + cmd + "\"}")}},"call_id":"c1"} }""";

    static string Filler(DateTimeOffset at) =>
        $$"""{"timestamp":"{{Ts(at)}}","ordinal":3,"type":"event_msg","payload":{"type":"token_count","info":{"pad":"{{new string('x', 900)}}"} } }""";

    string PathFor(string id) => Path.Combine(_day, $"rollout-2026-11-07T10-00-00-{id}.jsonl");

    /// <summary>Codex keeps the rollout open and appends; the directory listing of such a file lags — the watcher must not rely on it.</summary>
    FileStream Open(string id)
    {
        var fs = new FileStream(PathFor(id), FileMode.Append, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
        _open.Add(fs);
        return fs;
    }

    static void Append(FileStream fs, string text)
    {
        var bytes = Encoding.UTF8.GetBytes(text);
        fs.Write(bytes);
        fs.Flush();
    }

    List<AgentEvent> Drain()
    {
        var list = new List<AgentEvent>();
        while (_events.TryDequeue(out var e)) list.Add(e);
        return list;
    }

    static string Kinds(IEnumerable<AgentEvent> events) => string.Join(",", events.Select(e => e.Kind));

    async Task<List<AgentEvent>> WaitFor(int count, TimeSpan limit)
    {
        var got = new List<AgentEvent>();
        var sw = Stopwatch.StartNew();
        while (got.Count < count && sw.Elapsed < limit)
        {
            got.AddRange(Drain());
            await Task.Delay(25);
        }
        return got;
    }

    [Fact]
    public async Task A_new_file_is_picked_up_live_with_its_folder()
    {
        _watcher.Start();
        var now = DateTimeOffset.Now;
        var fs = Open("0193a1b2-0000-7000-8000-000000000001");
        Append(fs, Meta("0193a1b2-0000-7000-8000-000000000001", @"C:\Projects\Ракета", now) + "\n");
        Append(fs, Event("task_started", now, ",\"turn_id\":\"t1\"") + "\n");

        var got = await WaitFor(2, TimeSpan.FromSeconds(6));
        Assert.Equal("SessionStart,PromptSubmitted", Kinds(got));
        Assert.All(got, e => Assert.Equal(("0193a1b2-0000-7000-8000-000000000001", AgentProvider.Codex), (e.SessionId, e.Provider)));
        Assert.Equal(@"C:\Projects\Ракета", got[0].Cwd);
    }

    [Fact]
    public void Appended_lines_come_one_by_one_and_a_partial_line_waits_for_its_end()
    {
        var now = DateTimeOffset.Now;
        var fs = Open("s-partial");
        Append(fs, Meta("s-partial", @"C:\p", now) + "\n");
        _watcher.Start();
        _watcher.Poll();
        Assert.Equal("SessionStart", Kinds(Drain()));

        Append(fs, Event("task_started", now) + "\n");
        _watcher.Poll();
        Assert.Equal("PromptSubmitted", Kinds(Drain()));

        var call = Call("dotnet test", now);
        Append(fs, call[..40]);
        _watcher.Poll();
        Assert.Empty(Drain());

        Append(fs, call[40..] + "\n" + Event("task_complete", now, ",\"last_agent_message\":\"Готово «да»\""));
        _watcher.Poll();
        var tool = Assert.Single(Drain());
        Assert.Equal(("ToolStarted", "Запускает dotnet test"), (tool.Kind.ToString(), tool.Action));

        Append(fs, "\n");
        _watcher.Poll();
        var stop = Assert.Single(Drain());
        Assert.Equal((AgentEventKind.Stopped, "Готово «да»"), (stop.Kind, stop.Message));
    }

    [Fact]
    public void Subagents_and_ignored_folders_are_never_shown()
    {
        var now = DateTimeOffset.Now;
        var sub = Open("s-sub");
        Append(sub, Meta("s-sub", @"C:\p", now, """{"subagent":{"thread_spawn":{"parent_thread_id":"s-main","depth":1}}}""") + "\n" + Event("task_started", now) + "\n");
        var chat = Open("s-chat");
        Append(chat, Meta("s-chat", @"C:\Island\local\chat-workspace\sub", now) + "\n" + Event("task_started", now) + "\n");
        _watcher.IgnoreCwd(@"C:\Island\local\chat-workspace");
        _watcher.Start();
        _watcher.Poll();
        Append(sub, Event("task_complete", now) + "\n");
        Append(chat, Event("task_complete", now) + "\n");
        _watcher.Poll();
        Assert.Empty(Drain());
    }

    [Fact]
    public void A_file_quiet_for_15_minutes_is_ignored_until_it_grows_again()
    {
        var old = DateTimeOffset.Now.AddMinutes(-40);
        File.WriteAllText(PathFor("s-old"), Meta("s-old", @"C:\old", old) + "\n" + Event("task_started", old) + "\n" + Event("task_complete", old) + "\n");
        File.SetLastWriteTimeUtc(PathFor("s-old"), old.UtcDateTime.AddMinutes(1));
        _watcher.Start();
        _watcher.Poll();
        Assert.Empty(Drain());

        var now = DateTimeOffset.Now;
        File.AppendAllText(PathFor("s-old"), Event("task_started", now) + "\n");   // `codex resume` appends to the same file
        _watcher.Poll();
        var got = Drain();
        Assert.Equal("SessionStart,PromptSubmitted", Kinds(got));
        Assert.Equal(@"C:\old", got[0].Cwd);
    }

    [Fact]
    public void A_running_session_found_at_start_is_restored_from_the_64_kb_tail_without_old_completions()
    {
        var t = DateTimeOffset.Now.AddMinutes(-6);
        var text = new StringBuilder();
        text.Append(Meta("s-run", @"C:\Projects\Ракета", t)).Append('\n');
        text.Append(Event("task_started", t.AddSeconds(1))).Append('\n');
        text.Append(Event("task_complete", t.AddSeconds(2), ",\"last_agent_message\":\"old\"")).Append('\n');
        for (int i = 0; i < 120; i++) text.Append(Filler(t.AddSeconds(3))).Append('\n');                  // ~110 KB: the start is out of the tail
        text.Append(Event("task_started", t.AddSeconds(4))).Append('\n');
        text.Append(Call("npm test", t.AddSeconds(5))).Append('\n');
        File.WriteAllText(PathFor("s-run"), text.ToString());

        _watcher.Start();
        _watcher.Poll();
        var got = Drain();
        Assert.Equal("SessionStart,PromptSubmitted,ToolStarted", Kinds(got));
        Assert.Equal(@"C:\Projects\Ракета", got[0].Cwd);
        Assert.Equal(t.AddSeconds(4).ToUnixTimeMilliseconds(), got[1].At.ToUnixTimeMilliseconds());   // elapsed counts from the real turn start

        var hub = new AgentHub();
        foreach (var e in got) hub.Apply(e);
        var s = Assert.Single(hub.Sessions);
        Assert.Equal((AgentState.RunningTool, "Запускает npm test", "Ракета"), (s.State, s.Action, s.ProjectName));
    }

    [Fact]
    public void A_finished_session_found_at_start_shows_up_idle_without_a_done_peek()
    {
        var t = DateTimeOffset.Now.AddMinutes(-3);
        File.WriteAllText(PathFor("s-idle"), Meta("s-idle", @"C:\p", t) + "\n" + Event("task_started", t) + "\n"
                                            + Call("ls", t) + "\n" + Event("task_complete", t, ",\"last_agent_message\":\"x\"") + "\n");
        _watcher.Start();
        _watcher.Poll();
        Assert.Equal("SessionStart", Kinds(Drain()));
    }

    [Fact]
    public void A_rewritten_file_is_read_again_from_the_start()
    {
        var now = DateTimeOffset.Now;
        File.WriteAllText(PathFor("s-re"), Meta("s-re", @"C:\p", now) + "\n" + Event("task_started", now) + "\n" + Filler(now) + "\n");
        _watcher.Start();
        _watcher.Poll();
        Assert.Equal("SessionStart,PromptSubmitted", Kinds(Drain()));

        File.WriteAllText(PathFor("s-re"), Meta("s-re", @"C:\q", now) + "\n");
        _watcher.Poll();
        var e = Assert.Single(Drain());
        Assert.Equal((AgentEventKind.SessionStart, @"C:\q"), (e.Kind, e.Cwd));
    }

    [Fact]
    public void A_missing_sessions_folder_is_fine_and_is_found_when_codex_creates_it()
    {
        var watcher = new CodexRolloutWatcher(Path.Combine(_home, "absent"), _events.Enqueue);
        watcher.Start();
        watcher.Poll();
        var dir = Path.Combine(_home, "absent", "sessions", "2026", "11", "07");
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "rollout-2026-11-07T10-00-00-s-late.jsonl"), Meta("s-late", @"C:\p", DateTimeOffset.Now) + "\n");
        watcher.Poll();
        watcher.Stop();
        Assert.Equal("SessionStart", Kinds(Drain()));
    }
}
