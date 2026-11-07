using System.Collections.ObjectModel;
using System.Collections.Specialized;
using System.ComponentModel;
using System.IO;
using System.Runtime.CompilerServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using Rectangle = System.Windows.Shapes.Rectangle;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Shelf;
using DynamicIsland.Features.Battery;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Shelf;

/// <summary>What the shelf page shows. Items are full paths, newest first.</summary>
public sealed class ShelfViewModel : INotifyPropertyChanged
{
    bool _dragOver;
    public ObservableCollection<string> Items { get; } = new();
    public bool IsDragOver { get => _dragOver; set { if (_dragOver == value) return; _dragOver = value; Raise(); } }
    public event PropertyChangedEventHandler? PropertyChanged;
    void Raise([CallerMemberName] string? n = null) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(n));
}

/// <summary>
/// The file shelf: drop files on the island (it opens ahead of the drop), drag them out into Explorer or an app,
/// click to open, × to remove. Persisted in <c>shelf.json</c>. UI thread only.
/// </summary>
public sealed class ShelfFeature(FeatureContext ctx) : IIslandFeature
{
    const int VisibleRows = 4;
    const double RowHeight = 38, HeaderHeight = 36;

    ShelfStore? _store;
    IslandWindow? _island;                           // the window we subscribed to
    bool _dragging;

    public ActivityKind Kind => ActivityKind.Shelf;
    public string Title => "Полка";
    public string Glyph => "\uE8B7";
    public bool HasExpandedPage => true;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => Math.Max(96, HeaderHeight + Math.Min(ViewModel.Items.Count, VisibleRows) * RowHeight);

    internal ShelfViewModel ViewModel { get; } = new();

    /// <summary>The item was deleted (<see cref="ShelfStore.IsGone"/>); tests put a hanging check here.</summary>
    internal Func<string, bool> IsGone { get; init; } = ShelfStore.IsGone;

    // ───────────────────────────── lifecycle ─────────────────────────────

    public void Start()
    {
        Sync();
        _ = DropGoneAsync(EnsureStore().Items.ToList());
        if (ctx.Island is { } w && _island == null)
        {
            _island = w;
            w.FilesDropped += AddFiles;
            w.DragEnter += OnDragEvent;
            w.DragOver += OnDragEvent;
            w.DragLeave += OnDragLeave;
            w.Drop += OnDropped;
        }
    }

    public void Stop()
    {
        if (_island is { } w)
        {
            w.FilesDropped -= AddFiles;
            w.DragEnter -= OnDragEvent;
            w.DragOver -= OnDragEvent;
            w.DragLeave -= OnDragLeave;
            w.Drop -= OnDropped;
            _island = null;
        }
        OnDragEnd();
    }

    ShelfStore EnsureStore() => _store ??= new ShelfStore(Path.Combine(ctx.Paths.DataDir, "shelf.json"));

    // ───────────────────────────── dragging in ─────────────────────────────

    internal static bool HasFiles(IDataObject data) => data.GetDataPresent(DataFormats.FileDrop);

    /// <summary>A file drag is over the island: open the shelf with the drop zone and keep it open.</summary>
    internal bool OnDragEnter(IDataObject data)
    {
        if (!HasFiles(data)) return false;
        ViewModel.IsDragOver = true;
        if (!_dragging)
        {
            _dragging = true;
            ctx.Island?.ExpandTo(ActivityKind.Shelf);
            ctx.Island?.SetPinned(true);
        }
        return true;
    }

    internal void OnDragEnd()
    {
        ViewModel.IsDragOver = false;
        if (!_dragging) return;
        _dragging = false;
        ctx.Island?.SetPinned(false);
    }

    void OnDragEvent(object sender, DragEventArgs e)
    {
        if (!OnDragEnter(e.Data)) return;
        e.Effects = DragDropEffects.Copy;
        e.Handled = true;
    }

    void OnDragLeave(object sender, DragEventArgs e) => OnDragEnd();

    void OnDropped(object sender, DragEventArgs e) => OnDragEnd();

    /// <summary>Island.FilesDropped: put the files on the shelf (folders too).</summary>
    internal void AddFiles(IReadOnlyList<string> files)
    {
        EnsureStore().Add(files);
        Sync();
    }

    void Remove(string path)
    {
        EnsureStore().Remove(path);
        Sync();
    }

    void Clear()
    {
        EnsureStore().Clear();
        Sync();
    }

    void Sync()
    {
        var items = EnsureStore().Items;
        if (!items.SequenceEqual(ViewModel.Items))
        {
            ViewModel.Items.Clear();
            foreach (var p in items) ViewModel.Items.Add(p);
        }
        ctx.Island?.RequestLayout();                 // the page height follows the number of rows
    }

