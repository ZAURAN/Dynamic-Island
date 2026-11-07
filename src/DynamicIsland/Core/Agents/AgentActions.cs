using System.Text.Json;
using System.Text.RegularExpressions;

namespace DynamicIsland.Core.Agents;

/// <summary>Russian «what the agent is doing» from a tool call — shared by Claude Code and Codex.</summary>
public static class AgentActions
{
    const int MaxCommand = 40, MaxPattern = 30;

    public static string Describe(string toolName, JsonElement toolInput)
    {
        switch (toolName)
        {
            case "Bash" or "PowerShell" or "shell" or "exec_command" or "local_shell":
                var cmd = Text(toolInput, "command") ?? Text(toolInput, "cmd");
                return cmd == null ? "Запускает команду" : "Запускает " + Cut(cmd, MaxCommand);
            case "Edit" or "Write" or "MultiEdit" or "NotebookEdit":
                return "Правит " + (FileName(Text(toolInput, "file_path") ?? Text(toolInput, "notebook_path")) ?? "файл");
            case "apply_patch":
                var patch = toolInput.ValueKind == JsonValueKind.String ? toolInput.GetString() : Text(toolInput, "input") ?? Text(toolInput, "patch");
                var m = patch == null ? null : Regex.Match(patch, @"^\*\*\* (?:Update|Add|Delete) File: (.+)$", RegexOptions.Multiline);
                return m is { Success: true } ? "Правит " + FileName(m.Groups[1].Value.Trim()) : "Правит файлы";
            case "Read":
                return "Читает " + (FileName(Text(toolInput, "file_path")) ?? "файл");
            case "Grep" or "Glob":
                var pattern = Text(toolInput, "pattern");
                return pattern == null ? "Ищет" : $"Ищет «{Cut(pattern, MaxPattern)}»";
            case "WebFetch" or "WebSearch" or "web_search":
                return "Ищет в сети";
            case "Task" or "Agent":
                return "Запустил подагента";
            case "TodoWrite" or "update_plan":
                return "Обновляет план";
        }
        if (toolName.StartsWith("mcp__", StringComparison.Ordinal))
        {
            int sep = toolName.IndexOf("__", 5, StringComparison.Ordinal);
            return "MCP · " + (sep > 0 ? toolName[(sep + 2)..] : toolName[5..]);
        }
        return toolName;
    }

    /// <summary>String property, or a string array joined by spaces (Codex passes argv).</summary>
    static string? Text(JsonElement input, string name)
    {
        if (input.ValueKind != JsonValueKind.Object || !input.TryGetProperty(name, out var v)) return null;
        string? s = v.ValueKind switch
        {
            JsonValueKind.String => v.GetString(),
            JsonValueKind.Array => string.Join(' ', v.EnumerateArray().Where(a => a.ValueKind == JsonValueKind.String).Select(a => a.GetString())),
            _ => null,
        };
        return string.IsNullOrWhiteSpace(s) ? null : s;
    }

    static string? FileName(string? path)
    {
        if (path == null) return null;
        var trimmed = path.TrimEnd('\\', '/');
        int i = trimmed.LastIndexOfAny(['\\', '/']);
        var name = i >= 0 ? trimmed[(i + 1)..] : trimmed;
        return name.Length == 0 ? null : name;
    }

    /// <summary>Whitespace collapsed to single spaces; longer than <paramref name="max"/> → max−1 chars + «…».</summary>
    static string Cut(string s, int max)
    {
        s = Regex.Replace(s.Trim(), @"\s+", " ");
        return s.Length <= max ? s : s[..(max - 1)].TrimEnd() + "…";
    }
}
