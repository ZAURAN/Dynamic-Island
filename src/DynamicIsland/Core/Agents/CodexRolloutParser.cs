using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace DynamicIsland.Core.Agents;

/// <summary>First line of a rollout file: the session's id, folder and whether a parent agent spawned it.</summary>
public sealed record CodexSessionMeta(string Id, string? Cwd, bool IsSubagent);

/// <summary>
/// One line of <c>~/.codex/sessions/**/rollout-*.jsonl</c> → <see cref="AgentEvent"/>. Envelope
/// <c>{timestamp, ordinal, type, payload}</c>; only <c>type</c> + <c>payload.type</c> discriminate (the format keeps
/// growing). Unknown types and broken lines → null; never throws. <c>At</c> is the line's timestamp (else now).
/// </summary>
public static class CodexRolloutParser
{
    /// <summary>Codex-only tools AgentActions doesn't know (collaboration / clock namespaces).</summary>
    static readonly Dictionary<string, string> CodexTools = new()
    {
        ["spawn_agent"] = "Запустил подагента",
        ["wait"] = "Ждёт подагента", ["wait_agent"] = "Ждёт подагента",
        ["send_message"] = "Пишет подагенту", ["followup_task"] = "Пишет подагенту",
        ["request_user_input"] = "Спрашивает тебя", ["request_user_input_async"] = "Спрашивает тебя",
        ["sleep"] = "Ждёт", ["view_image"] = "Смотрит картинку",
    };

    // code mode: the model writes JS that calls tools — `tools.exec_command({cmd: "…"})`, `tools.apply_patch("…")`
    static readonly Regex JsCommand = new(@"exec_command\(\s*\{\s*[""']?cmd[""']?\s*:\s*(""(?:[^""\\]|\\.)*""|'(?:[^'\\]|\\.)*'|`(?:[^`\\]|\\.)*`)", RegexOptions.CultureInvariant);
    static readonly Regex JsPatchFile = new(@"\*\*\* (?:Update|Add|Delete) File: ([^\r\n\\""'`]+)", RegexOptions.CultureInvariant);

