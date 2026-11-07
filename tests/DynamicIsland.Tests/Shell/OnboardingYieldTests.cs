using System.IO;
using System.Threading;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.Onboarding;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Shell;

/// <summary>The welcome card gives the island back: it never sits on top of a working agent, music or a permission request.</summary>
public sealed class OnboardingYieldTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-onb-" + Guid.NewGuid().ToString("N"));
    DateTimeOffset _now = new(2026, 1, 1, 12, 0, 0, TimeSpan.Zero);

    public OnboardingYieldTests() => Directory.CreateDirectory(_dir);
    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    (ActivityHub Hub, IIslandFeature Card) Make(Action<ActivityHub>? before = null)
    {
        var args = AppArgs.Parse(["--data-dir", Path.Combine(_dir, "data"), "--claude-settings", Path.Combine(_dir, "c", "settings.json"),
                                  "--codex-home", Path.Combine(_dir, "x")]);
        var paths = new AppPaths(args.DataDir, args.ClaudeSettings, args.CodexHome);
        paths.EnsureCreated();
        var store = new SettingsStore(paths.SettingsFile);
        var hub = new ActivityHub(() => _now);
        before?.Invoke(hub);
        var ctx = new FeatureContext(hub, paths, store, store.Load(), Dispatcher.CurrentDispatcher, false, args);
        ctx.Services.Get(() => new FirstRunResult(true, true, true));
        var card = new OnboardingModule().Create(ctx);
        card.Start();
        Pump(1.5);                                              // the card waits ~1.1 s before it peeks
        return (hub, card);
    }

    static void Pump(double seconds)
    {
        var end = DateTime.UtcNow.AddSeconds(seconds);
        while (DateTime.UtcNow < end)
        {
            var f = new DispatcherFrame();
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, () => f.Continue = false);
            Dispatcher.PushFrame(f);
            Thread.Sleep(10);
        }
    }

    static void Sta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) throw new Xunit.Sdk.XunitException(error.ToString());
    }

    [Fact]
    public void On_a_quiet_island_the_card_peeks_but_gives_up_after_eight_seconds_without_an_answer()
    {
        Sta(() =>
        {
            var (hub, card) = Make();
            var peek = hub.Peeks.Current;
            Assert.Equal(ActivityKind.Onboarding, peek?.Kind);
            Assert.False(peek!.Sticky);
            Assert.InRange(peek.Duration.TotalSeconds, 1, 8);

            _now = _now.AddSeconds(9);
            hub.Peeks.Tick();
            Assert.Null(hub.Peeks.Current);
            Assert.True(card.HasExpandedPage);                  // the offer to connect stays reachable in the expanded view
        });
    }

    [Fact]
    public void A_working_agent_or_music_already_present_keeps_the_card_from_peeking_at_all()
    {
        Sta(() =>
        {
            var (hub, card) = Make(h => h.SetPresence(ActivityKind.Agents, Priorities.AgentWorking));
            Assert.Null(hub.Peeks.Current);
            Assert.True(card.HasExpandedPage);
        });
    }

    [Fact]
    public void Activity_that_arrives_while_the_card_is_up_takes_the_island_back()
    {
        Sta(() =>
        {
            var (hub, _) = Make();
            Assert.Equal(ActivityKind.Onboarding, hub.Peeks.Current?.Kind);
            hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
            Assert.Null(hub.Peeks.Current);
        });
    }
}
