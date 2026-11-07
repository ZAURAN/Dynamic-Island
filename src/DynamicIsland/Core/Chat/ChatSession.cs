namespace DynamicIsland.Core.Chat;

public sealed class ChatMessage(bool fromUser, string text)
{
    public bool FromUser { get; } = fromUser;
    public string Text { get; internal set; } = text;
}

/// <summary>
/// One conversation with one CLI: transcript, the CLI session id to resume, the turn in progress.
/// Not thread-safe — UI thread only.
/// </summary>
public sealed class ChatSession
{
    readonly List<ChatMessage> _messages = new();
    bool _sawDelta;

    /// <summary>CLI session id from the last run (<c>--resume</c> / <c>exec resume</c>); null = next question starts anew.</summary>
    public string? SessionId { get; private set; }
    public IReadOnlyList<ChatMessage> Messages => _messages;
    public bool IsBusy { get; private set; }
    public string? Error { get; private set; }

    ChatMessage? Answer => IsBusy && _messages.Count > 0 && !_messages[^1].FromUser ? _messages[^1] : null;

    /// <summary>Adds the question and an empty answer; returns the session id to resume (null = new conversation).</summary>
    public string? Begin(string question)
    {
        Error = null;
        _sawDelta = false;
        _messages.Add(new ChatMessage(true, question));
        _messages.Add(new ChatMessage(false, ""));
        IsBusy = true;
        return SessionId;
    }

    /// <summary>
    /// Applies one event of the running turn. Returns the question to put back into the input when the turn
    /// failed before anything was printed (the turn is then dropped from the transcript); otherwise null.
    /// </summary>
    public string? Apply(ChatEvent e)
    {
        switch (e)
        {
            case ChatSessionStarted s:
                SessionId = s.SessionId;
                break;
            case ChatTextDelta d when Answer is { } a:
                a.Text += d.Text;
                _sawDelta = true;
                break;
            case ChatTextReplace r when Answer is { } a && !_sawDelta:
                a.Text = r.Text;
                break;
            case ChatCompleted c when Answer is { } a:
                if (a.Text.Length == 0 && c.FinalText != null) a.Text = c.FinalText;
                IsBusy = false;
                break;
            case ChatFailed f:
                Error = f.Message;
                return EndTurn();
        }
        return null;
    }

    /// <summary>«Стоп»: keeps what was printed; returns the question back if nothing was.</summary>
    public string? Stop() => EndTurn();

    /// <summary>«Новый чат».</summary>
    public void Reset()
    {
        _messages.Clear();
        SessionId = null;
        IsBusy = false;
        Error = null;
    }

    string? EndTurn()
    {
        var answer = Answer;
        IsBusy = false;
        if (answer == null || answer.Text.Length > 0) return null;
        var question = _messages[^2].Text;
        _messages.RemoveRange(_messages.Count - 2, 2);
        return question;
    }
}

public sealed record ChatBlock(bool IsCode, string Text, string? Language = null);

/// <summary>Splits an answer into prose and ``` fenced code blocks (an unclosed fence — still streaming — runs to the end).</summary>
public static class ChatBlocks
{
    public static IReadOnlyList<ChatBlock> Split(string text)
    {
        var blocks = new List<ChatBlock>();
        var buf = new List<string>();
        bool code = false;
        string? lang = null;

        void Flush()
        {
            if (code) blocks.Add(new ChatBlock(true, string.Join("\n", buf), lang));
            else
            {
                var prose = string.Join("\n", buf).Trim('\n', ' ', '\t');
                if (prose.Length > 0) blocks.Add(new ChatBlock(false, prose));
            }
            buf.Clear();
        }

        foreach (var raw in text.Replace("\r\n", "\n").Split('\n'))
        {
            if (raw.TrimStart().StartsWith("```"))
            {
                Flush();
                lang = code ? null : NullIfEmpty(raw.TrimStart()[3..].Trim());
                code = !code;
                continue;
            }
            buf.Add(raw);
        }
        if (code || buf.Count > 0) Flush();
        return blocks;
    }

    static string? NullIfEmpty(string s) => s.Length == 0 ? null : s;
}
