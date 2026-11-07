using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Media;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Battery;

/// <summary>Content of a HUD peek (battery, layout, privacy): accent is a theme brush key («GreenBrush»…).</summary>
internal sealed record HudPayload(string Glyph, string Accent, string Title, string? Subtitle = null);

/// <summary>Small view helpers shared by the timer, shelf and HUD activities. Needs the app theme resources.</summary>
internal static class ExtrasUi
{
    public static Brush Res(string key) => (Brush)Application.Current.FindResource(key);

    public static Style Style(string key) => (Style)Application.Current.FindResource(key);

    public static TextBlock Text(string text, string style) => new() { Text = text, Style = Style(style) };

    public static TextBlock GlyphText(string glyph, double size, Brush foreground) => new()
    {
        Text = glyph, FontSize = size, Foreground = foreground,
        FontFamily = (FontFamily)Application.Current.FindResource("IconFont"),
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>Round tinted badge with a glyph (peek icon).</summary>
    public static FrameworkElement Badge(string glyph, string accentKey, double size = 44)
    {
        var accent = Res(accentKey);
        var c = ((SolidColorBrush)accent).Color;
        return new Grid
        {
            Width = size, Height = size, VerticalAlignment = VerticalAlignment.Center,
            Children =
            {
                new System.Windows.Shapes.Ellipse { Fill = new SolidColorBrush(Color.FromArgb(0x33, c.R, c.G, c.B)) },
                GlyphText(glyph, size * 0.45, accent),
            },
        };
    }

    /// <summary>Icon + title + optional subtitle, the 76 DIP peek layout.</summary>
    public static FrameworkElement HudPeek(HudPayload p)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(Badge(p.Glyph, p.Accent));
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(12, 0, 0, 0) };
        texts.Children.Add(Text(p.Title, "PeekTitleText"));
        if (p.Subtitle != null) texts.Children.Add(Text(p.Subtitle, "PeekSubtitleText"));
        Grid.SetColumn(texts, 1);
        grid.Children.Add(texts);
        return grid;
    }

    public static FrameworkElement Empty() => new Border();

    /// <summary>Pill button with the Apple press feel; disabled → faded and inert.</summary>
    public static Border Chip(string text, Action click, double width = double.NaN)
    {
        var label = Text(text, "CompactText");
        label.HorizontalAlignment = HorizontalAlignment.Center;
        var chip = new Border
        {
            Height = 32, MinWidth = 32, CornerRadius = new CornerRadius(16), Padding = new Thickness(8, 0, 8, 0),
            Background = Res("ButtonFillBrush"), Cursor = System.Windows.Input.Cursors.Hand, Child = label,
        };
        if (!double.IsNaN(width)) chip.Width = width;
        chip.MouseEnter += (_, _) => chip.Background = Res("ButtonFillHoverBrush");
        chip.MouseLeave += (_, _) => chip.Background = Res("ButtonFillBrush");
        chip.MouseLeftButtonUp += (_, e) => { click(); e.Handled = true; };
        _ = new PressScale(chip);
        return chip;
    }
}

/// <summary>true → 1, false → 0.35 (disabled look for hand-made buttons).</summary>
internal sealed class DimConverter : IValueConverter
{
    public static readonly DimConverter Instance = new();
    public object Convert(object value, Type targetType, object parameter, CultureInfo culture) => value is true ? 1.0 : 0.35;
    public object ConvertBack(object value, Type targetType, object parameter, CultureInfo culture) => throw new NotSupportedException();
}
