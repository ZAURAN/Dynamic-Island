using System.Windows;
using System.Windows.Media;

namespace DynamicIsland.UI.Controls;

/// <summary>Circular progress (Value 0..1), clockwise from 12 o'clock, round caps.</summary>
public class ProgressRing : FrameworkElement
{
    public static readonly DependencyProperty ValueProperty = Register(nameof(Value), 0.0);
    public static readonly DependencyProperty ThicknessProperty = Register(nameof(Thickness), 3.0);
    public static readonly DependencyProperty TrackBrushProperty = RegisterBrush(nameof(TrackBrush), Color.FromArgb(0x3D, 0x76, 0x76, 0x80));
    public static readonly DependencyProperty FillBrushProperty = RegisterBrush(nameof(FillBrush), Color.FromRgb(0xFF, 0x9F, 0x0A));

    static DependencyProperty Register(string name, double def) =>
        DependencyProperty.Register(name, typeof(double), typeof(ProgressRing),
            new FrameworkPropertyMetadata(def, FrameworkPropertyMetadataOptions.AffectsRender));
    static DependencyProperty RegisterBrush(string name, Color def) =>
        DependencyProperty.Register(name, typeof(Brush), typeof(ProgressRing),
            new FrameworkPropertyMetadata(IconButton.Frozen(def), FrameworkPropertyMetadataOptions.AffectsRender));

    public double Value { get => (double)GetValue(ValueProperty); set => SetValue(ValueProperty, value); }
    public double Thickness { get => (double)GetValue(ThicknessProperty); set => SetValue(ThicknessProperty, value); }
    public Brush TrackBrush { get => (Brush)GetValue(TrackBrushProperty); set => SetValue(TrackBrushProperty, value); }
    public Brush FillBrush { get => (Brush)GetValue(FillBrushProperty); set => SetValue(FillBrushProperty, value); }

    public ProgressRing() { Width = 20; Height = 20; }

    protected override void OnRender(DrawingContext dc)
    {
        double t = Thickness, size = Math.Min(ActualWidth, ActualHeight);
        double r = (size - t) / 2;
        if (r <= 0) return;
        var c = new Point(ActualWidth / 2, ActualHeight / 2);
        dc.DrawEllipse(null, new Pen(TrackBrush, t), c, r, r);

        double v = Math.Clamp(Value, 0, 1);
        if (v <= 0) return;
        var pen = new Pen(FillBrush, t) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };
        if (v >= 0.9999) { dc.DrawEllipse(null, pen, c, r, r); return; }
        double a = v * 2 * Math.PI;
        var start = new Point(c.X, c.Y - r);
        var end = new Point(c.X + r * Math.Sin(a), c.Y - r * Math.Cos(a));
        var g = new StreamGeometry();
        using (var ctx = g.Open())
        {
            ctx.BeginFigure(start, false, false);
            ctx.ArcTo(end, new Size(r, r), 0, v > 0.5, SweepDirection.Clockwise, true, true);
        }
        g.Freeze();
        dc.DrawGeometry(null, pen, g);
    }
}
