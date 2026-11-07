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

    /// <summary>Drops entries whose file or folder no longer exists; returns how many.</summary>
    public int PruneMissing()
    {
        int n = _items.RemoveAll(p => !File.Exists(p) && !Directory.Exists(p));
        if (n > 0) Save();
        return n;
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
