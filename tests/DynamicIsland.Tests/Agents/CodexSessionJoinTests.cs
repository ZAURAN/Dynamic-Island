using DynamicIsland.Core.Agents;

namespace DynamicIsland.Tests.Agents;

/// <summary>One Codex session, two sources: rollout file events and the PermissionRequest hook — never two rows.</summary>
public sealed class CodexSessionJoinTests
{
    const string Repo = @"C:\Projects\Ракета", Other = @"C:\Projects\api";
    static readonly DateTimeOffset T0 = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    readonly AgentHub _hub = new();
    readonly CodexSessionJoin _join;

    public CodexSessionJoinTests() => _join = new CodexSessionJoin(_hub);

    void File(string id, AgentEventKind kind, double sec, string? cwd = null, string? action = null) =>
        _join.ApplyFromFile(new AgentEvent(AgentProvider.Codex, id, kind, T0.AddSeconds(sec), cwd, Action: action));

    Task<PermissionDecision> Hook(string id, string? cwd, double sec, string request = "r1") =>
        _hub.RequestPermissionAsync(new AgentPermission(request, AgentProvider.Codex, id, "Bash", "Запускает npm test", T0.AddSeconds(sec), cwd),
                                    TimeSpan.FromMinutes(5), CancellationToken.None);

    [Fact]
    public void A_permission_born_session_is_named_by_the_hook_cwd()
    {
        _ = Hook("h1", Repo, 1);
        Assert.Equal("Ракета", Assert.Single(_hub.Sessions).ProjectName);
    }

    [Fact]
    public void Same_id_from_file_and_hook_is_one_session()
    {
        File("s1", AgentEventKind.SessionStart, 0, Repo);
        File("s1", AgentEventKind.PromptSubmitted, 1);
        _ = Hook("s1", Repo, 2);
        var s = Assert.Single(_hub.Sessions);
        Assert.Equal((AgentState.WaitingPermission, "Ракета"), (s.State, s.ProjectName));
        Assert.NotNull(s.Pending);
    }

    [Fact]
    public void Hook_with_another_id_folds_the_file_session_of_the_same_folder_into_it()
    {
        File("file-1", AgentEventKind.SessionStart, 0, Repo);
        File("file-1", AgentEventKind.PromptSubmitted, 1);
        File("other", AgentEventKind.SessionStart, 0, Other);
        _ = Hook("hook-1", Repo, 2);

        Assert.Equal(2, _hub.Sessions.Count);
        var s = _hub.Sessions.Single(x => x.Cwd == Repo);
        Assert.Equal(("hook-1", AgentState.WaitingPermission), (s.Id, s.State));

        _hub.Resolve("r1", PermissionDecision.Allow);
        File("file-1", AgentEventKind.ToolFinished, 3, action: "Запускает npm test");
        File("file-1", AgentEventKind.Stopped, 4);
        Assert.Equal(2, _hub.Sessions.Count);
        Assert.Equal(AgentState.Done, _hub.Sessions.Single(x => x.Cwd == Repo).State);
    }

    [Fact]
    public void File_with_another_id_joins_the_hook_session_of_the_same_folder()
    {
        _ = Hook("hook-1", Repo, 1);
        File("file-1", AgentEventKind.SessionStart, 2, Repo);
        File("file-1", AgentEventKind.ToolStarted, 3, action: "Запускает npm test");

        var s = Assert.Single(_hub.Sessions);
        Assert.Equal("hook-1", s.Id);
        Assert.NotNull(s.Pending);
    }

    [Fact]
    public void Two_file_sessions_in_one_folder_stay_two()
    {
        File("a", AgentEventKind.SessionStart, 0, Repo);
        File("a", AgentEventKind.PromptSubmitted, 1);
        File("b", AgentEventKind.SessionStart, 2, Repo);
        File("b", AgentEventKind.PromptSubmitted, 3);
        Assert.Equal(["a", "b"], _hub.Sessions.Select(s => s.Id).Order());
    }

    [Fact]
    public void An_ambiguous_folder_is_not_guessed()
    {
        File("a", AgentEventKind.SessionStart, 0, Repo);
        File("b", AgentEventKind.SessionStart, 1, Repo);
        _ = Hook("hook-1", Repo, 2);
        Assert.Equal(3, _hub.Sessions.Count);
    }

    [Fact]
    public void Claude_sessions_are_never_joined_with_codex()
    {
        _hub.Apply(new AgentEvent(AgentProvider.Claude, "c1", AgentEventKind.PromptSubmitted, T0, Repo));
        File("file-1", AgentEventKind.SessionStart, 1, Repo);
        Assert.Equal(2, _hub.Sessions.Count);
    }
}
