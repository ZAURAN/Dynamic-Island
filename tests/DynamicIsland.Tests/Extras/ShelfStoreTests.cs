using System.IO;
using DynamicIsland.Core.Shelf;

namespace DynamicIsland.Tests.Extras;

public sealed class ShelfStoreTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-shelf-" + Guid.NewGuid().ToString("N"));
    string JsonPath => Path.Combine(_dir, "shelf.json");

    public ShelfStoreTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    string Make(string name)
    {
        var p = Path.Combine(_dir, name);
        File.WriteAllText(p, "x");
        return p;
    }

    [Fact]
    public void Newest_first_and_a_batch_keeps_its_own_order()
    {
        var s = new ShelfStore(JsonPath);
        s.Add(["C:\\a", "C:\\b"]);
        s.Add(["C:\\c"]);
        Assert.Equal(["C:\\c", "C:\\a", "C:\\b"], s.Items);
    }

    [Fact]
    public void Adding_again_moves_to_the_top_without_a_duplicate_case_insensitively()
    {
        var s = new ShelfStore(JsonPath);
        s.Add(["C:\\a", "C:\\b"]);
        s.Add(["c:\\B"]);
        Assert.Equal(["c:\\B", "C:\\a"], s.Items);
    }

    [Fact]
    public void Keeps_at_most_24_dropping_the_oldest()
    {
        var s = new ShelfStore(JsonPath);
        s.Add(Enumerable.Range(1, 30).Select(i => $"C:\\f{i}"));
        Assert.Equal(24, s.Items.Count);
        Assert.Equal("C:\\f1", s.Items[0]);
        Assert.Equal("C:\\f24", s.Items[^1]);
    }

    [Fact]
    public void Survives_a_restart()
    {
        new ShelfStore(JsonPath).Add(["C:\\a", "C:\\b"]);
        Assert.Equal(["C:\\a", "C:\\b"], new ShelfStore(JsonPath).Items);
    }

    [Fact]
    public void Remove_and_Clear_persist()
    {
        var s = new ShelfStore(JsonPath);
        s.Add(["C:\\a", "C:\\b", "C:\\c"]);
        s.Remove("c:\\B");
        Assert.Equal(["C:\\a", "C:\\c"], new ShelfStore(JsonPath).Items);
        s.Clear();
        Assert.Empty(new ShelfStore(JsonPath).Items);
    }

    [Fact]
    public void PruneMissing_drops_deleted_files_and_reports_how_many()
    {
        var keep = Make("keep.txt");
        var gone = Make("gone.txt");
        var s = new ShelfStore(JsonPath);
        s.Add([keep, gone]);
        File.Delete(gone);
        Assert.Equal(1, s.PruneMissing());
        Assert.Equal([keep], s.Items);
        Assert.Equal([keep], new ShelfStore(JsonPath).Items);
        Assert.Equal(0, s.PruneMissing());
    }

    [Fact]
    public void PruneMissing_never_checks_network_paths_and_keeps_items_whose_folder_is_unreachable()
    {
        const string share = @"\\di-test.invalid\share\Отчёт.pdf";              // a share that does not answer
        var noFolder = Path.Combine(_dir, "unplugged", "a.txt");                 // its folder is gone too: drive out, tree moved
        var gone = Make("gone.txt");
        File.Delete(gone);                                                       // folder here, file not: the only one dropped
        var s = new ShelfStore(JsonPath);
        s.Add([share, noFolder, gone]);

        var sw = System.Diagnostics.Stopwatch.StartNew();
        Assert.Equal(1, s.PruneMissing());
        Assert.True(sw.ElapsedMilliseconds < 500, $"took {sw.ElapsedMilliseconds} ms — the share was looked up");
        Assert.Equal([share, noFolder], s.Items);
        Assert.False(ShelfStore.IsGone(share));
    }

    [Fact]
    public void Folders_count_as_existing()
    {
        var s = new ShelfStore(JsonPath);
        s.Add([_dir]);
        Assert.Equal(0, s.PruneMissing());
    }

    [Fact]
    public void A_corrupt_file_gives_an_empty_shelf_and_does_not_throw()
    {
        File.WriteAllText(JsonPath, "{not json");
        var s = new ShelfStore(JsonPath);
        Assert.Empty(s.Items);
        s.Add(["C:\\a"]);
        Assert.Equal(["C:\\a"], new ShelfStore(JsonPath).Items);
    }
}
