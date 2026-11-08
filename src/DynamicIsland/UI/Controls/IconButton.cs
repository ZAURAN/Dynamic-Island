using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI.Controls;

/// <summary>Round glyph button (Segoe Fluent Icons); press shrinks to 0.94 and springs back.</summary>
public class IconButton : Button
{
    public static readonly DependencyProperty GlyphProperty =
        DependencyProperty.Register(nameof(Glyph), typeof(string), typeof(IconButton), new PropertyMetadata(""));

    public static readonly DependencyProperty IconProperty =
        DependencyProperty.Register(nameof(Icon), typeof(Geometry), typeof(IconButton),
            new PropertyMetadata(null, (d, e) => ((IconButton)d).Swap((Geometry?)e.OldValue)));

    public static readonly DependencyProperty HoverBackgroundProperty =
        DependencyProperty.Register(nameof(HoverBackground), typeof(Brush), typeof(IconButton),
            new PropertyMetadata(Frozen(Color.FromArgb(0x5C, 0x76, 0x76, 0x80))));

    public string Glyph { get => (string)GetValue(GlyphProperty); set => SetValue(GlyphProperty, value); }
    public Geometry? Icon { get => (Geometry?)GetValue(IconProperty); set => SetValue(IconProperty, value); }
    public Brush HoverBackground { get => (Brush)GetValue(HoverBackgroundProperty); set => SetValue(HoverBackgroundProperty, value); }

    Path? _icon, _old;

    public IconButton() => _ = new PressScale(this);

    public override void OnApplyTemplate()
    {
        base.OnApplyTemplate();
        _icon = GetTemplateChild("PART_Icon") as Path;
        _old = GetTemplateChild("PART_Old") as Path;
    }

    /// <summary>Crossfades from the previous icon. No blur: this window renders in software.</summary>
    void Swap(Geometry? previous)
    {
        if (previous == null || Icon == null || _icon == null || _old == null || !IsLoaded || IslandMotion.Reduced) return;
        _old.Data = previous;
        Fade(_icon, 0, 1, 0.85, 1);
        Fade(_old, 1, 0, 1, 0.85);
    }

    static void Fade(Path path, double fromOpacity, double toOpacity, double fromScale, double toScale)
    {
        var duration = TimeSpan.FromMilliseconds(160);
        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
        path.BeginAnimation(OpacityProperty, new DoubleAnimation(fromOpacity, toOpacity, duration) { EasingFunction = ease });
        var scale = new ScaleTransform();
        path.RenderTransform = scale;
        var grow = new DoubleAnimation(fromScale, toScale, duration) { EasingFunction = ease };
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, grow);
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, grow);
    }

    internal static Brush Frozen(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
}

/// <summary>Windows «animation effects» setting: when off, nothing spins, shakes or overshoots.</summary>
internal static class IslandMotion
{
    public static bool Reduced => !SystemParameters.ClientAreaAnimation;
}

/// <summary>Attaches the Apple press feel (0.94, spring back) to any element.</summary>
public sealed class PressScale
{
    readonly Spring _scale = new(1, 0.25, 0.9);
    readonly ScaleTransform _transform = new(1, 1);
    readonly Func<double, bool> _frame;

    public PressScale(UIElement element)
    {
        element.RenderTransformOrigin = new Point(0.5, 0.5);
        element.RenderTransform = _transform;
        _frame = Frame;
        element.PreviewMouseLeftButtonDown += (_, _) => Go(0.94, 0.18, 1.0);
        element.PreviewMouseLeftButtonUp += (_, _) => Go(1, 0.35, 0.6);
        element.MouseLeave += (_, _) => { if (_scale.Target != 1) Go(1, 0.35, 0.6); };
    }

    void Go(double target, double response, double damping)
    {
        _scale.Retune(response, damping);
        _scale.Target = target;
        SpringDriver.Run(_frame);
    }

    bool Frame(double dt)
    {
        bool moving = _scale.Step(dt);
        _transform.ScaleX = _transform.ScaleY = _scale.Value;
        return moving;
    }
}

/// <summary>Height → CornerRadius(height / 2) for capsules and circles.</summary>
public sealed class HalfConverter : IValueConverter
{
    public static readonly HalfConverter Instance = new();
    public object Convert(object value, Type targetType, object parameter, CultureInfo culture)
        => new CornerRadius(value is double d ? d / 2 : 0);
    public object ConvertBack(object value, Type targetType, object parameter, CultureInfo culture)
        => throw new NotSupportedException();
}
