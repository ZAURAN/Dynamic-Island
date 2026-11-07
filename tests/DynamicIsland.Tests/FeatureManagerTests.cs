using System.IO;
using System.Windows;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests;

public sealed class FeatureManagerTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-tests-" + Guid.NewGuid().ToString("N"));
    readonly SettingsStore _store;
    readonly FeatureContext _ctx;
    AppSettings Settings => _ctx.Settings();

    public FeatureManagerTests()
    {
        Directory.CreateDirectory(_dir);
        _store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        _ctx = Context(AppArgs.Parse([]));
    }

    FeatureContext Context(AppArgs args) =>
        new(new ActivityHub(), new AppPaths(_dir), _store, _store.Load(), Dispatcher.CurrentDispatcher, isDemo: false, args);

    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    static StubFeature Get(FeatureManager m, ActivityKind k) => (StubFeature)m.Features.Single(f => f.Kind == k);

    [Fact]
    public void Discovers_modules_by_reflection_in_order_and_skips_broken_ones()
    {
        var m = new FeatureManager(_ctx, typeof(FeatureManagerTests).Assembly);
        Assert.Equal(new[] { ActivityKind.Media, ActivityKind.Timer, ActivityKind.Onboarding }, m.Features.Select(f => f.Kind));
        Assert.Same(_ctx, Get(m, ActivityKind.Media).Context);
    }

    [Fact]
    public void Starts_enabled_features_only_and_onboarding_always()
    {
        Settings.Features.Timer = false;
        var m = new FeatureManager(_ctx, typeof(FeatureManagerTests).Assembly);
        m.StartEnabled();
        Assert.Equal(1, Get(m, ActivityKind.Media).Starts);
        Assert.Equal(0, Get(m, ActivityKind.Timer).Starts);
        Assert.Equal(1, Get(m, ActivityKind.Onboarding).Starts);
        Assert.False(m.IsEnabled(ActivityKind.Timer));
        Assert.True(m.IsEnabled(ActivityKind.Onboarding));
    }

    [Fact]
    public void Follows_toggles_on_store_changed()
    {
        Settings.Features.Timer = false;
        var m = new FeatureManager(_ctx, typeof(FeatureManagerTests).Assembly);
        m.StartEnabled();

        var next = _store.Load();
        next.Features.Media = false;
        next.Features.Timer = true;
        _store.Save(next);

        Assert.Equal(1, Get(m, ActivityKind.Media).Stops);
        Assert.Equal(1, Get(m, ActivityKind.Timer).Starts);
        Assert.True(m.IsEnabled(ActivityKind.Timer));

        _store.Save(next);                                    // no change → no extra Start/Stop
        Assert.Equal(1, Get(m, ActivityKind.Timer).Starts);
        Assert.Equal(1, Get(m, ActivityKind.Media).Stops);
    }

    [Fact]
    public void Start_and_Stop_see_the_saved_settings()
    {
        Settings.Features.Timer = false;
        var m = new FeatureManager(_ctx, typeof(FeatureManagerTests).Assembly);
        m.StartEnabled();

        var next = _store.Load();
        next.Features.Media = false;
        next.Features.Timer = true;
        _store.Save(next);

        Assert.True(Get(m, ActivityKind.Timer).EnabledSeenAtStart);
        Assert.False(Get(m, ActivityKind.Media).EnabledSeenAtStop);
    }

    static List<string> Calls(FeatureContext ctx) => ctx.Services.Get(() => new List<string>());

    [Fact]
    public void Command_line_reaches_every_module_before_any_Create()
    {
        var ctx = Context(AppArgs.Parse(["--connect-claude"]));
        ctx.Settings().Features.Timer = false;                // toggles don't matter for flags
        var m = new FeatureManager(ctx, typeof(FeatureManagerTests).Assembly);
        Assert.Equal(new[] { "cmd Media", "cmd Broken", "cmd Timer", "cmd Onboarding", "create Media", "create Timer", "create Onboarding" },
                     Calls(ctx));
        Assert.Equal(3, m.Features.Count);
    }

    [Fact]
    public void Disconnect_all_runs_the_flag_handlers_and_creates_nothing()
    {
        var ctx = Context(AppArgs.Parse(["--disconnect-all"]));
        var m = new FeatureManager(ctx, typeof(FeatureManagerTests).Assembly);
        Assert.Equal(new[] { "cmd Media", "cmd Broken", "cmd Timer", "cmd Onboarding" }, Calls(ctx));
        Assert.Empty(m.Features);
    }

    [Fact]
    public void Toggles_before_StartEnabled_do_not_start_anything()
    {
        var m = new FeatureManager(_ctx, typeof(FeatureManagerTests).Assembly);   // demo mode never calls StartEnabled
        var next = _store.Load();
        next.Features.Timer = false;
        _store.Save(next);
        next.Features.Timer = true;
        _store.Save(next);
        Assert.Equal(0, Get(m, ActivityKind.Timer).Starts);
    }
}

public sealed class StubFeature(ActivityKind kind, FeatureContext ctx) : IIslandFeature
{
    public FeatureContext Context { get; } = ctx;
    public int Starts, Stops;
    public bool? EnabledSeenAtStart, EnabledSeenAtStop;     // what Context.Settings() said inside Start/Stop
    public ActivityKind Kind { get; } = kind;
    public string Title => Kind.ToString();
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 200;
    public FrameworkElement CreateCompactLeft() => throw new NotSupportedException();
    public FrameworkElement CreateCompactRight() => throw new NotSupportedException();
    public FrameworkElement CreatePeek(PeekRequest request) => throw new NotSupportedException();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => throw new NotSupportedException();
    public void Start() { Starts++; EnabledSeenAtStart = Context.Settings().Features.IsEnabled(Kind); }
    public void Stop() { Stops++; EnabledSeenAtStop = Context.Settings().Features.IsEnabled(Kind); }
    public void ApplyDemo(string scenario) { }
}

/// <summary>Records "cmd X" / "create X" into a list kept in ctx.Services.</summary>
public abstract class StubModule(ActivityKind kind, int order) : IFeatureModule
{
    public int Order => order;
    static List<string> Calls(FeatureContext ctx) => ctx.Services.Get(() => new List<string>());
    public virtual IIslandFeature Create(FeatureContext ctx)
    {
        Calls(ctx).Add("create " + kind);
        return new StubFeature(kind, ctx);
    }
    public void HandleCommandLine(FeatureContext ctx)
    {
        Calls(ctx).Add("cmd " + Name);
        if (ctx.Args.ConnectClaude && Name == "Broken") throw new InvalidOperationException("flag boom");
    }
    protected virtual string Name => kind.ToString();
}

public sealed class StubTimerModule() : StubModule(ActivityKind.Timer, 40);
public sealed class StubMediaModule() : StubModule(ActivityKind.Media, 10);
public sealed class StubOnboardingModule() : StubModule(ActivityKind.Onboarding, 900);

public sealed class StubBrokenModule() : StubModule(ActivityKind.Agents, 20)
{
    protected override string Name => "Broken";
    public override IIslandFeature Create(FeatureContext ctx) => throw new InvalidOperationException("boom");
}
