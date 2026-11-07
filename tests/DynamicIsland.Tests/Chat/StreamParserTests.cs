using DynamicIsland.Core.Chat;

namespace DynamicIsland.Tests.Chat;

// Synthetic lines in the shape seen from one real run of each CLI (claude 2.1.288 stream-json, codex 0.160.0 --json).
public sealed class ClaudeStreamParserTests
{
    static ChatEvent[] P(string line) => ClaudeStreamParser.Parse(line).ToArray();

    [Fact]
    public void Init_gives_the_session_id()
    {
        var e = P("""{"type":"system","subtype":"init","cwd":"C:\\tmp","session_id":"6e5a-1","tools":[],"model":"m"}""");
        Assert.Equal([new ChatSessionStarted("6e5a-1")], e);
    }

    [Fact]
    public void Other_system_lines_are_ignored()
    {
        Assert.Empty(P("""{"type":"system","subtype":"status","status":"requesting","session_id":"6e5a-1"}"""));
        Assert.Empty(P("""{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"""));
    }

    [Fact]
    public void Text_delta_is_appended_text()
    {
        var e = P("""{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Да, "}},"session_id":"s"}""");
        Assert.Equal([new ChatTextDelta("Да, ")], e);
    }

    [Fact]
    public void Non_text_deltas_and_other_stream_events_are_ignored()
    {
        Assert.Empty(P("""{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}}"""));
        Assert.Empty(P("""{"type":"stream_event","event":{"type":"message_start","message":{"content":[]}}}"""));
    }

    [Fact]
    public void Assistant_message_gives_its_text_blocks_concatenated()
    {
        var e = P("""{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"Раз "},{"type":"text","text":"два"}]},"parent_tool_use_id":null}""");
        Assert.Equal([new ChatTextReplace("Раз два")], e);
    }

    [Fact]
    public void Assistant_message_without_text_gives_nothing()
    {
        Assert.Empty(P("""{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"x"}]}}"""));
    }

    [Fact]
    public void Successful_result_completes_with_the_final_text()
    {
        var e = P("""{"type":"result","subtype":"success","is_error":false,"duration_ms":11550,"num_turns":1,"result":"Да","session_id":"s"}""");
        Assert.Equal([new ChatCompleted("Да")], e);
    }

    [Fact]
    public void Error_result_fails_in_russian_with_a_login_hint_when_not_logged_in()
    {
        var e = Assert.Single(P("""{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"""));
        var f = Assert.IsType<ChatFailed>(e);
        Assert.Contains("войдите", f.Message);
    }

    [Fact]
    public void Error_result_without_text_still_fails_in_russian()
    {
        var f = Assert.IsType<ChatFailed>(Assert.Single(P("""{"type":"result","subtype":"error_during_execution","is_error":true}""")));
        Assert.Contains("Claude Code", f.Message);
        Assert.Matches("[а-я]", f.Message);
    }

    [Theory]
    [InlineData("")]
    [InlineData("not json")]
    [InlineData("[1,2]")]
    [InlineData("""{"type":"result","is_err""")]
    public void Garbage_is_ignored(string line) => Assert.Empty(P(line));
}

public sealed class CodexStreamParserTests
{
    static ChatEvent[] P(string line) => CodexStreamParser.Parse(line).ToArray();

    [Fact]
    public void Thread_started_gives_the_session_id()
    {
        Assert.Equal([new ChatSessionStarted("01a1-b7")], P("""{"type":"thread.started","thread_id":"01a1-b7"}"""));
    }

    [Theory]
    [InlineData("item.updated")]
    [InlineData("item.completed")]
    public void Agent_message_replaces_the_text(string type)
    {
        var e = P("{\"type\":\"" + type + "\",\"item\":{\"id\":\"item_0\",\"type\":\"agent_message\",\"text\":\"да\"}}");
        Assert.Equal([new ChatTextReplace("да")], e);
    }

    [Fact]
    public void Other_items_and_turn_started_are_ignored()
    {
        Assert.Empty(P("""{"type":"turn.started"}"""));
        Assert.Empty(P("""{"type":"item.completed","item":{"id":"item_1","type":"reasoning","text":"thinking"}}"""));
        Assert.Empty(P("""{"type":"item.started","item":{"id":"item_2","type":"command_execution","command":"dir"}}"""));
    }

    [Fact]
    public void Turn_completed_completes()
    {
        Assert.Equal([new ChatCompleted(null)], P("""{"type":"turn.completed","usage":{"input_tokens":34800,"output_tokens":5}}"""));
    }

    [Fact]
    public void Turn_failed_fails_in_russian_with_the_message()
    {
        var f = Assert.IsType<ChatFailed>(Assert.Single(P("""{"type":"turn.failed","error":{"message":"stream disconnected"}}""")));
        Assert.Contains("stream disconnected", f.Message);
        Assert.Contains("Codex", f.Message);
    }

    [Fact]
    public void Error_event_fails_and_auth_errors_get_a_login_hint()
    {
        var f = Assert.IsType<ChatFailed>(Assert.Single(P("""{"type":"error","message":"401 Unauthorized"}""")));
        Assert.Contains("codex login", f.Message);
    }

    [Theory]
    [InlineData("")]
    [InlineData("2026-11-07T19:55:13Z ERROR rmcp::transport::worker: quit")]
    [InlineData("""{"type":"item.completed","item":{"type":"agent_message"}}""")]
    public void Garbage_is_ignored(string line) => Assert.Empty(P(line));
}
