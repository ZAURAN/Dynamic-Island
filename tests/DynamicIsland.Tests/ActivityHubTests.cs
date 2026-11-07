using DynamicIsland.Core.Island;

namespace DynamicIsland.Tests;

public class ActivityHubTests
{
    readonly ActivityHub _hub = new();

    [Fact]
    public void Primary_and_secondary_follow_priority()
    {
        _hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
        _hub.SetPresence(ActivityKind.Agents, Priorities.AgentWorking);
        _hub.SetPresence(ActivityKind.Timer, Priorities.TimerRunning);
        Assert.Equal(ActivityKind.Agents, _hub.Primary);
        Assert.Equal(ActivityKind.Media, _hub.Secondary);

        _hub.SetPresence(ActivityKind.Timer, Priorities.TimerFinished);
        Assert.Equal(ActivityKind.Timer, _hub.Primary);
        Assert.Equal(ActivityKind.Agents, _hub.Secondary);
    }

    [Fact]
    public void Tie_goes_to_the_most_recently_raised()
    {
        _hub.SetPresence(ActivityKind.Timer, 50);
        _hub.SetPresence(ActivityKind.Media, 50);
        Assert.Equal(ActivityKind.Media, _hub.Primary);
        Assert.Equal(ActivityKind.Timer, _hub.Secondary);

        _hub.SetPresence(ActivityKind.Timer, 0);
        _hub.SetPresence(ActivityKind.Timer, 50);
        Assert.Equal(ActivityKind.Timer, _hub.Primary);
    }

    [Fact]
    public void Zero_removes_and_empty_hub_has_no_primary()
    {
        Assert.Null(_hub.Primary);
        _hub.SetPresence(ActivityKind.Media, Priorities.MediaPaused);
        Assert.Equal(ActivityKind.Media, _hub.Primary);
        Assert.Null(_hub.Secondary);
        _hub.SetPresence(ActivityKind.Media, Priorities.None);
        Assert.Null(_hub.Primary);
        Assert.Null(_hub.Secondary);
    }

    [Fact]
    public void PresenceChanged_only_on_real_change()
    {
        int raised = 0;
        _hub.PresenceChanged += () => raised++;
        _hub.SetPresence(ActivityKind.Media, 60);
        _hub.SetPresence(ActivityKind.Media, 60);
        Assert.Equal(1, raised);
        _hub.SetPresence(ActivityKind.Media, 20);
        _hub.SetPresence(ActivityKind.Agents, 0);   // was never present
        Assert.Equal(2, raised);
    }

    [Fact]
    public void RequestPeek_shows_at_once_and_raises_PeekChanged()
    {
        int raised = 0;
        _hub.PeekChanged += () => raised++;
        _hub.RequestPeek(new PeekRequest(ActivityKind.Media, "media", TimeSpan.FromSeconds(3), false, 60, "a"));
        Assert.Equal("media", _hub.Peeks.Current?.CoalesceKey);
        Assert.Equal(1, raised);
        _hub.RequestPeek(new PeekRequest(ActivityKind.Media, "media", TimeSpan.FromSeconds(3), false, 60, "b"));
        Assert.Equal("b", _hub.Peeks.Current?.Payload);
        Assert.Equal(2, raised);                     // payload replaced → views refresh
        _hub.DismissPeek("media");
        Assert.Null(_hub.Peeks.Current);
        Assert.Equal(3, raised);
    }
}
