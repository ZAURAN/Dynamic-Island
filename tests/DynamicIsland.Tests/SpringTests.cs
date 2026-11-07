using DynamicIsland.Core.Island;

namespace DynamicIsland.Tests;

public class SpringTests
{
    const double Frame = 1.0 / 60;

    static double Run(Spring s, double seconds, Action<double>? onFrame = null)
    {
        for (int i = 0, n = (int)Math.Round(seconds / Frame); i < n; i++) { s.Step(Frame); onFrame?.Invoke(s.Value); }
        return s.Value;
    }

    [Fact]
    public void Converges_to_target_and_comes_to_rest()
    {
        var s = new Spring(0, 0.42, 0.78) { Target = 100 };
        Assert.False(s.IsAtRest);
        Run(s, 3);
        Assert.True(s.IsAtRest);
        Assert.Equal(100, s.Value, 2);
        Assert.False(s.Step(Frame));   // at rest → reports not moving
    }

    [Fact]
    public void Underdamped_spring_overshoots_like_theory()
    {
        // ζ = 0.78 → peak overshoot exp(-ζπ/√(1-ζ²)) ≈ 2 %.
        var s = new Spring(0, 0.42, 0.78) { Target = 100 };
        double max = 0;
        Run(s, 2, v => max = Math.Max(max, v));
        Assert.InRange(max, 101.0, 103.5);
    }

    [Fact]
    public void Response_is_the_undamped_period()
    {
        // ζ → 0: x(t) = cos(2πt/response) · A, so after one full period the value is back near the start.
        var s = new Spring(1, 0.5, 0.0001) { Target = 0 };
        double minSeen = 1;
        Run(s, 0.25, v => minSeen = Math.Min(minSeen, v));     // half period → reaches ≈ -1
        Assert.True(minSeen < -0.95, $"min {minSeen}");
        Run(s, 0.25);
        Assert.InRange(s.Value, 0.9, 1.05);
    }

    [Fact]
    public void Retarget_mid_flight_keeps_velocity_and_position()
    {
        var s = new Spring(0, 0.42, 0.78) { Target = 100 };
        Run(s, 0.1);
        double v = s.Velocity, x = s.Value;
        Assert.True(v > 0);
        s.Target = -50;
        Assert.Equal(v, s.Velocity);
        Assert.Equal(x, s.Value);
        s.Step(Frame);
        Assert.InRange(s.Value - x, 0, v * Frame * 1.01);   // keeps moving forward first — no jump
    }

    [Fact]
    public void Retune_keeps_value_and_velocity()
    {
        var s = new Spring(0, 0.42, 0.78) { Target = 10 };
        Run(s, 0.05);
        double v = s.Velocity, x = s.Value;
        s.Retune(0.34, 0.86);
        Assert.Equal(v, s.Velocity);
        Assert.Equal(x, s.Value);
    }

    [Fact]
    public void Large_frame_is_substepped_and_stays_stable()
    {
        // Stiff spring (ω ≈ 63 rad/s): a single 2 s Euler step would explode.
        var s = new Spring(0, 0.1, 0.5) { Target = 1 };
        s.Step(2.0);
        Assert.InRange(s.Value, 0.99, 1.01);
    }

    [Fact]
    public void Snap_sets_value_and_target_and_stops()
    {
        var s = new Spring(0, 0.42, 0.78) { Target = 100 };
        Run(s, 0.1);
        s.Snap(42);
        Assert.Equal(42, s.Value);
        Assert.Equal(42, s.Target);
        Assert.Equal(0, s.Velocity);
        Assert.True(s.IsAtRest);
    }
}
