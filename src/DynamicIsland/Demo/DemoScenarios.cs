using System.IO;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Demo;

/// <summary>
/// <c>--demo &lt;scenario&gt;</c>: fake data only — no real services, temp data dir, no Run key, no agent configs.
/// Every feature gets <see cref="IIslandFeature.ApplyDemo"/>; «shell» scenarios run on placeholder features
/// to check the shape and motion of the island itself.
/// </summary>
public static class DemoScenarios
{
    /// <summary>Scenario names from interfaces «Test seams» (features implement theirs in ApplyDemo).</summary>
    public static readonly IReadOnlyList<string> All =
    [
        "idle", "sliver", "media", "media-peek", "media-expanded", "agents", "permission", "done", "chat", "timer",
        "timer-done", "shelf", "volume", "battery", "download", "layout", "privacy", "bubble", "onboarding", "tour",
    ];

    /// <summary>Shell scenarios: placeholder features only (shape, springs, transitions, hover).</summary>
    static readonly HashSet<string> Shell =
        ["hidden-idle", "shape-compact", "shape-peek", "shape-expanded", "shape-tour", "crash"];

    /// <summary>What <c>tour</c> shows, in order, 3 s each: every scenario of <see cref="All"/> but the tour itself.</summary>
    public static IReadOnlyList<string> TourSteps => All.Where(s => s != "tour").ToList();

    public static readonly TimeSpan TourStep = TimeSpan.FromSeconds(3);

    /// <summary>The features a scenario is fed to. «bubble» = music plus an agent: the second one becomes the round bubble.</summary>
    public static IReadOnlyList<string> ScenariosFor(string scenario) => scenario == "bubble" ? ["media", "agents-compact"] : [scenario];

    public static bool IsShellScenario(string scenario) => Shell.Contains(scenario);

    /// <summary>Fresh <c>%TEMP%\DynamicIsland-demo\&lt;stamp&gt;-&lt;pid&gt;</c>; leftovers older than an hour are removed.</summary>
    public static string CreateTempDataDir()
    {
        var root = Path.Combine(Path.GetTempPath(), "DynamicIsland-demo");
        try
        {
            if (Directory.Exists(root))
                foreach (var d in Directory.GetDirectories(root))
                    if (Directory.GetLastWriteTimeUtc(d) < DateTime.UtcNow.AddHours(-1))
                        try { Directory.Delete(d, true); } catch { /* still in use */ }
        }
        catch { }
        var dir = Path.Combine(root, $"{DateTime.Now:yyyyMMdd-HHmmss}-{Environment.ProcessId}");
        Directory.CreateDirectory(dir);
        return dir;
    }

    /// <summary>In-memory settings tweaks for a scenario (never saved).</summary>
    public static void PrepareSettings(string scenario, AppSettings s)
    {
        s.FirstRunDone = true;
        s.IdleStyle = scenario switch
        {
            "sliver" => IdleStyle.Sliver,
            "hidden-idle" => IdleStyle.Hidden,
            _ => IdleStyle.Pill,
        };
    }

    public static IReadOnlyList<IIslandFeature> ShellFeatures(FeatureContext ctx) =>
        [new ShapeDemoFeature(ActivityKind.Media), new ShapeDemoFeature(ActivityKind.Agents)];

    public static void Run(string scenario, FeatureContext ctx, IReadOnlyList<IIslandFeature> features)
    {
        Log.Info("demo scenario " + scenario);
        if (scenario == "tour") { StartTour(ctx, features); return; }
        Feed(scenario, features);
        if (IsShellScenario(scenario)) RunShell(scenario, ctx);
    }

    static void Feed(string scenario, IReadOnlyList<IIslandFeature> features)
    {
        foreach (var s in ScenariosFor(scenario))
            foreach (var f in features)
            {
                try { f.ApplyDemo(s); }
                catch (Exception ex) { Log.Error(ex, $"ApplyDemo({s}) of {f.Kind}"); }
            }
    }

    /// <summary>Back to a blank island between tour steps: every feature stops (drops its peeks, presence, timers), sessions go.</summary>
    public static void ResetForTour(FeatureContext ctx, IReadOnlyList<IIslandFeature> features)
    {
        ctx.Island?.SetPinned(false);
        ctx.Island?.Collapse();
        foreach (var f in features)
        {
            try { f.Stop(); }
            catch (Exception ex) { Log.Error(ex, $"tour reset: Stop of {f.Kind}"); }
        }
        // a peek of the previous step (the «done» one lives 4 s, longer than a step) must not leak into this one
        for (int i = 0; i < 16 && ctx.Hub.Peeks.Current is { } peek; i++) ctx.Hub.DismissPeek(peek.CoalesceKey);
        ctx.Services.TryGet<Core.Agents.AgentHub>()?.Sweep(DateTimeOffset.Now.AddDays(1));
        foreach (var kind in Enum.GetValues<ActivityKind>()) ctx.Hub.SetPresence(kind, 0);
        ctx.Island?.SetPrivacyDots(false, false);
    }

