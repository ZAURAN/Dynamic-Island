using System.Windows;
using System.Windows.Media;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI;

/// <summary>
/// The island outline in shape coordinates (y = 0 is the top of the shape): a rounded rectangle, all four corners with
/// one radius. Tolerates spring overshoot (negative/odd values are clamped).
/// </summary>
public static class IslandShapeGeometry
{
    static double Radius(IslandSize s) =>
        Math.Clamp(s.BottomRadius, 0, Math.Max(0, Math.Min(s.Width / 2, s.Height / 2)));

    public static StreamGeometry Build(IslandSize size, double centerX)
    {
        double w = Math.Max(0, size.Width), h = Math.Max(0, size.Height);
        double r = Radius(size with { Width = w, Height = h });
        double left = centerX - w / 2, right = centerX + w / 2;

        var g = new StreamGeometry { FillRule = FillRule.Nonzero };
        if (w > 0.01 && h > 0.01)
        {
            using var c = g.Open();
            var corner = new Size(r, r);
            c.BeginFigure(new Point(left + r, 0), true, true);
            c.LineTo(new Point(right - r, 0), true, true);
            if (r > 0) c.ArcTo(new Point(right, r), corner, 0, false, SweepDirection.Clockwise, true, true);
            c.LineTo(new Point(right, h - r), true, true);
            if (r > 0) c.ArcTo(new Point(right - r, h), corner, 0, false, SweepDirection.Clockwise, true, true);
            c.LineTo(new Point(left + r, h), true, true);
            if (r > 0) c.ArcTo(new Point(left, h - r), corner, 0, false, SweepDirection.Clockwise, true, true);
            c.LineTo(new Point(left, r), true, true);
            if (r > 0) c.ArcTo(new Point(left + r, 0), corner, 0, false, SweepDirection.Clockwise, true, true);
        }
        g.Freeze();
        return g;
    }
}
