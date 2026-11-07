using DynamicIsland.Core.Island;

namespace DynamicIsland.Tests;

public class HoverDwellTests
{
    static readonly DateTimeOffset T0 = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    static DateTimeOffset Ms(int ms) => T0.AddMilliseconds(ms);
    readonly HoverDwell _d = new();

    [Fact]
    public void Hovers_after_120_ms_over_the_island()
    {
        Assert.False(_d.Update(true, true, Ms(0)));
        Assert.False(_d.Update(true, true, Ms(100)));
        Assert.True(_d.Update(true, true, Ms(120)));
        Assert.True(_d.IsHovering);
    }

    [Fact]
    public void Passing_through_quickly_does_not_hover()
    {
        _d.Update(true, true, Ms(0));
        _d.Update(true, true, Ms(80));
        _d.Update(false, true, Ms(100));
        _d.Update(true, true, Ms(150));
        Assert.False(_d.Update(true, true, Ms(250)));   // dwell restarted at 150
        Assert.True(_d.Update(true, true, Ms(270)));
    }

    [Fact]
    public void Leaves_after_350_ms_beyond_the_margin_and_margin_keeps_it_open()
    {
        _d.Update(true, true, Ms(0)); _d.Update(true, true, Ms(120));
        _d.Update(false, true, Ms(200));                  // within 24 DIP — still hovering
        Assert.False(_d.Update(false, true, Ms(2000)));
        Assert.True(_d.IsHovering);
        _d.Update(false, false, Ms(2100));
        Assert.False(_d.Update(false, false, Ms(2400)));
        Assert.True(_d.Update(false, false, Ms(2450)));
        Assert.False(_d.IsHovering);
    }

    [Fact]
    public void Reset_with_requireExit_needs_the_cursor_to_leave_first()
    {
        _d.Enter();
        Assert.True(_d.IsHovering);
        _d.Reset(requireExit: true);
        Assert.False(_d.IsHovering);
        _d.Update(true, true, Ms(0));
        Assert.False(_d.Update(true, true, Ms(500)));
        _d.Update(false, false, Ms(600));
        _d.Update(true, true, Ms(700));
        Assert.True(_d.Update(true, true, Ms(820)));
    }
}
