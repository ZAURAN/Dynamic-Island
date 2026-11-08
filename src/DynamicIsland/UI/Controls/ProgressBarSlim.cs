using System.Windows;
using System.Windows.Input;
using System.Windows.Media;

namespace DynamicIsland.UI.Controls;

/// <summary>
/// Thin capsule progress (Value 0..1). With <see cref="IsInteractive"/> it thickens on hover and can be
/// clicked/dragged; <see cref="Seeked"/> fires on release with the fraction.
/// </summary>
public class ProgressBarSlim : FrameworkElement
{
    public static readonly DependencyProperty ValueProperty = Register(nameof(Value), 0.0);
    public static readonly DependencyProperty ThicknessProperty = Register(nameof(Thickness), 4.0);
    public static readonly DependencyProperty TrackBrushProperty =
        DependencyProperty.Register(nameof(TrackBrush), typeof(Brush), typeof(ProgressBarSlim),
            new FrameworkPropertyMetadata(IconButton.Frozen(Color.FromArgb(0x3D, 0xEB, 0xEB, 0xF5)), FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty FillBrushProperty =
        DependencyProperty.Register(nameof(FillBrush), typeof(Brush), typeof(ProgressBarSlim),
            new FrameworkPropertyMetadata(IconButton.Frozen(Colors.White), FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty IsInteractiveProperty =
        DependencyProperty.Register(nameof(IsInteractive), typeof(bool), typeof(ProgressBarSlim),
            new FrameworkPropertyMetadata(false, (d, _) => ((UIElement)d).InvalidateVisual()));

    static DependencyProperty Register(string name, double def) =>
        DependencyProperty.Register(name, typeof(double), typeof(ProgressBarSlim),
            new FrameworkPropertyMetadata(def, FrameworkPropertyMetadataOptions.AffectsRender));

    public double Value { get => (double)GetValue(ValueProperty); set => SetValue(ValueProperty, value); }
    public double Thickness { get => (double)GetValue(ThicknessProperty); set => SetValue(ThicknessProperty, value); }
    public Brush TrackBrush { get => (Brush)GetValue(TrackBrushProperty); set => SetValue(TrackBrushProperty, value); }
    public Brush FillBrush { get => (Brush)GetValue(FillBrushProperty); set => SetValue(FillBrushProperty, value); }
    public bool IsInteractive { get => (bool)GetValue(IsInteractiveProperty); set => SetValue(IsInteractiveProperty, value); }

    /// <summary>True while the user drags — don't push player position into <see cref="Value"/> meanwhile.</summary>
    public bool IsDragging { get; private set; }
    public event Action<double>? Seeked;
    /// <summary>Fires on every position change of a click or drag, for controls that apply at once (volume).</summary>
    public event Action<double>? Dragged;

    public ProgressBarSlim()
    {
        Height = 14;                       // hit area; the bar itself is Thickness tall, centered
        MouseEnter += (_, _) => InvalidateVisual();
        MouseLeave += (_, _) => InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        double t = IsInteractive && (IsMouseOver || IsDragging) ? Thickness + 2 : Thickness;
        double y = (h - t) / 2, r = t / 2;
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, w, h));     // hit-testable
        dc.DrawRoundedRectangle(TrackBrush, null, new Rect(0, y, w, t), r, r);
        double fw = Math.Clamp(Value, 0, 1) * w;
        if (fw > 0.5) dc.DrawRoundedRectangle(FillBrush, null, new Rect(0, y, Math.Max(fw, t), t), r, r);
    }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        if (!IsInteractive) return;
        IsDragging = CaptureMouse();
        Follow(e);
        e.Handled = true;
    }

    protected override void OnMouseMove(MouseEventArgs e) { if (IsDragging) Follow(e); }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (!IsDragging) return;
        Follow(e);
        IsDragging = false;
        ReleaseMouseCapture();
        Seeked?.Invoke(Value);
        e.Handled = true;
    }

    void Follow(MouseEventArgs e)
    {
        SetCurrentValue(ValueProperty, ActualWidth <= 0 ? 0 : Math.Clamp(e.GetPosition(this).X / ActualWidth, 0, 1));
        Dragged?.Invoke(Value);
    }
}
