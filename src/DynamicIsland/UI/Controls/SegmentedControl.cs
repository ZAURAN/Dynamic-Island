using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI.Controls;

/// <summary>iOS segmented control: equal segments, the selection pill slides on a spring.</summary>
public class SegmentedControl : UserControl
{
    public static readonly DependencyProperty SelectedIndexProperty =
        DependencyProperty.Register(nameof(SelectedIndex), typeof(int), typeof(SegmentedControl),
            new FrameworkPropertyMetadata(0, FrameworkPropertyMetadataOptions.BindsTwoWayByDefault,
                (d, _) => ((SegmentedControl)d).OnSelectedChanged()));

    public static readonly DependencyProperty ThumbBrushProperty =
        DependencyProperty.Register(nameof(ThumbBrush), typeof(Brush), typeof(SegmentedControl),
            new PropertyMetadata(IconButton.Frozen(Color.FromRgb(0x6E, 0x6E, 0x73)), (d, e) => ((SegmentedControl)d)._thumb.Background = (Brush)e.NewValue));

    public int SelectedIndex { get => (int)GetValue(SelectedIndexProperty); set => SetValue(SelectedIndexProperty, value); }
    public Brush ThumbBrush { get => (Brush)GetValue(ThumbBrushProperty); set => SetValue(ThumbBrushProperty, value); }

    /// <summary>Raised with the new index after a user click.</summary>
    public event Action<int>? SelectionChanged;

    readonly Border _thumb = new() { CornerRadius = new CornerRadius(13), HorizontalAlignment = HorizontalAlignment.Left };
    readonly TranslateTransform _thumbX = new();
    readonly UniformGrid _cells = new() { Rows = 1 };
    readonly Spring _x = new(0, 0.36, 0.8);
    readonly Func<double, bool> _frame;
    IReadOnlyList<string> _items = [];
    bool _snapped;

    public SegmentedControl()
    {
        _frame = Frame;
        Height = 30;
        FontSize = 13;
        FontWeight = FontWeights.SemiBold;
        Foreground = IconButton.Frozen(Colors.White);
        Background = IconButton.Frozen(Color.FromArgb(0x3D, 0x76, 0x76, 0x80));
        _thumb.Background = ThumbBrush;
        _thumb.RenderTransform = _thumbX;
        var root = new Border
        {
            CornerRadius = new CornerRadius(15), Padding = new Thickness(2),
            Child = new Grid { Children = { _thumb, _cells } },
        };
        root.SetBinding(Border.BackgroundProperty, new System.Windows.Data.Binding(nameof(Background)) { Source = this });
        Content = root;
        SizeChanged += (_, e) =>
        {
            // UserControl paints its own Background as a square: round it off with the same radius as the track.
            Clip = new RectangleGeometry(new Rect(0, 0, e.NewSize.Width, e.NewSize.Height), 15, 15);
            Layout(snap: true);
        };
    }

    public IReadOnlyList<string> Items
    {
        get => _items;
        set
        {
            _items = value;
            _cells.Children.Clear();
            for (int i = 0; i < value.Count; i++)
            {
                int index = i;
                var cell = new Border
                {
                    Background = Brushes.Transparent, Cursor = Cursors.Hand,
                    Child = new TextBlock
                    {
                        Text = value[i], HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                        TextTrimming = TextTrimming.CharacterEllipsis,
                    },
                };
                cell.MouseLeftButtonUp += (_, _) =>
                {
                    if (SelectedIndex == index) return;
                    SelectedIndex = index;
                    SelectionChanged?.Invoke(index);
                };
                _cells.Children.Add(cell);
            }
            Layout(snap: true);
        }
    }

    double SegmentWidth => _items.Count == 0 ? 0 : Math.Max(0, ActualWidth - 4) / _items.Count;

    void OnSelectedChanged() => Layout(snap: !_snapped);

    void Layout(bool snap)
    {
        if (_items.Count == 0 || ActualWidth <= 0) return;
        _thumb.Width = SegmentWidth;
        double x = Math.Clamp(SelectedIndex, 0, _items.Count - 1) * SegmentWidth;
        if (snap) { _x.Snap(x); _thumbX.X = x; _snapped = true; return; }
        _x.Target = x;
        SpringDriver.Run(_frame);
    }

    bool Frame(double dt)
    {
        bool moving = _x.Step(dt);
        _thumbX.X = _x.Value;
        return moving;
    }
}
