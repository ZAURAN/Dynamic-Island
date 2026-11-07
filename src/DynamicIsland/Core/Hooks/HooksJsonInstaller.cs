using System.IO;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DynamicIsland.Core.Hooks;

/// <summary>One hook command to put under <c>hooks.&lt;EventName&gt;</c>.</summary>
public sealed record HookEntry(string EventName, string? Matcher, string Command, string? CommandWindows, int TimeoutSec);

/// <summary>The config can't be read or written safely; <see cref="Exception.Message"/> is Russian, for the UI.</summary>
public sealed class HooksConfigException(string message, Exception? inner = null) : Exception(message, inner);

/// <summary>
/// Merges our hook commands into a <c>{"hooks":{Event:[{matcher,hooks:[{type,command,…}]}]}}</c> file (Claude
/// <c>settings.json</c>, Codex <c>hooks.json</c>) without changing anything else in it. Ours = a command containing
/// <see cref="Marker"/>. Every write: byte-exact backup of the old file, then temp file + replace.
/// A file we can't parse is refused (<see cref="HooksConfigException"/>) and left untouched.
/// </summary>
public static class HooksJsonInstaller
{
    public const string Marker = "/di-hook/";

    static readonly JsonSerializerOptions Output = new()
    {
        WriteIndented = true,
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,   // keep Cyrillic and quotes readable; same meaning
    };

    /// <summary>Removes our old entries, then appends one group per entry. Creates the file (and folder) if missing.</summary>
    public static void Install(string path, IReadOnlyList<HookEntry> entries)
    {
        var root = Read(path) ?? new JsonObject();
        if (root["hooks"] is not JsonObject hooks) root["hooks"] = hooks = new JsonObject();
        var touched = RemoveOurs(hooks);
        foreach (var e in entries)
        {
            if (hooks[e.EventName] is not JsonArray groups)
            {
                if (hooks[e.EventName] != null)
                    throw new HooksConfigException($"В {Path.GetFileName(path)} раздел hooks.{e.EventName} имеет неожиданный вид — исправьте его вручную.");
                hooks[e.EventName] = groups = new JsonArray();
            }
            var command = new JsonObject { ["type"] = "command", ["command"] = e.Command };
            if (e.CommandWindows != null) command["commandWindows"] = e.CommandWindows;
            command["timeout"] = e.TimeoutSec;
            var group = new JsonObject();
            if (e.Matcher != null) group["matcher"] = e.Matcher;
            group["hooks"] = new JsonArray(command);
            groups.Add(group);
        }
        Prune(root, hooks, touched);
        Write(path, root);
    }

    /// <summary>Removes our entries, then groups and events that this left empty. No-op (no write) if none.</summary>
    public static void Uninstall(string path)
    {
        if (Read(path) is not { } root || root["hooks"] is not JsonObject hooks) return;
        var touched = RemoveOurs(hooks);
        if (touched.Count == 0) return;
        Prune(root, hooks, touched);
        Write(path, root);
    }

    public static bool IsInstalled(string path) =>
        Read(path)?["hooks"] is JsonObject hooks
        && hooks.Any(p => p.Value is JsonArray groups && groups.Any(g =>
               g is JsonObject o && o["hooks"] is JsonArray list && list.Any(IsOurs)));

    // ───────────────────────────── internals ─────────────────────────────

    /// <summary>Drops our commands and the groups they leave empty; returns the events it changed.</summary>
    static HashSet<string> RemoveOurs(JsonObject hooks)
    {
        var touched = new HashSet<string>();
        foreach (var (evt, value) in hooks.ToList())
        {
            if (value is not JsonArray groups) continue;
            for (int i = groups.Count - 1; i >= 0; i--)
            {
                if (groups[i] is not JsonObject g || g["hooks"] is not JsonArray list) continue;
                int before = list.Count;
                for (int j = list.Count - 1; j >= 0; j--)
                    if (IsOurs(list[j])) list.RemoveAt(j);
                if (list.Count == before) continue;
                touched.Add(evt);
                if (list.Count == 0) groups.RemoveAt(i);
            }
        }
        return touched;
    }

    /// <summary>Events we emptied go away, and <c>hooks</c> itself if nothing is left in it. Untouched empties stay.</summary>
    static void Prune(JsonObject root, JsonObject hooks, HashSet<string> touched)
    {
        foreach (var evt in touched)
            if (hooks[evt] is JsonArray { Count: 0 }) hooks.Remove(evt);
        if (hooks.Count == 0) root.Remove("hooks");
    }

    static bool IsOurs(JsonNode? node) =>
        node is JsonObject o && (Contains(o["command"]) || Contains(o["commandWindows"]));

    static bool Contains(JsonNode? v) =>
        v is JsonValue value && value.TryGetValue<string>(out var s) && s.Contains(Marker, StringComparison.Ordinal);

    /// <summary>null = no file. Throws <see cref="HooksConfigException"/> for anything we must not overwrite.</summary>
    static JsonObject? Read(string path)
    {
        if (!File.Exists(path)) return null;
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            throw new HooksConfigException($"Не удалось прочитать {path}: {ex.Message}", ex);
        }
        if (string.IsNullOrWhiteSpace(text)) return new JsonObject();

        JsonNode? node;
        try
        {
            node = JsonNode.Parse(text);
            _ = node?.ToJsonString();          // materialize everything now: duplicate keys etc. fail here, not mid-edit
        }
        catch (Exception ex) when (ex is JsonException or ArgumentException or InvalidOperationException)
        {
            var where = ex is JsonException { LineNumber: { } line } ? $" (строка {line + 1})" : "";
            throw new HooksConfigException(
                $"Файл {path} — не корректный JSON{where}. Исправьте его и подключите снова; файл не изменён.", ex);
        }
        if (node is not JsonObject root)
            throw new HooksConfigException($"Файл {path} должен содержать JSON-объект {{…}}; файл не изменён.");
        if (root["hooks"] is { } h && h is not JsonObject)
            throw new HooksConfigException($"В файле {path} поле «hooks» имеет неожиданный вид; файл не изменён.");
        return root;
    }

    static void Write(string path, JsonObject root)
    {
        var full = Path.GetFullPath(path);
        string tmp = full + ".dynamic-island.tmp";
        try
        {
            // a symlinked config (dotfiles) stays a link: back up and replace the file it points to
            if (File.Exists(full) && new FileInfo(full).ResolveLinkTarget(returnFinalTarget: true) is { } target) full = target.FullName;
            tmp = full + ".dynamic-island.tmp";
            Directory.CreateDirectory(Path.GetDirectoryName(full)!);
            if (File.Exists(full)) File.Copy(full, BackupPath(full));
            File.WriteAllText(tmp, root.ToJsonString(Output) + "\n", new UTF8Encoding(false));
            if (File.Exists(full)) File.Replace(tmp, full, null);
            else File.Move(tmp, full);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            try { File.Delete(tmp); } catch { }
            throw new HooksConfigException($"Не удалось записать {path}: {ex.Message}", ex);
        }
    }

    static string BackupPath(string full)
    {
        var stamp = full + ".dynamic-island-" + DateTime.Now.ToString("yyyyMMdd-HHmmss");
        var bak = stamp + ".bak";
        for (int i = 2; File.Exists(bak); i++) bak = $"{stamp}-{i}.bak";
        return bak;
    }
}
