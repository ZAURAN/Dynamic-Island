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
        "timer-done", "shelf", "volume", "battery", "layout", "privacy", "bubble", "onboarding", "tour",
    ];

    /// <summary>Shell scenarios: placeholder features only (shape, springs, transitions, hover).</summary>
    static readonly HashSet<string> Shell =
        ["idle", "sliver", "hidden-idle", "bubble", "shape-compact", "shape-peek", "shape-expanded", "shape-tour", "crash"];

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
        foreach (var f in features)
        {
            try { f.ApplyDemo(scenario); }
            catch (Exception ex) { Log.Error(ex, $"ApplyDemo({scenario}) of {f.Kind}"); }
        }
        if (IsShellScenario(scenario)) RunShell(scenario, ctx);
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
