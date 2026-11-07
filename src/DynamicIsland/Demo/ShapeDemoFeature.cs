using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;
using DynamicIsland.Core.Island;
using DynamicIsland.UI;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Demo;

/// <summary>
/// Demo-only placeholder activity for shape/motion checks (not an IFeatureModule — never loaded in normal runs).
/// Impersonates Media or Agents with static fake content built from the shared controls.
/// </summary>
public sealed class ShapeDemoFeature(ActivityKind kind) : IIslandFeature
{
    static readonly Color Coral = Color.FromRgb(0xD9, 0x77, 0x57);
    static readonly Color Violet = Color.FromRgb(0xBF, 0x5A, 0xF2);
    static readonly Color Green = Color.FromRgb(0x30, 0xD1, 0x58);

    bool IsMedia => Kind == ActivityKind.Media;

    public ActivityKind Kind { get; } = kind;
    public string Title => IsMedia ? "Музыка" : "Агенты";
    public string Glyph => IsMedia ? "" : "";
    public bool HasExpandedPage => true;
    public double CompactContentWidth => IsMedia ? 340 : 320;
    public double ExpandedPageHeight => IsMedia ? 132 : 150;

    public FrameworkElement CreateCompactLeft() => IsMedia
        ? Artwork(22, 6)
        : Row(Text("✱", 15, Coral, FontWeights.Bold), Text("dynamic-island", 13, Colors.White, FontWeights.SemiBold, margin: 6));

    public FrameworkElement CreateCompactRight() => IsMedia ? Bars(Coral) : Text("0:42", 13, Secondary, FontWeights.SemiBold, tabular: true);

