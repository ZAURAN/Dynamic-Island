using DynamicIsland.Core.Chat;

namespace DynamicIsland.Tests.Chat;

public sealed class ChatSessionTests
{
    [Fact]
    public void First_question_starts_a_new_conversation_and_the_next_one_resumes_it()
    {
        var s = new ChatSession();
        Assert.Null(s.Begin("привет"));
        Assert.True(s.IsBusy);
        s.Apply(new ChatSessionStarted("S1"));
        s.Apply(new ChatTextDelta("При"));
        s.Apply(new ChatTextDelta("вет"));
        s.Apply(new ChatCompleted("Привет"));
        Assert.False(s.IsBusy);
        Assert.Equal("S1", s.Begin("а ещё?"));
        Assert.Equal(["привет", "Привет", "а ещё?", ""], s.Messages.Select(m => m.Text));
        Assert.Equal([true, false, true, false], s.Messages.Select(m => m.FromUser));
    }

    [Fact]
    public void New_chat_forgets_the_session_and_the_transcript()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatSessionStarted("S1"));
        s.Apply(new ChatCompleted("a"));
        Assert.Equal("S1", s.SessionId);
        Assert.Equal(2, s.Messages.Count);
        s.Reset();
        Assert.Null(s.SessionId);
        Assert.Empty(s.Messages);
        Assert.Null(s.Begin("снова"));
    }

    [Fact]
    public void Whole_message_after_deltas_does_not_duplicate_text()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatTextDelta("Да"));
        s.Apply(new ChatTextReplace("Да"));
        s.Apply(new ChatTextDelta("!"));
        s.Apply(new ChatCompleted("Да!"));
        Assert.Equal("Да!", s.Messages[^1].Text);
    }

    [Fact]
    public void Whole_messages_replace_the_answer_when_the_cli_sends_no_deltas()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatTextReplace("черновик"));
        s.Apply(new ChatTextReplace("ответ"));
        s.Apply(new ChatCompleted(null));
        Assert.Equal("ответ", s.Messages[^1].Text);
    }

    [Fact]
    public void Final_text_fills_an_answer_that_never_streamed()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatCompleted("итог"));
        Assert.Equal("итог", s.Messages[^1].Text);
    }

    [Fact]
    public void Failure_before_any_text_drops_the_turn_and_hands_the_question_back()
    {
        var s = new ChatSession();
        s.Begin("мой вопрос");
        var back = s.Apply(new ChatFailed("Claude Code не установлен"));
        Assert.Equal("мой вопрос", back);
        Assert.Empty(s.Messages);
        Assert.False(s.IsBusy);
        Assert.Equal("Claude Code не установлен", s.Error);
    }

    [Fact]
    public void Failure_after_some_text_keeps_it_and_shows_the_error()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatTextDelta("начало"));
        Assert.Null(s.Apply(new ChatFailed("Нет ответа 5 минут")));
        Assert.Equal("начало", s.Messages[^1].Text);
        Assert.Equal("Нет ответа 5 минут", s.Error);
        Assert.Null(s.Begin("ещё")); // no session id was ever reported
        Assert.Null(s.Error);        // a new question clears the old error
    }

    [Fact]
    public void Stop_keeps_what_was_printed()
    {
        var s = new ChatSession();
        s.Begin("q");
        s.Apply(new ChatTextDelta("уже напечатано"));
        Assert.Null(s.Stop());
        Assert.False(s.IsBusy);
        Assert.Equal("уже напечатано", s.Messages[^1].Text);
    }

    [Fact]
    public void Stop_before_any_text_hands_the_question_back()
    {
        var s = new ChatSession();
        s.Begin("вопрос");
        Assert.Equal("вопрос", s.Stop());
        Assert.Empty(s.Messages);
    }
}

public sealed class ChatBlocksTests
{
    [Fact]
    public void Plain_text_is_one_block()
    {
        Assert.Equal([new ChatBlock(false, "Просто текст.\nВторая строка.")], ChatBlocks.Split("Просто текст.\r\nВторая строка.\n"));
    }

    [Fact]
    public void Fenced_code_becomes_a_separate_block_with_its_language()
    {
        var text = "Вот так:\n\n```csharp\nvar s = \"abc\";\n  Console.WriteLine(s);\n```\nГотово.";
        Assert.Equal(
            [
                new ChatBlock(false, "Вот так:"),
                new ChatBlock(true, "var s = \"abc\";\n  Console.WriteLine(s);", "csharp"),
                new ChatBlock(false, "Готово."),
            ],
            ChatBlocks.Split(text));
    }

    [Fact]
    public void Unclosed_fence_while_streaming_is_code_to_the_end()
    {
        Assert.Equal(
            [new ChatBlock(false, "Код:"), new ChatBlock(true, "dir /b", null)],
            ChatBlocks.Split("Код:\n```\ndir /b"));
    }

    [Fact]
    public void Empty_text_has_no_blocks() => Assert.Empty(ChatBlocks.Split(""));
}
