using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.UI;

namespace DynamicIsland.Tests;

public class IslandShapeGeometryTests
{
    static Rect Bounds(IslandSize s) => IslandShapeGeometry.Build(s, 380).Bounds;

    static void Near(Rect expected, Rect actual)
    {
        Assert.Equal(expected.X, actual.X, 3);
        Assert.Equal(expected.Y, actual.Y, 3);
        Assert.Equal(expected.Width, actual.Width, 3);
        Assert.Equal(expected.Height, actual.Height, 3);
    }

    [Fact]
    public void Pill_is_a_capsule_with_all_four_corners_rounded_and_no_shoulders()
    {
        // exactly 180 × 30 centered on 380: nothing flares past the sides
        Near(new Rect(380 - 90, 0, 180, 30), Bounds(IslandLayout.IdlePill));
        var g = IslandShapeGeometry.Build(IslandLayout.IdlePill, 380);
        Assert.False(g.FillContains(new Point(380 - 90 + 0.5, 0.5)));    // rounded top-left
        Assert.False(g.FillContains(new Point(380 + 90 - 0.5, 0.5)));    // rounded top-right
        Assert.False(g.FillContains(new Point(380 - 90 + 0.5, 29.5)));   // rounded bottom-left
        Assert.False(g.FillContains(new Point(380 + 90 - 0.5, 29.5)));   // rounded bottom-right
        Assert.True(g.FillContains(new Point(380, 15)));
        Assert.True(g.FillContains(new Point(380, 0.5)));                // flat top between the arcs
    }

    [Fact]
    public void Expanded_top_corners_are_rounded_with_radius_36()
    {
        var size = IslandLayout.Expanded(300);
        var g = IslandShapeGeometry.Build(size, 380);
        Near(new Rect(380 - 280, 0, 560, 300), g.Bounds);
        Assert.False(g.FillContains(new Point(380 - 280 + 5, 5)));       // inside the 36 DIP arc's cut-off
        Assert.True(g.FillContains(new Point(380 - 280 + 36, 5)));
    }

    [Fact]
    public void Sliver_is_a_thin_capsule_and_hidden_is_empty()
    {
        Near(new Rect(380 - 60, 0, 120, 5), Bounds(IslandLayout.IdleSliver));
        Assert.True(IslandShapeGeometry.Build(IslandLayout.HiddenSize, 380).IsEmpty());
    }

    [Fact]
    public void Overshooting_spring_values_never_break_the_shape()
    {
        Assert.True(IslandShapeGeometry.Build(new IslandSize(-3, 40, 50), 380).IsEmpty());
        var b = Bounds(new IslandSize(300, 20, 40));                 // radius larger than h/2 → clamped to 10
        Near(new Rect(380 - 150, 0, 300, 20), b);
        var g = IslandShapeGeometry.Build(new IslandSize(300, 20, 40), 380);
        Assert.True(g.FillContains(new Point(380 - 150 + 10, 0.5)));  // the clamped arc ends at x = left + h/2
    }

    [Fact]
    public void Radii_are_half_heights_for_the_capsules()
    {
        Assert.Equal(15, IslandLayout.IdlePill.BottomRadius);
        Assert.Equal(18, IslandLayout.Compact(300).BottomRadius);
        Assert.Equal(2.5, IslandLayout.IdleSliver.BottomRadius);
        Assert.Equal(28, IslandLayout.Peek.BottomRadius);
        Assert.Equal(36, IslandLayout.Expanded(300).BottomRadius);
        Assert.Equal(18, IslandLayout.Bubble.BottomRadius);
        Assert.Equal(8, IslandLayout.TopGap);
    }
}