    public FrameworkElement CreatePeek(PeekRequest request)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        FrameworkElement icon = IsMedia
            ? Artwork(44, 10)
            : new Grid { Width = 44, Height = 44, Children = { new Ellipse { Fill = new SolidColorBrush(Color.FromArgb(0x33, 0x30, 0xD1, 0x58)) }, Glyph2("", 20, Green) } };
        icon.VerticalAlignment = VerticalAlignment.Center;
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(12, 0, 8, 0) };
        texts.Children.Add(Text(IsMedia ? "Демо-трек" : "Готово · dynamic-island", 15, Colors.White, FontWeights.SemiBold, display: true));
        texts.Children.Add(Text(IsMedia ? "Исполнитель · Альбом" : "Тесты прошли: 34 из 34", 13, Secondary, FontWeights.Normal));
        Grid.SetColumn(texts, 1);
        grid.Children.Add(icon);
        grid.Children.Add(texts);
        if (IsMedia) { var b = Bars(Coral); b.VerticalAlignment = VerticalAlignment.Center; Grid.SetColumn(b, 2); grid.Children.Add(b); }
        return grid;
    }

    public FrameworkElement? CreateExpandedPage() => IsMedia ? MediaPage() : AgentsPage();

    public FrameworkElement CreateBubbleIcon() => Glyph2(Glyph, 15, IsMedia ? Coral : Green);

    public void Start() { }
    public void Stop() { }
    public void ApplyDemo(string scenario) { }

    // ── pages ──

    FrameworkElement MediaPage()
    {
        var grid = new Grid { Height = ExpandedPageHeight };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        var art = Artwork(96, 16);
        art.VerticalAlignment = VerticalAlignment.Top;
        art.Effect = new System.Windows.Media.Effects.DropShadowEffect { Color = Coral, BlurRadius = 28, ShadowDepth = 0, Opacity = 0.45 };
        grid.Children.Add(art);

        var right = new StackPanel { Margin = new Thickness(16, 2, 0, 0) };
        right.Children.Add(Text("Демо-трек", 17, Colors.White, FontWeights.SemiBold, display: true));
        right.Children.Add(Text("Исполнитель · Альбом", 13, Secondary, FontWeights.Normal));
        right.Children.Add(new ProgressBarSlim { Value = 0.36, IsInteractive = true, Margin = new Thickness(0, 12, 0, 0) });
        var times = new Grid();
        times.Children.Add(Text("1:12", 11, Secondary, FontWeights.Normal, tabular: true));
        var total = Text("3:28", 11, Secondary, FontWeights.Normal, tabular: true);
        total.HorizontalAlignment = HorizontalAlignment.Right;
        times.Children.Add(total);
        right.Children.Add(times);
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 6, 0, 0) };
        buttons.Children.Add(new IconButton { Glyph = "", Background = Brushes.Transparent, Margin = new Thickness(6, 0, 6, 0) });
        buttons.Children.Add(new IconButton { Glyph = "", Width = 40, Height = 40, FontSize = 18, Margin = new Thickness(6, 0, 6, 0) });
        buttons.Children.Add(new IconButton { Glyph = "", Background = Brushes.Transparent, Margin = new Thickness(6, 0, 6, 0) });
        right.Children.Add(buttons);
        Grid.SetColumn(right, 1);
        grid.Children.Add(right);
        return grid;
    }

    FrameworkElement AgentsPage()
    {
        var stack = new StackPanel { Height = ExpandedPageHeight };
        stack.Children.Add(Session("✱", Coral, "dynamic-island", "Правит IslandWindow.cs", "2:14", working: true));
        stack.Children.Add(new Border { Height = 1, Margin = new Thickness(0, 8, 0, 8), Background = new SolidColorBrush(Color.FromArgb(0xA6, 0x54, 0x54, 0x58)) });
        stack.Children.Add(Session(">_", Color.FromRgb(0xF5, 0xF5, 0xF7), "landing", "Готово · 34 теста прошли", "0:58", working: false));
        var controls = new Grid { Margin = new Thickness(0, 14, 0, 0) };
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(180) });
        controls.ColumnDefinitions.Add(new ColumnDefinition());
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        controls.Children.Add(new SegmentedControl { Items = ["Claude", "Codex"], SelectedIndex = 0 });
        var label = Text("Ответы из острова", 13, Colors.White, FontWeights.Normal, margin: 16);
        Grid.SetColumn(label, 1);
        controls.Children.Add(label);
        var sw = new ToggleSwitch { IsChecked = true };
        Grid.SetColumn(sw, 2);
        controls.Children.Add(sw);
        stack.Children.Add(controls);
        return stack;
    }

    static FrameworkElement Session(string glyph, Color color, string project, string action, string time, bool working)
    {
        var g = new Grid { Height = 40 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(32) });
        g.ColumnDefinitions.Add(new ColumnDefinition());
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        g.Children.Add(Text(glyph, 16, color, FontWeights.Bold));
        var t = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        t.Children.Add(Text(project, 14, Colors.White, FontWeights.SemiBold));
        t.Children.Add(Text(action, 12, Secondary, FontWeights.Normal));
        Grid.SetColumn(t, 1);
        g.Children.Add(t);
        var right = Row(working ? new ProgressRing { Value = 0.65, Width = 16, Height = 16, Thickness = 2.5, FillBrush = new SolidColorBrush(color) }
                                : Glyph2("", 14, Green),
                        Text(time, 12, Secondary, FontWeights.Normal, tabular: true, margin: 8));
        Grid.SetColumn(right, 2);
        g.Children.Add(right);
        return g;
    }

    // ── bits ──

    static readonly Color Secondary = Color.FromArgb(0x99, 0xEB, 0xEB, 0xF5);

    static Border Artwork(double size, double radius) => new()
    {
        Width = size, Height = size, CornerRadius = new CornerRadius(radius),
        Background = new LinearGradientBrush(Coral, Violet, 45),
    };

    static FrameworkElement Bars(Color c)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, Height = 16, VerticalAlignment = VerticalAlignment.Center };
        foreach (var h in new[] { 7.0, 14, 10, 16 })
            p.Children.Add(new Rectangle { Width = 3, Height = h, RadiusX = 1.5, RadiusY = 1.5, Fill = new SolidColorBrush(c), Margin = new Thickness(1, 0, 1, 0), VerticalAlignment = VerticalAlignment.Center });
        return p;
    }

    static StackPanel Row(params FrameworkElement[] items)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        foreach (var i in items) { i.VerticalAlignment = VerticalAlignment.Center; p.Children.Add(i); }
        return p;
    }

    static TextBlock Text(string text, double size, Color color, FontWeight weight, bool tabular = false, bool display = false, double margin = 0)
    {
        var t = new TextBlock
        {
            Text = text, FontSize = size, FontWeight = weight, Foreground = new SolidColorBrush(color),
            FontFamily = (FontFamily)Application.Current.FindResource(display ? "DisplayFont" : "TextFont"),
            TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(margin, 0, 0, 0),
        };
        if (tabular) System.Windows.Documents.Typography.SetNumeralAlignment(t, FontNumeralAlignment.Tabular);
        return t;
    }

    static TextBlock Glyph2(string glyph, double size, Color color) => new()
    {
        Text = glyph, FontSize = size, Foreground = new SolidColorBrush(color),
        FontFamily = (FontFamily)Application.Current.FindResource("IconFont"),
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
    };
}