    public static AgentEvent? Parse(string jsonLine, string sessionId, DateTimeOffset now)
    {
        if (string.IsNullOrWhiteSpace(jsonLine)) return null;
        try
        {
            using var doc = JsonDocument.Parse(jsonLine);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || !root.TryGetProperty("payload", out var p) || p.ValueKind != JsonValueKind.Object)
                return null;
            var at = Time(root, now);
            AgentEvent E(AgentEventKind kind, string? cwd = null, string? tool = null, string? action = null, string? message = null) =>
                new(AgentProvider.Codex, sessionId, kind, at, cwd, tool, action, message);

            switch (Str(root, "type"), Str(p, "type"))
            {
                case ("session_meta", _):
                    return E(AgentEventKind.SessionStart, cwd: Str(p, "cwd"));
                case ("event_msg", "task_started"):
                    return E(AgentEventKind.PromptSubmitted);
                case ("event_msg", "task_complete"):
                    var answer = Str(p, "last_agent_message");
                    if (answer == null && p.TryGetProperty("error", out var error) && error.ValueKind == JsonValueKind.Object)
                        return E(AgentEventKind.Failed, message: Str(error, "message"));
                    return E(AgentEventKind.Stopped, message: answer);
                case ("event_msg", "turn_aborted"):
                    return E(AgentEventKind.TurnAborted);
                case ("event_msg", "item_completed"):
                    if (!p.TryGetProperty("item", out var item) || item.ValueKind != JsonValueKind.Object || Str(item, "type") != "CommandExecution")
                        return null;
                    var cmd = item.TryGetProperty("parsed_cmd", out var parsed) && parsed.ValueKind == JsonValueKind.Array && parsed.GetArrayLength() > 0
                        ? Str(parsed[0], "cmd") : null;
                    return E(AgentEventKind.ToolFinished, tool: "exec_command", action: Shell(cmd));
                case ("response_item", "function_call"):
                {
                    if (Str(p, "name") is not { } name) return null;
                    var ns = Str(p, "namespace");
                    if (ns != null && ns.StartsWith("mcp__", StringComparison.Ordinal)) name = ns + "__" + name;
                    using var args = TryParse(Str(p, "arguments"));
                    return E(AgentEventKind.ToolStarted, tool: name, action: Describe(name, args?.RootElement ?? default));
                }
                case ("response_item", "custom_tool_call"):
                {
                    if (Str(p, "name") is not { } name) return null;
                    var input = p.TryGetProperty("input", out var i) ? i : default;
                    var action = name == "exec" ? CodeMode(input.ValueKind == JsonValueKind.String ? input.GetString() : null) : Describe(name, input);
                    return E(AgentEventKind.ToolStarted, tool: name, action: action);
                }
                case ("response_item", "local_shell_call"):
                    return E(AgentEventKind.ToolStarted, tool: "local_shell",
                             action: AgentActions.Describe("local_shell", p.TryGetProperty("action", out var a) ? a : default));
                case ("response_item", "function_call_output" or "custom_tool_call_output"):
                    return E(AgentEventKind.ToolFinished);
                default:
                    return null;
            }
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or ArgumentException)
        {
            return null;
        }
    }

    /// <summary>The <c>session_meta</c> line → id (thread id), cwd, subagent flag; anything else → null.</summary>
    public static CodexSessionMeta? ReadMeta(string jsonLine)
    {
        try
        {
            using var doc = JsonDocument.Parse(jsonLine);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || Str(root, "type") != "session_meta"
                || !root.TryGetProperty("payload", out var p) || p.ValueKind != JsonValueKind.Object) return null;
            // id = this thread; session_id = the root thread (equal for a top-level session, the parent's for a subagent)
            if ((Str(p, "id") ?? Str(p, "session_id")) is not { } id) return null;
            bool sub = p.TryGetProperty("source", out var source) && source.ValueKind == JsonValueKind.Object && source.TryGetProperty("subagent", out _);
            return new CodexSessionMeta(id, Str(p, "cwd"), sub);
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or ArgumentException)
        {
            return null;
        }
    }

    // ───────────────────────────── internals ─────────────────────────────

    static string Describe(string name, JsonElement input)
    {
        if (CodexTools.TryGetValue(name, out var known)) return known;
        return AgentActions.Describe(name == "shell_command" ? "shell" : name, input);
    }

    static string Shell(string? cmd) =>
        AgentActions.Describe("exec_command", cmd == null ? default : JsonSerializer.SerializeToElement(new { cmd }));

    /// <summary>The JS of a code-mode <c>exec</c> call → the command or file it touches; else «Работает».</summary>
    static string CodeMode(string? js)
    {
        if (js == null) return "Работает";
        // ponytail: regex over the model's JS — finds the first literal cmd; a cmd built at runtime shows «Работает» until it finishes
        if (JsCommand.Match(js) is { Success: true } m) return Shell(Unquote(m.Groups[1].Value));
        if (js.Contains("apply_patch", StringComparison.Ordinal))
            return AgentActions.Describe("apply_patch", JsonSerializer.SerializeToElement(
                JsPatchFile.Match(js) is { Success: true } f ? "*** Update File: " + f.Groups[1].Value.Trim() : ""));
        return "Работает";
    }

    static string Unquote(string literal)
    {
        if (literal[0] == '"')
            try { return JsonSerializer.Deserialize<string>(literal) ?? ""; }
            catch (JsonException) { }
        return Regex.Unescape(literal[1..^1]);
    }

    static JsonDocument? TryParse(string? json)
    {
        if (json == null) return null;
        try { return JsonDocument.Parse(json); }
        catch (JsonException) { return null; }
    }

    static DateTimeOffset Time(JsonElement root, DateTimeOffset now) =>
        Str(root, "timestamp") is { } s
        && DateTimeOffset.TryParse(s, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var t) && t <= now
            ? t : now;

    static string? Str(JsonElement o, string name) =>
        o.ValueKind == JsonValueKind.Object && o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String
        && !string.IsNullOrEmpty(v.GetString()) ? v.GetString() : null;
}
