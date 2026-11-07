using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Island;

namespace DynamicIsland.Tests.Agents;

public sealed class AgentHubTests
{
    static readonly DateTimeOffset T0 = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    readonly AgentHub _hub = new();

    void Send(string id, AgentEventKind kind, double atSec = 0, string? cwd = "C:\\dev\\app", string? action = null, string? message = null) =>
        _hub.Apply(new AgentEvent(AgentProvider.Claude, id, kind, T0.AddSeconds(atSec), cwd, Action: action, Message: message));

    AgentSession Only => Assert.Single(_hub.Sessions);

    static AgentPermission Permission(string id, string request = "r1") =>
        new(request, AgentProvider.Claude, id, "Bash", "Запускает npm test", T0);

    [Fact]
    public void A_turn_moves_through_the_states()
    {
        var completed = new List<AgentSession>();
        _hub.Completed += completed.Add;
        int changes = 0;
        _hub.Changed += () => changes++;

        Send("a", AgentEventKind.SessionStart);
        Assert.Equal(AgentState.Starting, Only.State);
        Assert.Equal("app", Only.ProjectName);

        Send("a", AgentEventKind.PromptSubmitted, 5);
        Assert.Equal(AgentState.Thinking, Only.State);
        Assert.Equal(T0.AddSeconds(5), Only.TurnStartedAt);

        Send("a", AgentEventKind.ToolStarted, 6, action: "Правит App.cs");
        Assert.Equal((AgentState.RunningTool, "Правит App.cs"), (Only.State, Only.Action));

        Send("a", AgentEventKind.ToolFinished, 7);
        Assert.Equal(AgentState.Thinking, Only.State);

        Send("a", AgentEventKind.Stopped, 9, message: "Готово, всё зелёное");
        Assert.Equal((AgentState.Done, "Готово, всё зелёное"), (Only.State, Only.LastMessage));
        Assert.Same(Only, Assert.Single(completed));

        Send("a", AgentEventKind.WaitingInput, 70);
        Assert.Equal(AgentState.WaitingInput, Only.State);
        Assert.Equal(T0.AddSeconds(70), Only.LastEventAt);

        Send("a", AgentEventKind.SessionEnd, 80);
        Assert.Empty(_hub.Sessions);
        Assert.Equal(7, changes);
    }

    [Fact]
    public void Sessions_are_ordered_permission_working_input_done_and_drive_presence()
    {
        Send("done", AgentEventKind.Stopped, 1);
        Assert.Equal(Priorities.AgentDone, _hub.PresencePriority);
        Send("input", AgentEventKind.WaitingInput, 2, cwd: "C:\\dev\\b");
        Send("work", AgentEventKind.ToolStarted, 3, cwd: "C:\\dev\\c");
        Assert.Equal(Priorities.AgentWorking, _hub.PresencePriority);
        Send("perm", AgentEventKind.NeedsPermissionInTerminal, 4, cwd: "C:\\dev\\d");

        Assert.Equal(["perm", "work", "input", "done"], _hub.Sessions.Select(s => s.Id));
        Assert.Equal(Priorities.AgentPermission, _hub.PresencePriority);
        Assert.Equal(AgentState.WaitingPermission, _hub.Sessions[0].State);
    }

    [Fact]
    public void No_sessions_no_presence() => Assert.Equal(Priorities.None, _hub.PresencePriority);

