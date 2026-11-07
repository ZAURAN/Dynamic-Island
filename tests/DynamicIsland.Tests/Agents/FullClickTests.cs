using DynamicIsland.Features.Agents;

namespace DynamicIsland.Tests.Agents;

public sealed class FullClickTests
{
    static readonly DateTime T0 = new(2026, 1, 1, 12, 0, 0, DateTimeKind.Utc);
    static DateTime At(int ms) => T0.AddMilliseconds(ms);

    static FullClick ShownAtT0()
    {
        var c = new FullClick();
        c.Shown(T0);
        return c;
    }

    [Fact]
    public void Full_click_after_the_delay_answers_once()
    {
        var c = ShownAtT0();
        Assert.True(c.Press(At(400)));
        Assert.True(c.Release(inside: true));
        Assert.False(c.Release(inside: true));      // a second lone release is not another click
    }

    [Fact]
    public void Release_without_a_press_on_the_button_never_answers()
    {
        // press on «Отклонить» or on the peek, release over «Разрешить»
        Assert.False(ShownAtT0().Release(inside: true));
    }

    [Fact]
    public void Press_right_after_the_button_appeared_does_not_count()
    {
        var c = ShownAtT0();
        Assert.False(c.Press(At(0)));               // appeared under the cursor in the same frame
        Assert.False(c.Press(At(399)));
        Assert.False(c.Release(inside: true));
    }

    [Fact]
    public void Button_not_shown_yet_cannot_be_pressed()
    {
        var c = new FullClick();
        Assert.False(c.Press(At(10_000)));
        Assert.False(c.Release(inside: true));
    }

    [Fact]
    public void Release_outside_the_button_cancels()
    {
        var c = ShownAtT0();
        Assert.True(c.Press(At(500)));
        Assert.False(c.Release(inside: false));
    }

    [Fact]
    public void Lost_capture_or_a_hide_between_press_and_release_cancels()
    {
        var c = ShownAtT0();
        c.Press(At(500));
        c.Cancel();
        Assert.False(c.Release(inside: true));

        c.Press(At(600));
        c.Hidden();                                  // request answered elsewhere, buttons collapsed
        c.Shown(At(700));                            // the next request's buttons
        Assert.False(c.Release(inside: true));
        Assert.False(c.Press(At(800)));              // its own 0.4 s count starts again
    }
}
