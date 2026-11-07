using System.Text.Json;
using DynamicIsland.Core.Agents;

namespace DynamicIsland.Tests.Agents;

public sealed class HookPayloadMapperTests
{
    static readonly DateTimeOffset Now = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);

    static AgentEvent? Map(string json) => HookPayloadMapper.Map(AgentProvider.Claude, JsonDocument.Parse(json).RootElement, Now);

    static string Payload(string evt, string extra = "") =>
        $$"""{"session_id":"s-1","transcript_path":"C:\\t.jsonl","cwd":"C:\\dev\\my-app","hook_event_name":"{{evt}}","permission_mode":"default"{{extra}}}""";

    [Theory]
    [InlineData("SessionStart", "", AgentEventKind.SessionStart)]
    [InlineData("UserPromptSubmit", ",\"prompt\":\"hi\"", AgentEventKind.PromptSubmitted)]
    [InlineData("PreToolUse", ",\"tool_name\":\"Read\",\"tool_input\":{\"file_path\":\"C:\\\\a\\\\App.cs\"}", AgentEventKind.ToolStarted)]
    [InlineData("PostToolUse", ",\"tool_name\":\"Read\",\"tool_input\":{},\"tool_response\":{}", AgentEventKind.ToolFinished)]
    [InlineData("PermissionRequest", ",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"npm test\"}", AgentEventKind.PermissionRequested)]
    [InlineData("Notification", ",\"message\":\"Claude needs your permission to use Bash\",\"notification_type\":\"permission_prompt\"", AgentEventKind.NeedsPermissionInTerminal)]
    [InlineData("Notification", ",\"message\":\"Claude is waiting for your input\",\"notification_type\":\"idle_prompt\"", AgentEventKind.WaitingInput)]
    [InlineData("Notification", ",\"notification_type\":\"agent_needs_input\"", AgentEventKind.WaitingInput)]
    [InlineData("Stop", ",\"stop_hook_active\":false,\"last_assistant_message\":\"Да\"", AgentEventKind.Stopped)]
    [InlineData("StopFailure", ",\"error\":\"rate limit\"", AgentEventKind.Failed)]
    [InlineData("SessionEnd", ",\"reason\":\"other\"", AgentEventKind.SessionEnd)]
    public void Every_hook_event_maps_to_its_kind(string evt, string extra, AgentEventKind kind)
    {
        var e = Map(Payload(evt, extra));
        Assert.NotNull(e);
        Assert.Equal(kind, e!.Kind);
        Assert.Equal(AgentProvider.Claude, e.Provider);
        Assert.Equal("s-1", e.SessionId);
        Assert.Equal("C:\\dev\\my-app", e.Cwd);
        Assert.Equal(Now, e.At);
    }

    [Fact]
    public void Tool_events_carry_tool_name_and_russian_action()
    {
        var e = Map(Payload("PreToolUse", ",\"tool_name\":\"Edit\",\"tool_input\":{\"file_path\":\"E:\\\\src\\\\App.cs\",\"old_string\":\"a\"}"))!;
        Assert.Equal("Edit", e.ToolName);
        Assert.Equal("Правит App.cs", e.Action);
        var p = Map(Payload("PermissionRequest", ",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"npm test\"}"))!;
        Assert.Equal("Запускает npm test", p.Action);
    }

    [Fact]
    public void Stop_message_and_failure_text_are_kept()
    {
        Assert.Equal("Готово, тесты зелёные", Map(Payload("Stop", ",\"last_assistant_message\":\"Готово, тесты зелёные\""))!.Message);
        Assert.Null(Map(Payload("Stop"))!.Message);
        Assert.Equal("rate limit", Map(Payload("StopFailure", ",\"error\":\"rate limit\""))!.Message);
    }

    [Theory]
    [InlineData("""{"session_id":"s","hook_event_name":"PreCompact"}""")]                         // unknown event
    [InlineData("""{"session_id":"s","hook_event_name":"Notification","notification_type":"auth_success"}""")]
    [InlineData("""{"session_id":"s"}""")]                                                       // no event name
    [InlineData("""{"hook_event_name":"Stop"}""")]                                               // no session
    [InlineData("""{"session_id":5,"hook_event_name":["Stop"]}""")]                              // wrong types
    [InlineData("""[1,2]""")]
    [InlineData("""null""")]
    public void Unknown_or_incomplete_payloads_give_null_without_throwing(string json) => Assert.Null(Map(json));

    [Fact]
    public void Missing_optional_fields_are_tolerated()
    {
        var e = Map("""{"session_id":"s","hook_event_name":"PreToolUse","cwd":42}""")!;
        Assert.Equal(AgentEventKind.ToolStarted, e.Kind);
        Assert.Null(e.Cwd);
        Assert.Null(e.ToolName);
        var p = Map("""{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":"weird"}""")!;
        Assert.Equal("Запускает команду", p.Action);
    }

    [Fact]
    public void Permission_responses_follow_the_claude_code_format()
    {
        using var allow = JsonDocument.Parse(HookPayloadMapper.PermissionResponse(PermissionDecision.Allow));
        var o = allow.RootElement.GetProperty("hookSpecificOutput");
        Assert.Equal("PermissionRequest", o.GetProperty("hookEventName").GetString());
        Assert.Equal("allow", o.GetProperty("decision").GetProperty("behavior").GetString());

        using var deny = JsonDocument.Parse(HookPayloadMapper.PermissionResponse(PermissionDecision.Deny));
        var d = deny.RootElement.GetProperty("hookSpecificOutput").GetProperty("decision");
        Assert.Equal("deny", d.GetProperty("behavior").GetString());
        Assert.Equal("Отклонено в Dynamic Island", d.GetProperty("message").GetString());

        Assert.Equal("", HookPayloadMapper.PermissionResponse(PermissionDecision.Terminal));
    }
}

