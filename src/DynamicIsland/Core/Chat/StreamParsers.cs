using System.Text;
using System.Text.Json;

namespace DynamicIsland.Core.Chat;

/// <summary>
/// One line of <c>claude -p --output-format stream-json --verbose --include-partial-messages</c> → chat events.
/// Stateless: an assistant message always yields <see cref="ChatTextReplace"/>; <see cref="ChatSession"/> ignores it
/// once deltas were seen in the turn. Unknown or malformed lines yield nothing.
/// </summary>
public static class ClaudeStreamParser
{
    public static IEnumerable<ChatEvent> Parse(string jsonLine)
    {
        using var doc = StreamJson.TryParse(jsonLine);
        if (doc == null) return [];
        var root = doc.RootElement;
        switch (StreamJson.Str(root, "type"))
        {
            case "system" when StreamJson.Str(root, "subtype") == "init" && StreamJson.Str(root, "session_id") is { } id:
                return [new ChatSessionStarted(id)];

            case "stream_event"
                when root.TryGetProperty("event", out var ev) && ev.ValueKind == JsonValueKind.Object
                     && ev.TryGetProperty("delta", out var delta) && delta.ValueKind == JsonValueKind.Object
                     && StreamJson.Str(delta, "type") == "text_delta" && StreamJson.Str(delta, "text") is { } text:
                return [new ChatTextDelta(text)];

            case "assistant" when root.TryGetProperty("message", out var msg) && msg.ValueKind == JsonValueKind.Object
                                  && StreamJson.Str(root, "parent_tool_use_id") == null:
                if (!msg.TryGetProperty("content", out var content) || content.ValueKind != JsonValueKind.Array) return [];
                var sb = new StringBuilder();
                bool any = false;
                foreach (var block in content.EnumerateArray())
                    if (block.ValueKind == JsonValueKind.Object && StreamJson.Str(block, "type") == "text" && StreamJson.Str(block, "text") is { } t)
                    { sb.Append(t); any = true; }
                return any ? [new ChatTextReplace(sb.ToString())] : [];

            case "result":
                bool isError = root.TryGetProperty("is_error", out var e) && e.ValueKind == JsonValueKind.True;
                var result = StreamJson.Str(root, "result");
                return isError ? [new ChatFailed(Error(result))] : [new ChatCompleted(result)];
        }
        return [];
    }

    static string Error(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return "Claude Code вернул ошибку без описания.";
        var t = text.ToLowerInvariant();
        if (t.Contains("/login") || t.Contains("not logged in") || t.Contains("invalid api key") || t.Contains("authenticat"))
            return "Claude Code не вошёл в аккаунт — выполните «claude» в терминале и войдите (/login).";
        return "Ошибка Claude Code: " + text.Trim();
    }
}

/// <summary>One line of <c>codex exec --json</c> → chat events. Unknown or malformed lines yield nothing.</summary>
public static class CodexStreamParser
{
    public static IEnumerable<ChatEvent> Parse(string jsonLine)
    {
        using var doc = StreamJson.TryParse(jsonLine);
        if (doc == null) return [];
        var root = doc.RootElement;
        switch (StreamJson.Str(root, "type"))
        {
            case "thread.started" when StreamJson.Str(root, "thread_id") is { } id:
                return [new ChatSessionStarted(id)];

            case "item.updated" or "item.completed"
                when root.TryGetProperty("item", out var item) && item.ValueKind == JsonValueKind.Object
                     && StreamJson.Str(item, "type") == "agent_message" && StreamJson.Str(item, "text") is { } text:
                // ponytail: a turn with several agent messages shows the last one; keep per-item text if Codex starts narrating a lot.
                return [new ChatTextReplace(text)];

            case "turn.completed":
                return [new ChatCompleted(null)];

            case "turn.failed":
                var err = root.TryGetProperty("error", out var eo) && eo.ValueKind == JsonValueKind.Object ? StreamJson.Str(eo, "message") : null;
                return [new ChatFailed(Error(err))];

            case "error":
                return [new ChatFailed(Error(StreamJson.Str(root, "message")))];
        }
        return [];
    }

    static string Error(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return "Codex вернул ошибку без описания.";
        var t = text.ToLowerInvariant();
        if (t.Contains("401") || t.Contains("unauthorized") || t.Contains("not logged in") || t.Contains("login"))
            return "Codex не вошёл в аккаунт — выполните «codex login» в терминале.";
        return "Ошибка Codex: " + text.Trim();
    }
}

static class StreamJson
{
    public static JsonDocument? TryParse(string line)
    {
        if (string.IsNullOrWhiteSpace(line) || line.TrimStart()[0] != '{') return null;
        try
        {
            var doc = JsonDocument.Parse(line);
            if (doc.RootElement.ValueKind == JsonValueKind.Object) return doc;
            doc.Dispose();
        }
        catch (JsonException) { }
        return null;
    }

    public static string? Str(JsonElement obj, string name) =>
        obj.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;
}
