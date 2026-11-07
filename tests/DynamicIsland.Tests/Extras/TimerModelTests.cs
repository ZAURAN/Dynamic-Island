using DynamicIsland.Core.Countdown;

namespace DynamicIsland.Tests.Extras;

public sealed class TimerModelTests
{
    DateTimeOffset _t = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    readonly TimerModel _m;

    public TimerModelTests() => _m = new TimerModel(() => _t);

    void Wait(double seconds) => _t += TimeSpan.FromSeconds(seconds);

    [Fact]
    public void Idle_before_start()
    {
        Assert.False(_m.IsRunning);
        Assert.False(_m.IsFinished);
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
    }

    [Fact]
    public void Start_counts_down_with_the_clock()
    {
        _m.Start(TimeSpan.FromMinutes(5));
        Wait(75);
        Assert.True(_m.IsRunning);
        Assert.Equal(TimeSpan.FromSeconds(225), _m.Remaining);
        Assert.Equal(TimeSpan.FromMinutes(5), _m.Duration);
    }

    [Fact]
    public void Pause_freezes_and_Resume_continues_from_the_same_point()
    {
        _m.Start(TimeSpan.FromMinutes(5));
        Wait(60);
        _m.Pause();
        Wait(600);                                   // nothing moves while paused
        Assert.False(_m.IsRunning);
        Assert.False(_m.IsFinished);
        Assert.Equal(TimeSpan.FromMinutes(4), _m.Remaining);
        _m.Resume();
        Wait(30);
        Assert.True(_m.IsRunning);
        Assert.Equal(TimeSpan.FromSeconds(210), _m.Remaining);
    }

    [Fact]
    public void Finishes_exactly_when_time_is_up_and_stays_at_zero()
    {
        _m.Start(TimeSpan.FromMinutes(1));
        Wait(59);
        Assert.False(_m.IsFinished);
        Wait(1);
        Assert.True(_m.IsFinished);
        Assert.False(_m.IsRunning);
        Wait(500);
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
        Assert.True(_m.IsFinished);
    }

    [Fact]
    public void Reset_returns_to_idle_even_after_finish()
    {
        _m.Start(TimeSpan.FromMinutes(1));
        Wait(120);
        _m.Reset();
        Assert.False(_m.IsFinished);
        Assert.False(_m.IsRunning);
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
        Assert.Equal(TimeSpan.Zero, _m.Duration);
    }

    [Fact]
    public void Add_shifts_remaining_while_running_and_paused()
    {
        _m.Start(TimeSpan.FromMinutes(5));
        Wait(60);
        _m.Add(TimeSpan.FromMinutes(1));
        Assert.Equal(TimeSpan.FromMinutes(5), _m.Remaining);
        _m.Pause();
        _m.Add(TimeSpan.FromMinutes(-1));
        Assert.Equal(TimeSpan.FromMinutes(4), _m.Remaining);
        Assert.False(_m.IsRunning);
    }

    [Fact]
    public void Add_never_goes_below_zero_and_zero_finishes_a_running_timer()
    {
        _m.Start(TimeSpan.FromSeconds(30));
        _m.Add(TimeSpan.FromMinutes(-1));
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
        Assert.True(_m.IsFinished);
    }

    [Fact]
    public void Add_on_idle_or_finished_does_nothing()
    {
        _m.Add(TimeSpan.FromMinutes(1));
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
        _m.Start(TimeSpan.FromSeconds(1));
        Wait(5);
        _m.Add(TimeSpan.FromMinutes(1));
        Assert.True(_m.IsFinished);
        Assert.Equal(TimeSpan.Zero, _m.Remaining);
    }

    [Fact]
    public void Start_again_restarts_from_the_new_duration()
    {
        _m.Start(TimeSpan.FromMinutes(5));
        Wait(100);
        _m.Start(TimeSpan.FromMinutes(10));
        Assert.Equal(TimeSpan.FromMinutes(10), _m.Remaining);
        Assert.True(_m.IsRunning);
    }
}
