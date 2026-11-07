using DynamicIsland.Core.Island;

namespace DynamicIsland.Tests;

public class PeekQueueTests
{
    DateTimeOffset _now = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    readonly PeekQueue _q;

    public PeekQueueTests() => _q = new PeekQueue(() => _now);

    void At(double seconds) =>
        _now = new DateTimeOffset(2026, 11, 7, 12, 0, 0, TimeSpan.Zero).AddTicks((long)Math.Round(seconds * TimeSpan.TicksPerSecond));

    static PeekRequest P(string key, double seconds = 2, int priority = 10, bool sticky = false, object? payload = null,
                         ActivityKind kind = ActivityKind.Media) =>
        new(kind, key, TimeSpan.FromSeconds(seconds), sticky, priority, payload);

    [Fact]
    public void Shows_then_expires_after_duration()
    {
        _q.Enqueue(P("a", 2));
        Assert.True(_q.Tick());
        Assert.Equal("a", _q.Current?.CoalesceKey);
        At(1.9); Assert.False(_q.Tick()); Assert.NotNull(_q.Current);
        At(2.0); Assert.True(_q.Tick()); Assert.Null(_q.Current);
        Assert.True(_q.IsEmpty);
    }

    [Fact]
    public void Same_key_as_current_replaces_payload_and_restarts_timer()
    {
        _q.Enqueue(P("vol", 1.5, payload: 10)); _q.Tick();
        At(1.0); _q.Enqueue(P("vol", 1.5, payload: 20)); _q.Tick();
        Assert.Equal(20, _q.Current?.Payload);
        At(2.0); _q.Tick();
        Assert.Equal(20, _q.Current?.Payload);       // would have expired at 1.5 without the restart
        At(2.5); _q.Tick();
        Assert.Null(_q.Current);
        At(10); _q.Tick();
        Assert.Null(_q.Current);                      // nothing was queued behind it
    }

    [Fact]
    public void Same_key_already_queued_is_replaced_in_place()
    {
        _q.Enqueue(P("x", 1)); _q.Tick();
        _q.Enqueue(P("track", 3, payload: "first"));
        _q.Enqueue(P("track", 3, payload: "second"));
        At(1); _q.Tick();
        At(1.8); _q.Tick();
        Assert.Equal("second", _q.Current?.Payload);
        At(4.8); _q.Tick();
        At(5.6); _q.Tick();
        Assert.Null(_q.Current);
        Assert.True(_q.IsEmpty);
    }

    [Fact]
    public void Next_peek_waits_at_least_0_8_s()
    {
        _q.Enqueue(P("a", 1));
        _q.Enqueue(P("b", 1));
        _q.Tick();
        At(1.0); _q.Tick();
        Assert.Null(_q.Current);
        At(1.7); Assert.False(_q.Tick());
        Assert.Null(_q.Current);
        Assert.False(_q.IsEmpty);
        At(1.8); Assert.True(_q.Tick());
        Assert.Equal("b", _q.Current?.CoalesceKey);
    }

    [Fact]
    public void Higher_priority_jumps_the_queue()
    {
        _q.Enqueue(P("cur", 1, priority: 10)); _q.Tick();
        _q.Enqueue(P("low", 1, priority: 20));
        _q.Enqueue(P("high", 1, priority: 90));
        At(1); _q.Tick();
        At(1.8); _q.Tick();
        Assert.Equal("high", _q.Current?.CoalesceKey);
    }

    [Fact]
    public void Higher_priority_preempts_a_lower_current_but_not_faster_than_0_8_s()
    {
        _q.Enqueue(P("track", 3, priority: 60)); _q.Tick();
        At(0.3); _q.Enqueue(P("perm", 0, priority: 100, sticky: true)); _q.Tick();
        Assert.Equal("track", _q.Current?.CoalesceKey);
        At(0.8); _q.Tick();
        Assert.Equal("perm", _q.Current?.CoalesceKey);
    }

    [Fact]
    public void Sticky_stays_until_dismissed_and_equal_priority_does_not_preempt_it()
    {
        _q.Enqueue(P("perm", 0, priority: 100, sticky: true)); _q.Tick();
        _q.Enqueue(P("perm2", 1, priority: 100));
        At(60); _q.Tick();
        Assert.Equal("perm", _q.Current?.CoalesceKey);
        _q.Dismiss("perm");
        Assert.Null(_q.Current);
        At(60.5); _q.Tick(); Assert.Null(_q.Current);
        At(60.8); _q.Tick(); Assert.Equal("perm2", _q.Current?.CoalesceKey);
    }

    [Fact]
    public void Preempted_sticky_comes_back_after_the_higher_one()
    {
        _q.Enqueue(P("timer-done", 0, priority: 90, sticky: true)); _q.Tick();
        At(1); _q.Enqueue(P("perm", 0, priority: 100, sticky: true)); _q.Tick();
        Assert.Equal("perm", _q.Current?.CoalesceKey);
        _q.Dismiss("perm");
        At(2); _q.Tick();
        Assert.Equal("timer-done", _q.Current?.CoalesceKey);
    }

    [Fact]
    public void Dismiss_removes_a_queued_request()
    {
        _q.Enqueue(P("a", 1)); _q.Tick();
        _q.Enqueue(P("b", 1));
        _q.Dismiss("b");
        At(5); _q.Tick();
        Assert.Null(_q.Current);
        Assert.True(_q.IsEmpty);
    }
}