    // ───────────────────────────── dragging out, opening ─────────────────────────────

    internal static DataObject CreateDragData(string path)
    {
        var data = new DataObject();
        data.SetData(DataFormats.FileDrop, new[] { path });
        return data;
    }

    void DragOut(DependencyObject source, string path)
    {
        ctx.Island?.SetPinned(true);                 // the panel must stay while the user drags
        try { DragDrop.DoDragDrop(source, CreateDragData(path), DragDropEffects.Copy); }
        catch (Exception ex) { Log.Error(ex, "shelf drag out"); }
        finally { ctx.Island?.SetPinned(false); }
    }

    /// <summary>Existence checks never run on the UI thread: a dead share would freeze the island for its network timeout.</summary>
    async Task DropGoneAsync(IReadOnlyList<string> paths)
    {
        var isGone = IsGone;
        List<string> gone;
        try { gone = await Task.Run(() => paths.Where(isGone).ToList()).ConfigureAwait(false); }
        catch (Exception ex) { Log.Warn(ex, "shelf check"); return; }
        if (gone.Count > 0) await Drop(gone);
    }

    Task Drop(IReadOnlyList<string> gone) => ctx.Ui.InvokeAsync(() =>
    {
        foreach (var p in gone) EnsureStore().Remove(p);
        Sync();
    }).Task;

