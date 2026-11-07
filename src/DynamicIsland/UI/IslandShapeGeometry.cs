using System.Windows;
using System.Windows.Media;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI;

/// <summary>
/// The MacBook-notch outline: flat top on y = 0, concave «shoulders» flaring into the screen edge at both top
/// corners, rounded bottom corners. Tolerates spring overshoot (negative/odd values are clamped).
/// </summary>
public static class IslandShapeGeometry
{
    /// <summary>Actual shoulder radius for a size: never taller than the straight side (h − R).</summary>
    public static double ShoulderFor(IslandSize size, double shoulder) =>
        Math.Clamp(Math.Min(shoulder, size.Height - Radius(size)), 0, shoulder);

    /// <summary>
    /// Horizontal flare of the shoulder. Stays at the full radius while the straight side is at least 2.5 DIP tall
    /// (so the 5 DIP sliver keeps 8 DIP shoulders as an elliptical arc) and only fades out as the shape collapses to nothing.
    /// </summary>
    public static double ShoulderX(IslandSize size, double shoulder) =>
        shoulder * Math.Clamp(ShoulderFor(size, shoulder) / Math.Min(shoulder, 2.5), 0, 1);

    static double Radius(IslandSize s) =>
        Math.Clamp(s.BottomRadius, 0, Math.Max(0, Math.Min(s.Width / 2, s.Height)));

    public static StreamGeometry Build(IslandSize size, double centerX, double shoulder)
    {
        double w = Math.Max(0, size.Width), h = Math.Max(0, size.Height);
        var s0 = size with { Width = w, Height = h };
        double r = Radius(s0), s = ShoulderFor(s0, shoulder), sx = ShoulderX(s0, shoulder);
        double left = centerX - w / 2, right = centerX + w / 2;

        var g = new StreamGeometry { FillRule = FillRule.Nonzero };
        if (w > 0.01 && h > 0.01)
        {
            using var c = g.Open();
            c.BeginFigure(new Point(left - sx, 0), true, true);
            if (s > 0) c.ArcTo(new Point(left, s), new Size(sx, s), 0, false, SweepDirection.Clockwise, true, true);
            c.LineTo(new Point(left, h - r), true, true);
            if (r > 0) c.ArcTo(new Point(left + r, h), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            c.LineTo(new Point(right - r, h), true, true);
            if (r > 0) c.ArcTo(new Point(right, h - r), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            c.LineTo(new Point(right, s), true, true);
            if (s > 0) c.ArcTo(new Point(right + sx, 0), new Size(sx, s), 0, false, SweepDirection.Clockwise, true, true);
        }
        g.Freeze();
        return g;
    }
}
