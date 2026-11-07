using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.UI;

namespace DynamicIsland.Tests;

public class IslandShapeGeometryTests
{
    static Rect Bounds(IslandSize s) => IslandShapeGeometry.Build(s, 380, IslandLayout.ShoulderRadius).Bounds;

    static void Near(Rect expected, Rect actual)
    {
        Assert.Equal(expected.X, actual.X, 3);
        Assert.Equal(expected.Y, actual.Y, 3);
        Assert.Equal(expected.Width, actual.Width, 3);
        Assert.Equal(expected.Height, actual.Height, 3);
    }

    [Fact]
    public void Pill_has_flat_top_at_zero_and_8_dip_shoulders_on_both_sides()
    {
        // 180 wide + 2 × 8 shoulders, centered on 380; top edge exactly y = 0.
        Near(new Rect(380 - 90 - 8, 0, 196, 30), Bounds(IslandLayout.IdlePill));
        var g = IslandShapeGeometry.Build(IslandLayout.IdlePill, 380, 8);
        Assert.True(g.FillContains(new Point(380 - 90 - 1, 0.5)));    // shoulder flares into the edge
        Assert.False(g.FillContains(new Point(380 - 90 - 1, 7.5)));   // …but is concave further down
        Assert.False(g.FillContains(new Point(380 - 90 + 1, 29.5)));  // rounded bottom corner
        Assert.True(g.FillContains(new Point(380, 29.5)));
    }

    [Fact]
    public void Sliver_keeps_8_dip_shoulders_and_hidden_is_empty()
    {
        Near(new Rect(380 - 60 - 8, 0, 136, 5), Bounds(IslandLayout.IdleSliver));
        Assert.True(IslandShapeGeometry.Build(IslandLayout.HiddenSize, 380, 8).IsEmpty());
    }

    [Fact]
    public void Overshooting_spring_values_never_break_the_shape()
    {
        Assert.True(IslandShapeGeometry.Build(new IslandSize(-3, 40, 50), 380, 8).IsEmpty());
        var b = Bounds(new IslandSize(300, 20, 40));                 // radius larger than height → clamped
        Assert.Equal(20, b.Height, 3);
    }
}
