using DynamicIsland.Core.Agents;

namespace DynamicIsland.Tests.Agents;

/// <summary>Synthetic lines with the envelope and payload shape of real Codex 0.160 rollout files (no real contents).</summary>
public sealed class CodexRolloutParserTests
{
    const string Id = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
    static readonly DateTimeOffset Now = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);

    static string Line(string type, string payload, string timestamp = "2026-11-07T11:58:30.250Z") =>
        $$"""{"timestamp":"{{timestamp}}","ordinal":7,"type":"{{type}}","payload":{{payload}}}""";

    static AgentEvent? Parse(string line) => CodexRolloutParser.Parse(line, Id, Now);

    const string Meta = """
        {"id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","session_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","timestamp":"2026-11-07T11:50:00.000Z",
         "cwd":"C:\\Projects\\Ракета","originator":"codex_cli_rs","cli_version":"0.160.0","source":"cli","model_provider":"openai",
         "base_instructions":{"text":"synthetic"},"runtime_workspace_roots":[]}
        """;

    [Fact]
    public void Session_meta_starts_the_session_in_its_folder_at_the_line_time()
    {
        var e = Parse(Line("session_meta", Meta));
        Assert.NotNull(e);
        Assert.Equal((AgentProvider.Codex, Id, AgentEventKind.SessionStart, @"C:\Projects\Ракета"), (e!.Provider, e.SessionId, e.Kind, e.Cwd));
        Assert.Equal(new DateTimeOffset(2026, 11, 7, 11, 58, 30, 250, TimeSpan.Zero), e.At);
    }

    [Fact]
    public void Read_meta_gives_id_cwd_and_spots_subagents()
    {
        Assert.Equal(new CodexSessionMeta(Id, @"C:\Projects\Ракета", false), CodexRolloutParser.ReadMeta(Line("session_meta", Meta)));

        const string sub = """
            {"id":"0193ffff-0000-7000-8000-000000000001","session_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","cwd":"C:\\Projects\\Ракета",
             "parent_thread_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b",
             "source":{"subagent":{"thread_spawn":{"parent_thread_id":"0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b","depth":1,"agent_role":"worker"}}}}
            """;
        var m = CodexRolloutParser.ReadMeta(Line("session_meta", sub));
        Assert.True(m!.IsSubagent);
        Assert.Equal("0193ffff-0000-7000-8000-000000000001", m.Id);

        Assert.Null(CodexRolloutParser.ReadMeta(Line("event_msg", """{"type":"task_started","turn_id":"t1"}""")));
        Assert.Null(CodexRolloutParser.ReadMeta("{\"type\":\"session_meta\",\"payload\":{"));
    }

    [Fact]
    public void Task_started_is_a_new_prompt()
    {
        var e = Parse(Line("event_msg", """{"type":"task_started","turn_id":"t1","started_at":1762516710,"model_context_window":272000,"collaboration_mode_kind":"default"}"""));
        Assert.Equal(AgentEventKind.PromptSubmitted, e?.Kind);
    }

    [Fact]
    public void Finished_command_execution_carries_the_parsed_command()
    {
        const string item = """
            {"type":"item_completed","thread_id":"x","turn_id":"t1","started_at_ms":1,"completed_at_ms":2,
             "item":{"type":"CommandExecution","id":"c1","command":["powershell.exe","-Command","dotnet test"],"cwd":"file:///C:/Projects/%D0%A0",
                     "parsed_cmd":[{"type":"unknown","cmd":"dotnet test DynamicIsland.sln"}],"source":"unified_exec_startup","status":"completed","exit_code":0,
                     "duration":{"secs":3,"nanos":0},"aggregated_output":"synthetic"}}
            """;
        var e = Parse(Line("event_msg", item));
        Assert.Equal(AgentEventKind.ToolFinished, e?.Kind);
        Assert.Equal("Запускает dotnet test DynamicIsland.sln", e!.Action);
    }

    [Fact]
    public void Other_completed_items_are_skipped()
    {
        Assert.Null(Parse(Line("event_msg", """{"type":"item_completed","item":{"type":"Reasoning","id":"r1","summary_text":[]}}""")));
        Assert.Null(Parse(Line("event_msg", """{"type":"item_completed","item":{"type":"AgentMessage","id":"a1","content":[],"phase":"commentary"}}""")));
    }

    [Theory]
    // classic CLI tools: arguments is a JSON string
    [InlineData("""{"type":"function_call","name":"shell_command","arguments":"{\"command\":\"git status\",\"workdir\":\"C:\\\\p\"}","call_id":"c1"}""", "Запускает git status")]
    [InlineData("""{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"npm run build\"}","call_id":"c1"}""", "Запускает npm run build")]
    [InlineData("""{"type":"function_call","name":"update_plan","arguments":"{\"plan\":[]}","call_id":"c1"}""", "Обновляет план")]
    [InlineData("""{"type":"function_call","name":"js","namespace":"mcp__cua_repl","arguments":"{\"code\":\"1\"}","call_id":"c1"}""", "MCP · js")]
    [InlineData("""{"type":"function_call","name":"spawn_agent","namespace":"collaboration","arguments":"{\"message\":\"m\"}","call_id":"c1"}""", "Запустил подагента")]
    [InlineData("""{"type":"function_call","name":"some_new_tool","arguments":"not json","call_id":"c1"}""", "some_new_tool")]
    // freeform tools: input is a string
    [InlineData("""{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/App.cs\n@@\n*** End Patch","call_id":"c1"}""", "Правит App.cs")]
    // code mode: the model's JS calls tools.exec_command({cmd: …})
    [InlineData("""{"type":"custom_tool_call","name":"exec","input":"text(await tools.exec_command({cmd:\"git log --oneline -5\",\"max_output_tokens\":1000}));","call_id":"c1"}""", "Запускает git log --oneline -5")]
    [InlineData("""{"type":"custom_tool_call","name":"exec","input":"const r = await tools.exec_command({ cmd: 'rg \"TODO\" src' });","call_id":"c1"}""", "Запускает rg \"TODO\" src")]
    [InlineData("""{"type":"custom_tool_call","name":"exec","input":"await tools.apply_patch(\"*** Begin Patch\\n*** Add File: docs/notes.md\\n+x\\n*** End Patch\");","call_id":"c1"}""", "Правит notes.md")]
    [InlineData("""{"type":"custom_tool_call","name":"exec","input":"text(1 + 1);","call_id":"c1"}""", "Работает")]
    public void Tool_calls_start_a_tool_with_a_russian_action(string payload, string action)
    {
        var e = Parse(Line("response_item", payload));
        Assert.Equal(AgentEventKind.ToolStarted, e?.Kind);
        Assert.Equal(action, e!.Action);
    }

    [Fact]
    public void Tool_output_finishes_the_tool()
    {
        Assert.Equal(AgentEventKind.ToolFinished, Parse(Line("response_item", """{"type":"function_call_output","call_id":"c1","output":"ok"}"""))?.Kind);
        Assert.Equal(AgentEventKind.ToolFinished, Parse(Line("response_item", """{"type":"custom_tool_call_output","call_id":"c1","output":"ok"}"""))?.Kind);
    }

    [Fact]
    public void Task_complete_stops_with_the_last_agent_message()
    {
        var e = Parse(Line("event_msg", """{"type":"task_complete","turn_id":"t1","last_agent_message":"Готово: тесты зелёные.\nПодробности ниже.","started_at":1,"completed_at":2,"duration_ms":1000,"error":null}"""));
        Assert.Equal(AgentEventKind.Stopped, e?.Kind);
        Assert.Equal("Готово: тесты зелёные.\nПодробности ниже.", e!.Message);
    }

    [Fact]
    public void Task_complete_with_an_error_and_no_answer_is_a_failure()
    {
        var e = Parse(Line("event_msg", """{"type":"task_complete","turn_id":"t1","last_agent_message":null,"error":{"message":"stream disconnected","codex_error_info":"other"}}"""));
        Assert.Equal(AgentEventKind.Failed, e?.Kind);
        Assert.Equal("stream disconnected", e!.Message);
    }

    [Fact]
    public void Turn_aborted_is_reported()
    {
        Assert.Equal(AgentEventKind.TurnAborted, Parse(Line("event_msg", """{"type":"turn_aborted","turn_id":"t1","reason":"interrupted"}"""))?.Kind);
    }

    [Theory]
    [InlineData("")]
    [InlineData("not json")]
    [InlineData("{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_st")]   // partial line
    [InlineData("[1,2]")]
    [InlineData("{\"type\":\"event_msg\"}")]
    [InlineData("{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":null}}")]
    [InlineData("{\"type\":\"turn_context\",\"payload\":{\"cwd\":\"C:\\\\x\",\"turn_id\":\"t1\"}}")]
    [InlineData("{\"type\":\"world_state\",\"payload\":{\"full\":true}}")]
    [InlineData("{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[]}}")]
    [InlineData("{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\"}}")]       // no name
    [InlineData("{\"type\":\"token_usage_record\",\"payload\":{\"usage\":{}}}")]
    public void Unknown_and_broken_lines_are_skipped(string line) => Assert.Null(Parse(line));

    [Fact]
    public void Missing_or_future_timestamp_falls_back_to_now()
    {
        Assert.Equal(Now, CodexRolloutParser.Parse("""{"type":"event_msg","payload":{"type":"task_started"}}""", Id, Now)!.At);
        Assert.Equal(Now, Parse(Line("event_msg", """{"type":"task_started"}""", "2027-01-01T00:00:00Z"))!.At);
    }
}