    [Fact]
    public async Task Permission_resolved_by_the_user_reaches_the_caller()
    {
        Send("a", AgentEventKind.ToolStarted, 1);
        AgentPermission? raised = null;
        _hub.PermissionRaised += p => raised = p;

        var task = _hub.RequestPermissionAsync(Permission("a"), TimeSpan.FromMinutes(1), CancellationToken.None);
        Assert.False(task.IsCompleted);
        Assert.Equal("r1", raised?.RequestId);
        Assert.Equal(AgentState.WaitingPermission, Only.State);
        Assert.Equal("r1", Only.Pending?.RequestId);

        _hub.Resolve("r1", PermissionDecision.Allow);
        Assert.Equal(PermissionDecision.Allow, await task.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Null(Only.Pending);
        Assert.Equal(AgentState.RunningTool, Only.State);
    }

    [Fact]
    public async Task A_second_request_of_the_same_session_waits_and_shows_only_after_the_first_is_answered()
    {
        // parallel subagents of one Claude Code session: B arrives while A is on screen
        Send("a", AgentEventKind.ToolStarted, 1);
        var raised = new List<string>();
        _hub.PermissionRaised += p => raised.Add(p.RequestId);

        var a = _hub.RequestPermissionAsync(Permission("a", "rA"), TimeSpan.FromMinutes(1), CancellationToken.None);
        var b = _hub.RequestPermissionAsync(Permission("a", "rB") with { Action = "Правит B.cs" }, TimeSpan.FromMinutes(1), CancellationToken.None);
        Assert.Equal("rA", Only.Pending?.RequestId);                  // B never replaces what the user is reading
        Assert.Equal("Запускает npm test", Only.Action);
        Assert.Equal(["rA"], raised);

        _hub.Resolve("rA", PermissionDecision.Allow);
        Assert.Equal(PermissionDecision.Allow, await a.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.False(b.IsCompleted);
        Assert.Equal("rB", Only.Pending?.RequestId);                  // now B, raised anew: its own peek and its own 0.4 s
        Assert.Equal((AgentState.WaitingPermission, "Правит B.cs"), (Only.State, Only.Action));
        Assert.Equal(["rA", "rB"], raised);

        _hub.Resolve("rB", PermissionDecision.Deny);
        Assert.Equal(PermissionDecision.Deny, await b.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Null(Only.Pending);
    }

    [Fact]
    public async Task A_queued_request_that_times_out_goes_to_the_terminal_without_touching_the_shown_one()
    {
        var a = _hub.RequestPermissionAsync(Permission("a", "rA"), TimeSpan.FromMinutes(1), CancellationToken.None);
        var b = _hub.RequestPermissionAsync(Permission("a", "rB"), TimeSpan.FromMilliseconds(80), CancellationToken.None);
        Assert.Equal(PermissionDecision.Terminal, await b.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Equal("rA", Only.Pending?.RequestId);

        _hub.Resolve("rA", PermissionDecision.Allow);
        Assert.Equal(PermissionDecision.Allow, await a.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Null(Only.Pending);                                     // B is gone, nothing to show
    }

    [Fact]
    public async Task Permission_falls_back_to_terminal_on_timeout()
    {
        var task = _hub.RequestPermissionAsync(Permission("a"), TimeSpan.FromMilliseconds(80), CancellationToken.None);
        Assert.Equal(PermissionDecision.Terminal, await task.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Null(Only.Pending);
        Assert.Equal(AgentState.WaitingPermission, Only.State);     // Claude Code now asks in its terminal
        _hub.Resolve("r1", PermissionDecision.Allow);                // too late: ignored
        Assert.Null(Only.Pending);
    }

    [Fact]
    public async Task Permission_falls_back_to_terminal_on_cancel()
    {
        using var cts = new CancellationTokenSource();
        var task = _hub.RequestPermissionAsync(Permission("a"), TimeSpan.FromMinutes(1), cts.Token);
        cts.Cancel();
        Assert.Equal(PermissionDecision.Terminal, await task.WaitAsync(TimeSpan.FromSeconds(5)));
    }

    [Fact]
    public async Task Stop_while_waiting_releases_the_request()
    {
        var task = _hub.RequestPermissionAsync(Permission("a"), TimeSpan.FromMinutes(1), CancellationToken.None);
        Send("a", AgentEventKind.Stopped, 2);
        Assert.Equal(PermissionDecision.Terminal, await task.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.Equal(AgentState.Done, Only.State);
        Assert.Null(Only.Pending);
    }

    [Fact]
    public void Sweep_drops_silent_sessions_after_15_minutes_and_done_after_5()
    {
        Send("work", AgentEventKind.ToolStarted, 0);
        Send("input", AgentEventKind.WaitingInput, 0, cwd: "C:\\b");
        Send("done", AgentEventKind.Stopped, 0, cwd: "C:\\c");

        _hub.Sweep(T0.AddMinutes(4.9));
        Assert.Equal(3, _hub.Sessions.Count);
        _hub.Sweep(T0.AddMinutes(5));
        Assert.Equal(["work", "input"], _hub.Sessions.Select(s => s.Id));
        _hub.Sweep(T0.AddMinutes(14.9));
        Assert.Equal(2, _hub.Sessions.Count);
        _hub.Sweep(T0.AddMinutes(15));
        Assert.Empty(_hub.Sessions);
    }

    [Fact]
    public async Task Sessions_in_an_ignored_folder_never_appear()
    {
        _hub.IgnoreCwd("C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace\\");
        Send("chat", AgentEventKind.SessionStart, 0, cwd: "c:\\users\\me\\appdata\\local\\dynamicisland\\Chat-Workspace");
        Send("chat", AgentEventKind.PromptSubmitted, 1, cwd: null);           // later events without cwd stay hidden
        Send("sub", AgentEventKind.ToolStarted, 1, cwd: "C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace\\x");
        Send("near", AgentEventKind.ToolStarted, 1, cwd: "C:\\Users\\me\\AppData\\Local\\DynamicIsland\\chat-workspace2");

        Assert.Equal("near", Only.Id);
        var d = await _hub.RequestPermissionAsync(Permission("chat"), TimeSpan.FromMinutes(1), CancellationToken.None);
        Assert.Equal(PermissionDecision.Terminal, d);
        Assert.Equal("near", Only.Id);
    }

    [Fact]
    public void Ignoring_a_folder_removes_sessions_already_there()
    {
        Send("a", AgentEventKind.ToolStarted, 0, cwd: "D:\\work\\ws");
        _hub.IgnoreCwd("D:\\work\\ws");
        Assert.Empty(_hub.Sessions);
    }

    [Fact]
    public void Same_id_from_two_providers_are_two_sessions()
    {
        Send("x", AgentEventKind.ToolStarted);
        _hub.Apply(new AgentEvent(AgentProvider.Codex, "x", AgentEventKind.ToolStarted, T0, "C:\\dev\\app"));
        Assert.Equal(2, _hub.Sessions.Count);
    }
}