    /// <summary>One tour step: reset, then the scenario (the sliver step flips the idle style in the in-memory settings).</summary>
    public static void TourTo(string scenario, FeatureContext ctx, IReadOnlyList<IIslandFeature> features)
    {
        ResetForTour(ctx, features);
        ctx.Settings().IdleStyle = scenario == "sliver" ? IdleStyle.Sliver : IdleStyle.Pill;   // in memory only, never saved
        ctx.Island?.RequestLayout();
        Log.Info("tour step " + scenario);
        Feed(scenario, features);
    }

    static void StartTour(FeatureContext ctx, IReadOnlyList<IIslandFeature> features)
    {
        var steps = TourSteps;
        int i = 0;
        void Next() => TourTo(steps[i++ % steps.Count], ctx, features);
        Next();
        var timer = new DispatcherTimer { Interval = TourStep };
        timer.Tick += (_, _) => Next();
        timer.Start();
    }

    static PeekRequest DonePeek(TimeSpan duration, bool sticky = false) =>
        new(ActivityKind.Agents, "agents-done", duration, sticky, Priorities.AgentDone, null);

    static PeekRequest TrackPeek(TimeSpan duration) =>
        new(ActivityKind.Media, "media-track", duration, false, Priorities.MediaPlaying, null);

    static void RunShell(string scenario, FeatureContext ctx)
    {
        var hub = ctx.Hub;
        var island = ctx.Island!;
        switch (scenario)
        {
            case "bubble":
                hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                hub.SetPresence(ActivityKind.Agents, Priorities.AgentDone);
                break;
            case "shape-compact":
                hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                break;
            case "shape-peek":
                hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                hub.RequestPeek(DonePeek(TimeSpan.Zero, sticky: true));
                break;
            case "shape-expanded":
                hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                hub.SetPresence(ActivityKind.Agents, Priorities.AgentDone);
                island.ExpandTo(ActivityKind.Media);
                island.SetPinned(true);
                break;
            case "shape-tour":
                Tour(hub, island);
                break;
            case "crash":
                hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying);
                After(TimeSpan.FromSeconds(0.8), () => throw new InvalidOperationException("demo: exception in an event handler"));
                After(TimeSpan.FromSeconds(1.0), () => _ = Task.Run(() => throw new InvalidOperationException("demo: exception in a task")));
                After(TimeSpan.FromSeconds(1.6), () => { GC.Collect(); GC.WaitForPendingFinalizers(); });
                After(TimeSpan.FromSeconds(2.0), () => hub.SetPresence(ActivityKind.Agents, Priorities.AgentWorking));
                break;
        }
    }

    /// <summary>idle → compact → +bubble → peek → expanded → tab switch → collapse retargeted mid-flight → idle, looping.</summary>
    static void Tour(ActivityHub hub, IslandWindow island)
    {
        int step = 0;
        Action[] steps =
        [
            () => hub.SetPresence(ActivityKind.Media, Priorities.MediaPlaying),
            () => hub.SetPresence(ActivityKind.Agents, Priorities.AgentDone),
            () => hub.RequestPeek(DonePeek(TimeSpan.FromSeconds(1.8))),
            () => { island.ExpandTo(ActivityKind.Media); island.SetPinned(true); },
            () => island.ExpandTo(ActivityKind.Agents),
            () =>
            {
                island.SetPinned(false);
                island.Collapse();
                After(TimeSpan.FromMilliseconds(140), () => hub.RequestPeek(TrackPeek(TimeSpan.FromSeconds(1.6))));
            },
            () => hub.SetPresence(ActivityKind.Agents, 0),
            () => hub.SetPresence(ActivityKind.Media, 0),
        ];
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2.2) };
        timer.Tick += (_, _) => steps[step++ % steps.Length]();
        timer.Start();
    }

    static void After(TimeSpan delay, Action action)
    {
        var t = new DispatcherTimer { Interval = delay };
        t.Tick += (_, _) => { t.Stop(); action(); };
        t.Start();
    }
}
