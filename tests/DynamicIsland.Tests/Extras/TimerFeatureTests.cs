using System.IO;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.TimerHud;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Extras;

public sealed class TimerFeatureTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-timer-" + Guid.NewGuid().ToString("N"));
    readonly ActivityHub _hub = new();
    readonly TimerFeature _f;
    DateTimeOffset _t = new(2026, 11, 7, 12, 0, 0, TimeSpan.Zero);
    int _rings;

    public TimerFeatureTests()
    {
        Directory.CreateDirectory(_dir);
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var ctx = new FeatureContext(_hub, new AppPaths(_dir), store, store.Load(), Dispatcher.CurrentDispatcher, false, AppArgs.Parse([]));
        _f = new TimerFeature(ctx, () => _t, () => _rings++);
        _f.Start();
    }

    public void Dispose() { _f.Stop(); try { Directory.Delete(_dir, true); } catch { } }

    void Wait(double seconds) { _t += TimeSpan.FromSeconds(seconds); _f.Refresh(); }

    [Fact]
    public void A_running_or_paused_timer_is_present_with_the_timer_running_priority()
    {
        Assert.Null(_hub.Primary);
        _f.StartTimer(TimeSpan.FromMinutes(5));
        Assert.Equal(ActivityKind.Timer, _hub.Primary);
        _hub.SetPresence(ActivityKind.Media, Priorities.MediaPaused);
        _hub.SetPresence(ActivityKind.Agents, Priorities.AgentWorking);
        Assert.Equal(ActivityKind.Agents, _hub.Primary);          // 70 beats «timer runs» (50)…
        _f.TogglePause();
        Assert.Equal(ActivityKind.Timer, _hub.Secondary);         // …but a paused timer is still there
        _f.ResetTimer();
        Assert.DoesNotContain(ActivityKind.Timer, new[] { _hub.Primary, _hub.Secondary }.Select(k => k ?? ActivityKind.Onboarding));
    }

    [Fact]
    public void Finishing_peeks_sticky_rings_and_outranks_a_working_agent()
    {
        _hub.SetPresence(ActivityKind.Agents, Priorities.AgentWorking);
        _f.StartTimer(TimeSpan.FromMinutes(5));
        Wait(299);
        Assert.Equal(0, _rings);
        Assert.Null(_hub.Peeks.Current);
        Wait(1);

        var peek = _hub.Peeks.Current;
        Assert.NotNull(peek);
        Assert.Equal(ActivityKind.Timer, peek!.Kind);
        Assert.True(peek.Sticky);
        Assert.Equal(Priorities.TimerFinished, peek.Priority);
        Assert.Equal(1, _rings);
        Assert.Equal(ActivityKind.Timer, _hub.Primary);           // 90 > agent working 70
    }

    [Fact]
    public void Rings_every_three_seconds_until_thirty_then_gives_up_and_clears_everything()
    {
        _f.StartTimer(TimeSpan.FromSeconds(10));
        Wait(10);
        Assert.Equal(1, _rings);
        Wait(2);
        Assert.Equal(1, _rings);
        Wait(1);
        Assert.Equal(2, _rings);
        Wait(26);                                                  // 29 s after the finish
        Assert.NotNull(_hub.Peeks.Current);
        int ringsBefore = _rings;
        Wait(1);                                                   // 30 s
        Assert.Null(_hub.Peeks.Current);
        Assert.Null(_hub.Primary);
        Assert.False(_f.Model.IsFinished);
        Wait(20);
        Assert.Equal(ringsBefore, _rings);
    }

    [Fact]
    public void A_click_silences_it_at_once()
    {
        _f.StartTimer(TimeSpan.FromSeconds(10));
        Wait(10);
        _f.Acknowledge();
        Assert.Null(_hub.Peeks.Current);
        Assert.Null(_hub.Primary);
        Wait(30);
        Assert.Equal(1, _rings);
    }

    [Fact]
    public void Switching_the_feature_off_stops_the_timer_and_its_peek()
    {
        _f.StartTimer(TimeSpan.FromSeconds(10));
        Wait(10);
        _f.Stop();
        Assert.Null(_hub.Peeks.Current);
        Assert.False(_f.Model.IsFinished);
        Assert.False(_f.Model.IsRunning);
        Wait(60);
        Assert.Equal(1, _rings);
    }
}
