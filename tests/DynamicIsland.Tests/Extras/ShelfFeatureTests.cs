using System.IO;
using System.Reflection;
using System.Runtime.ExceptionServices;
using System.Threading;
using System.Windows;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Core.Shelf;
using DynamicIsland.Features.Shelf;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Extras;

public sealed class ShelfFeatureTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-shelffeat-" + Guid.NewGuid().ToString("N"));
    public ShelfFeatureTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    FeatureContext Ctx()
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        return new FeatureContext(new ActivityHub(), new AppPaths(_dir), store, store.Load(), Dispatcher.CurrentDispatcher, false, AppArgs.Parse([]))
;
    }

    static IDataObject Files(params string[] paths)
    {
        var d = new DataObject();
        d.SetData(DataFormats.FileDrop, paths);
        return d;
    }

    [Fact]
    public void Only_file_drags_count()
    {
        Assert.True(ShelfFeature.HasFiles(Files("C:\\a.txt")));
        Assert.False(ShelfFeature.HasFiles(new DataObject(DataFormats.Text, "hello")));
    }

    [Fact]
    public void Dragging_a_row_out_carries_the_file_as_a_FileDrop()
    {
        var data = ShelfFeature.CreateDragData("C:\\docs\\a.txt");
        Assert.True(data.GetDataPresent(DataFormats.FileDrop));
        Assert.Equal(new[] { "C:\\docs\\a.txt" }, (string[])data.GetData(DataFormats.FileDrop)!);
    }

    [Fact]
    public void Dropped_files_land_newest_first_in_the_view_and_on_disk()
    {
        var f = new ShelfFeature(Ctx());
        f.Start();
        f.AddFiles(["C:\\a.txt"]);
        f.AddFiles(["C:\\b.txt", "C:\\c.txt"]);

        Assert.Equal(["C:\\b.txt", "C:\\c.txt", "C:\\a.txt"], f.ViewModel.Items);
        Assert.Equal(f.ViewModel.Items, new ShelfStore(Path.Combine(_dir, "shelf.json")).Items);
    }

    /// <summary>Runs this thread's dispatcher (where the feature marshals its results) until <paramref name="done"/>.</summary>
    static void PumpUntil(Func<bool> done)
    {
        var sw = System.Diagnostics.Stopwatch.StartNew();
        while (!done() && sw.Elapsed < TimeSpan.FromSeconds(10))
        {
            Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.Background);
            Thread.Sleep(5);
        }
    }

    [Fact]
    public void Missing_files_are_dropped_from_the_shelf_when_it_starts()
    {
        var real = Path.Combine(_dir, "real.txt");
        File.WriteAllText(real, "x");
        var gone = Path.Combine(_dir, "gone.txt");                      // its folder is here, the file is not
        new ShelfStore(Path.Combine(_dir, "shelf.json")).Add([real, gone]);

        var f = new ShelfFeature(Ctx());
        f.Start();
        PumpUntil(() => f.ViewModel.Items.Count == 1);

        Assert.Equal([real], f.ViewModel.Items);
    }

    [Fact]
    public void A_hanging_existence_check_blocks_neither_start_nor_a_click()
    {
        // a share that stopped answering: each check sits in the network timeout
        var item = Path.Combine(_dir, "gone.txt");
        var shelfJson = Path.Combine(_dir, "shelf.json");
        new ShelfStore(shelfJson).Add([item]);
        using var network = new ManualResetEventSlim();
        var f = new ShelfFeature(Ctx()) { IsGone = _ => { network.Wait(TimeSpan.FromSeconds(3)); return true; } };   // true: nothing is ever opened

        var sw = System.Diagnostics.Stopwatch.StartNew();
        f.Start();
        var click = f.Open(item);
        Assert.True(sw.ElapsedMilliseconds < 1000, $"the UI thread waited {sw.ElapsedMilliseconds} ms");
        Assert.Equal([item], f.ViewModel.Items);                       // shown as is while the check runs

        network.Set();
        PumpUntil(() => f.ViewModel.Items.Count == 0 && click.IsCompleted);
        Assert.Empty(f.ViewModel.Items);
        Assert.Empty(new ShelfStore(shelfJson).Items);
    }

    [Fact]
    public void A_file_drag_over_the_island_opens_the_shelf_ahead_of_the_drop_and_pins_it()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var ctx = Ctx();
            var feature = new ShelfFeature(ctx);
            var window = new IslandWindow(new ActivityHub(), [feature], () => settings);
            ctx.Island = window;                              // as the app does, before any Start()
            try
            {
                feature.Start();

                Assert.False(feature.OnDragEnter(new DataObject(DataFormats.Text, "no")));
                Assert.NotEqual(IslandMode.Expanded, window.Visual?.Mode);

                Assert.True(feature.OnDragEnter(Files("C:\\a.txt")));
                Assert.True(feature.ViewModel.IsDragOver);
                Assert.Equal(IslandMode.Expanded, window.Visual!.Mode);
                Assert.Equal(ActivityKind.Shelf, window.Visual.Content);

                feature.OnDragEnd();
                Assert.False(feature.ViewModel.IsDragOver);
            }
            finally { window.Close(); }
        });
    }

    // DragEventArgs has no public constructor; build it by reflection and raise it on our own window (no real drag, no mouse)
    static DragEventArgs DragArgs(RoutedEvent ev, IDataObject data, IslandWindow target)
    {
        var ctor = typeof(DragEventArgs).GetConstructors(BindingFlags.Instance | BindingFlags.NonPublic).Single();
        var args = (DragEventArgs)ctor.Invoke([data, DragDropKeyStates.None, DragDropEffects.Copy | DragDropEffects.Move, target, new Point(10, 10)]);
        args.RoutedEvent = ev;
        return args;
    }

    [Fact]
    public void Drag_events_on_the_island_window_drive_the_shelf_end_to_end()
    {
        RunSta(() =>
        {
            if (Application.Current == null) new App().InitializeComponent();
            var settings = new AppSettings();
            var ctx = Ctx();
            var feature = new ShelfFeature(ctx);
            var window = new IslandWindow(new ActivityHub(), [feature], () => settings);
            ctx.Island = window;
            try
            {
                feature.Start();
                var enter = DragArgs(DragDrop.DragEnterEvent, Files("C:\a.txt"), window);
                window.RaiseEvent(enter);
                Assert.Equal(DragDropEffects.Copy, enter.Effects);
                Assert.Equal(IslandMode.Expanded, window.Visual!.Mode);
                Assert.True(feature.ViewModel.IsDragOver);

                window.RaiseEvent(DragArgs(DragDrop.DragLeaveEvent, Files("C:\a.txt"), window));
                Assert.False(feature.ViewModel.IsDragOver);

                window.RaiseEvent(DragArgs(DragDrop.DragEnterEvent, Files("C:\a.txt"), window));
                window.RaiseEvent(DragArgs(DragDrop.DropEvent, Files("C:\a.txt", "C:\b.txt"), window));
                Assert.False(feature.ViewModel.IsDragOver);
                Assert.Equal(["C:\a.txt", "C:\b.txt"], feature.ViewModel.Items);

                feature.Stop();                                   // switched off: further drops are ignored
                window.RaiseEvent(DragArgs(DragDrop.DropEvent, Files("C:\\c.txt"), window));
                Assert.Equal(2, feature.ViewModel.Items.Count);
            }
            finally { window.Close(); }
        });
    }

    static void RunSta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) ExceptionDispatchInfo.Throw(error);
    }
}