public sealed class AgentActionsTests
{
    static string Describe(string tool, string inputJson) => AgentActions.Describe(tool, JsonDocument.Parse(inputJson).RootElement);

    [Theory]
    [InlineData("Bash", """{"command":"npm test"}""", "Запускает npm test")]
    [InlineData("PowerShell", """{"command":"Get-ChildItem"}""", "Запускает Get-ChildItem")]
    [InlineData("exec_command", """{"cmd":"cargo build"}""", "Запускает cargo build")]
    [InlineData("shell", """{"command":["bash","-lc","ls -la"]}""", "Запускает bash -lc ls -la")]
    [InlineData("Bash", """{"command":"git status\n  && git diff"}""", "Запускает git status && git diff")]
    [InlineData("Bash", """{}""", "Запускает команду")]
    [InlineData("Edit", """{"file_path":"C:\\proj\\src\\App.cs"}""", "Правит App.cs")]
    [InlineData("Write", """{"file_path":"/home/u/README.md"}""", "Правит README.md")]
    [InlineData("MultiEdit", """{"file_path":"a/b/c.ts"}""", "Правит c.ts")]
    [InlineData("NotebookEdit", """{"notebook_path":"C:\\n\\data.ipynb"}""", "Правит data.ipynb")]
    [InlineData("apply_patch", """{"input":"*** Begin Patch\n*** Update File: src/main.rs\n@@\n-a\n+b"}""", "Правит main.rs")]
    [InlineData("Read", """{"file_path":"C:\\x\\Program.cs"}""", "Читает Program.cs")]
    [InlineData("Read", """{}""", "Читает файл")]
    [InlineData("Grep", """{"pattern":"TODO"}""", "Ищет «TODO»")]
    [InlineData("Glob", """{"pattern":"**/*.cs"}""", "Ищет «**/*.cs»")]
    [InlineData("WebFetch", """{"url":"https://x"}""", "Ищет в сети")]
    [InlineData("WebSearch", """{"query":"q"}""", "Ищет в сети")]
    [InlineData("Task", """{"prompt":"p"}""", "Запустил подагента")]
    [InlineData("Agent", """{}""", "Запустил подагента")]
    [InlineData("TodoWrite", """{"todos":[]}""", "Обновляет план")]
    [InlineData("mcp__github__create_issue", """{}""", "MCP · create_issue")]
    [InlineData("SomethingNew", """{}""", "SomethingNew")]
    public void Describes_tools_in_russian(string tool, string input, string expected) => Assert.Equal(expected, Describe(tool, input));

    [Fact]
    public void Long_commands_are_cut_to_40_characters()
    {
        var text = Describe("Bash", """{"command":"dotnet test DynamicIsland.sln --filter FullyQualifiedName~AgentHubTests --logger trx"}""");
        Assert.StartsWith("Запускает dotnet test DynamicIsland.sln", text);
        var command = text["Запускает ".Length..];
        Assert.InRange(command.Length, 30, 40);
        Assert.EndsWith("…", command);
        Assert.StartsWith(command.TrimEnd('…'), "dotnet test DynamicIsland.sln --filter FullyQualifiedName~AgentHubTests --logger trx");
    }

    [Fact]
    public void Undefined_input_is_tolerated() => Assert.Equal("Правит файл", AgentActions.Describe("Edit", default));
}