    /// <summary>A click: check and ShellExecute off the UI thread — ShellExecute on a dead share blocks just the same.</summary>
    internal Task Open(string path) => Task.Run(async () =>
    {
        if (IsGone(path)) { await Drop([path]); return; }
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(path) { UseShellExecute = true }); }
        catch (Exception ex) { Log.Warn(ex, "shelf open " + path); }
    });

    // ───────────────────────────── views ─────────────────────────────

    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("BlueBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(new HudPayload(Glyph, "BlueBrush", "Положено на полку"));

    public FrameworkElement? CreateExpandedPage() => new ShelfPage(this);

    sealed class ShelfPage : Grid
    {
        readonly ShelfFeature _f;
        readonly StackPanel _body = new();

        public ShelfPage(ShelfFeature f)
        {
            _f = f;
            AllowDrop = true;
            Height = f.ExpandedPageHeight;
            RowDefinitions.Add(new RowDefinition { Height = new GridLength(HeaderHeight) });
            RowDefinitions.Add(new RowDefinition());
            Children.Add(Header());
            Grid.SetRow(_body, 1);
            Children.Add(_body);

            var zone = DropZone();
            Grid.SetRowSpan(zone, 2);
            zone.SetBinding(VisibilityProperty, new Binding(nameof(ShelfViewModel.IsDragOver))
            { Source = f.ViewModel, Converter = new BooleanToVisibilityConverter() });
            Children.Add(zone);

            Rebuild();
            Loaded += (_, _) => { f.ViewModel.Items.CollectionChanged += OnItems; Rebuild(); };
            Unloaded += (_, _) => f.ViewModel.Items.CollectionChanged -= OnItems;
        }

        void OnItems(object? s, NotifyCollectionChangedEventArgs e) => Rebuild();

        FrameworkElement Header()
        {
            var dock = new DockPanel { Margin = new Thickness(0, 0, 0, 8) };
            var clear = ExtrasUi.Chip("Очистить", _f.Clear);
            clear.Height = 26;
            clear.Padding = new Thickness(14, 0, 14, 0);
            DockPanel.SetDock(clear, Dock.Right);
            clear.SetBinding(VisibilityProperty, new Binding("Count")
            { Source = _f.ViewModel.Items, Converter = new CountToVisibility() });
            dock.Children.Add(clear);
            dock.Children.Add(ExtrasUi.Text("Полка", "TitleText"));
            return dock;
        }

        static FrameworkElement DropZone()
        {
            var text = ExtrasUi.Text("Отпустите, чтобы положить на полку", "CompactText");
            text.Foreground = ExtrasUi.Res("BlueBrush");
            text.HorizontalAlignment = HorizontalAlignment.Center;
            return new Grid
            {
                Background = Brushes.Black,                       // hides the list while dragging
                Children =
                {
                    new Rectangle
                    {
                        RadiusX = 14, RadiusY = 14, Stroke = ExtrasUi.Res("BlueBrush"), StrokeThickness = 1.5,
                        StrokeDashArray = new DoubleCollection { 4, 3 }, Margin = new Thickness(1),
                        Fill = new SolidColorBrush(Color.FromArgb(0x1A, 0x0A, 0x84, 0xFF)),
                    },
                    ExtrasUi.GlyphText("\uE896", 22, ExtrasUi.Res("BlueBrush")) is var g ? Stack(g, text) : text,
                },
            };
        }

        static FrameworkElement Stack(FrameworkElement icon, FrameworkElement text)
        {
            icon.Margin = new Thickness(0, 0, 0, 6);
            return new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { icon, text } };
        }

        void Rebuild()
        {
            _body.Children.Clear();
            var items = _f.ViewModel.Items;
            if (items.Count == 0)
            {
                var hint = ExtrasUi.Text("Перетащите файлы на остров — они останутся здесь", "CaptionText");
                hint.HorizontalAlignment = HorizontalAlignment.Center;
                hint.Margin = new Thickness(0, 14, 0, 0);
                _body.Children.Add(hint);
                return;
            }
            var list = new StackPanel();
            foreach (var path in items) list.Children.Add(Row(path));
            _body.Children.Add(new ScrollViewer
            {
                MaxHeight = VisibleRows * RowHeight, Content = list,
                VerticalScrollBarVisibility = items.Count > VisibleRows ? ScrollBarVisibility.Auto : ScrollBarVisibility.Disabled,
            });
        }

        FrameworkElement Row(string path)
        {
            // ponytail: icon by name only — no disk access while the page builds (a dead share would freeze it);
            // a folder named like «v1.2» gets the file icon. Remember the kind at drop time if that ever matters.
            bool isFolder = Path.GetExtension(path).Length == 0;
            var name = ExtrasUi.Text(Path.GetFileName(path.TrimEnd('\\', '/')) is { Length: > 0 } n ? n : path, "BodyText");
            name.Margin = new Thickness(0, 0, 8, 0);
            var icon = ExtrasUi.GlyphText(isFolder ? "\uE8B7" : "\uE8A5", 16, ExtrasUi.Res("TextSecondaryBrush"));
            var remove = new IconButton
            {
                Glyph = "\uE711", Width = 26, Height = 26, FontSize = 11, Background = Brushes.Transparent,
                VerticalAlignment = VerticalAlignment.Center, ToolTip = "Убрать с полки",
            };
            remove.Click += (_, _) => _f.Remove(path);

            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(32) });
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(icon);
            Grid.SetColumn(name, 1);
            grid.Children.Add(name);
            Grid.SetColumn(remove, 2);
            grid.Children.Add(remove);

            var row = new Border
            {
                Height = RowHeight - 4, Margin = new Thickness(0, 0, 0, 4), CornerRadius = new CornerRadius(8),
                Background = Brushes.Transparent, Cursor = Cursors.Hand, ToolTip = path, Child = grid,
            };
            row.MouseEnter += (_, _) => row.Background = ExtrasUi.Res("ButtonFillBrush");
            row.MouseLeave += (_, _) => row.Background = Brushes.Transparent;

            Point? pressedAt = null;
            bool dragged = false;
            row.PreviewMouseLeftButtonDown += (_, e) => { pressedAt = e.GetPosition(row); dragged = false; };
            row.MouseMove += (_, e) =>
            {
                if (pressedAt is not { } p || e.LeftButton != MouseButtonState.Pressed || dragged) return;
                var d = e.GetPosition(row) - p;
                if (Math.Abs(d.X) < SystemParameters.MinimumHorizontalDragDistance
                    && Math.Abs(d.Y) < SystemParameters.MinimumVerticalDragDistance) return;
                dragged = true;
                pressedAt = null;
                _f.DragOut(row, path);
            };
            row.MouseLeftButtonUp += (_, _) => { pressedAt = null; if (!dragged) _ = _f.Open(path); };
            row.MouseLeave += (_, _) => pressedAt = null;
            return row;
        }
    }

    sealed class CountToVisibility : IValueConverter
    {
        public object Convert(object value, Type targetType, object parameter, System.Globalization.CultureInfo culture) =>
            value is int n && n > 0 ? Visibility.Visible : Visibility.Collapsed;
        public object ConvertBack(object value, Type targetType, object parameter, System.Globalization.CultureInfo culture) =>
            throw new NotSupportedException();
    }

    // ───────────────────────────── demo ─────────────────────────────

    public void ApplyDemo(string scenario)
    {
        if (scenario is not ("shelf" or "shelf-drop")) return;
        ViewModel.Items.Clear();
        foreach (var p in new[]
        {
            @"C:\Users\demo\Документы\Отчёт за квартал.pdf",
            @"C:\Users\demo\Изображения\Скриншот 2026-11-07.png",
            @"C:\Users\demo\Загрузки\installer-setup.exe",
            @"C:\Users\demo\Проекты\Лендинг",
        }) ViewModel.Items.Add(p);
        ViewModel.IsDragOver = scenario == "shelf-drop";
        ctx.Island?.ExpandTo(ActivityKind.Shelf);
        ctx.Island?.SetPinned(true);
    }
}
