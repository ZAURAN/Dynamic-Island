using System.IO;
using System.Text.Json;
using DynamicIsland.Platform;

namespace DynamicIsland.Core.Shelf;

/// <summary>Paths on the shelf, newest first, max 24, no duplicates (case-insensitive); persisted atomically. Not thread-safe.</summary>
public sealed class ShelfStore
{
    public const int MaxItems = 24;

    readonly string _filePath;
    readonly List<string> _items = new();

    public ShelfStore(string filePath)
    {
        _filePath = filePath;
        try
        {
            if (File.Exists(filePath))
                _items.AddRange(JsonSerializer.Deserialize<List<string>>(File.ReadAllText(filePath)) ?? []);
        }
        catch (Exception ex)
        {
            Log.Warn(ex, "shelf.json unreadable — starting with an empty shelf");
            _items.Clear();
        }
        if (_items.Count > MaxItems) _items.RemoveRange(MaxItems, _items.Count - MaxItems);
    }

    public IReadOnlyList<string> Items => _items;

    public void Add(IEnumerable<string> paths)
    {
        // a batch goes to the top in its own order: insert from its end
        foreach (var p in paths.Where(p => !string.IsNullOrWhiteSpace(p)).Reverse())
        {
            _items.RemoveAll(i => Same(i, p));
            _items.Insert(0, p);
        }
        if (_items.Count > MaxItems) _items.RemoveRange(MaxItems, _items.Count - MaxItems);
        Save();
    }

    public void Remove(string path)
    {
        if (_items.RemoveAll(i => Same(i, path)) > 0) Save();
    }

    public void Clear()
    {
        if (_items.Count == 0) return;
        _items.Clear();
        Save();
    }

    /// <summary>Drops entries that are <see cref="IsGone"/>; returns how many. File system calls — keep it off the UI thread.</summary>
    public int PruneMissing()
    {
        int n = _items.RemoveAll(IsGone);
        if (n > 0) Save();
        return n;
    }

    /// <summary>
    /// The item was deleted: its folder is there, the item is not. Network paths (UNC, mapped drives) are never checked —
    /// a dead share costs a network timeout and would wipe the item; an unreachable folder (drive out) keeps the item too.
    /// </summary>
    public static bool IsGone(string path)
    {
        try
        {
            if (IsNetwork(path) || File.Exists(path) || Directory.Exists(path)) return false;
            var parent = Path.GetDirectoryName(Path.GetFullPath(path).TrimEnd('\\', '/'));
            return parent != null && Directory.Exists(parent);
        }
        catch { return false; }                      // a path we cannot even parse: leave it to the user's ×
    }

    static bool IsNetwork(string path)
    {
        if (path.StartsWith(@"\\") || path.StartsWith("//")) return true;          // \\server\share, \\?\UNC\… (and \\?\C:\ — not worth telling apart)
        var root = Path.GetPathRoot(path);
        // a mapped or vanished drive letter; GetDriveType reads the local mount table, no round trip to the server
        return root is { Length: >= 2 } && root[1] == ':' && new DriveInfo(root).DriveType is DriveType.Network or DriveType.NoRootDirectory;
    }

    static bool Same(string a, string b) => string.Equals(a, b, StringComparison.OrdinalIgnoreCase);

    void Save()
    {
        try
        {
            var dir = Path.GetDirectoryName(_filePath);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            var tmp = _filePath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(_items, new JsonSerializerOptions { WriteIndented = true }));
            if (File.Exists(_filePath)) File.Replace(tmp, _filePath, null);
            else File.Move(tmp, _filePath);
        }
        catch (Exception ex) { Log.Error(ex, "shelf save"); }
    }
}
