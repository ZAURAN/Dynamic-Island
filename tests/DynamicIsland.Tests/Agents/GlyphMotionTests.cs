using DynamicIsland.Features.Agents;
using Xunit;

namespace DynamicIsland.Tests.Agents;

public class GlyphMotionTests
{
    [Theory]
    [InlineData(0.0, 0.0, 0.9, 1.0)]
    [InlineData(0.6, 36.0, 1.0, 0.0)]
    [InlineData(1.2, 72.0, 0.9, 1.0)]
    [InlineData(6.0, 0.0, 0.9, 1.0)]
    public void MotionAtTime(double t, double angle, double scale, double blink)
    {
        var m = GlyphMotion.At(t);
        Assert.Equal(angle, m.Angle, 6);
        Assert.Equal(scale, m.Scale, 6);
        Assert.Equal(blink, m.Blink, 6);
    }
}
