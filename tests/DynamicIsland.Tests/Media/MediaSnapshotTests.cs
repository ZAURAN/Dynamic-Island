using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Media;

public sealed class MediaSnapshotTests
{
    static readonly DateTimeOffset T0 = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);

    static MediaSnapshot Snap(bool playing, double? position, double? duration) => new()
    {
        IsPlaying = playing,
        Position = position is { } p ? TimeSpan.FromSeconds(p) : null,
        Duration = duration is { } d ? TimeSpan.FromSeconds(d) : null,
        PositionAt = T0,
    };

    [Fact]
    public void Playing_extrapolates_from_the_last_update() =>
        Assert.Equal(TimeSpan.FromSeconds(15), Snap(true, 10, 100).EstimatedPosition(T0.AddSeconds(5)));

    [Fact]
    public void Playing_clamps_to_the_duration() =>
        Assert.Equal(TimeSpan.FromSeconds(100), Snap(true, 98, 100).EstimatedPosition(T0.AddSeconds(5)));

    [Fact]
    public void Paused_does_not_move() =>
        Assert.Equal(TimeSpan.FromSeconds(10), Snap(false, 10, 100).EstimatedPosition(T0.AddSeconds(30)));

    [Fact]
    public void Clock_before_the_update_does_not_go_back() =>
        Assert.Equal(TimeSpan.FromSeconds(10), Snap(true, 10, 100).EstimatedPosition(T0.AddSeconds(-3)));

    [Fact]
    public void Unknown_duration_extrapolates_without_clamp() =>
        Assert.Equal(TimeSpan.FromSeconds(70), Snap(true, 10, null).EstimatedPosition(T0.AddSeconds(60)));

    [Fact]
    public void No_position_stays_unknown() =>
        Assert.Null(Snap(true, null, 100).EstimatedPosition(T0.AddSeconds(5)));
}
