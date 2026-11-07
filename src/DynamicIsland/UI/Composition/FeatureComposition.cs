using System.Reflection;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;

namespace DynamicIsland.UI.Composition;

/// <summary>One per feature, in <c>Features/&lt;Name&gt;/&lt;Name&gt;Module.cs</c>; needs a public parameterless constructor.</summary>
public interface IFeatureModule
{
    int Order { get; }                            // tab order: Media 10, Agents 20, Chat 30, Timer 40, Shelf 50; HUD 100+
    IIslandFeature Create(FeatureContext ctx);

    /// <summary>
    /// Called by <see cref="FeatureManager"/> for every module, before any <see cref="Create"/>, whatever the toggles.
    /// Handle your flags from <c>ctx.Args</c> here: <c>--connect-claude</c>/<c>--connect-codex</c> (install, the app
    /// keeps running) and <c>--disconnect-all</c> (uninstall; the app exits right after — Create/Start never run).
    /// Don't start services here. Exceptions are logged and skipped.
    /// </summary>
    void HandleCommandLine(FeatureContext ctx) { }
}

public sealed class FeatureContext
{
    /// <summary>
    /// <paramref name="settings"/> is the loaded instance. The context follows <c>store.Changed</c> itself and
    /// subscribes first (it exists before any FeatureManager/window), so every other Changed handler — feature
    /// Start/Stop included — already sees the saved settings through <see cref="Settings"/>.
    /// </summary>
    public FeatureContext(ActivityHub hub, AppPaths paths, SettingsStore store, AppSettings settings,
                          Dispatcher ui, bool isDemo, AppArgs args)
    {
        Hub = hub; Paths = paths; Store = store; Ui = ui; IsDemo = isDemo; Args = args;
        _settings = settings;
        store.Changed += s => _settings = s;
        Settings = () => _settings;
    }

    AppSettings _settings;

    public ActivityHub Hub { get; }
    public AppPaths Paths { get; }
    public SettingsStore Store { get; }
    public Func<AppSettings> Settings { get; }
    /// <summary>Parsed command line (same as <c>App.Args</c>); modules read their flags here.</summary>
    public AppArgs Args { get; }
    public Dispatcher Ui { get; }
    public bool IsDemo { get; }
    public ServiceRegistry Services { get; } = new();   // shared singletons between features (AudioService, AgentHub, HookServer…)
    public IslandWindow? Island { get; set; }           // set right after the window is created, before any Start()
    public Action ShowSettings { get; set; } = () => { };   // replaced by ticket 07
}

/// <summary>Shared singletons between features, created on first <see cref="Get{T}"/>. UI thread only.</summary>
public sealed class ServiceRegistry
{
    readonly Dictionary<Type, object> _items = new();

    public T Get<T>(Func<T> factory) where T : class
    {
        if (_items.TryGetValue(typeof(T), out var o)) return (T)o;
        var created = factory();
        _items[typeof(T)] = created;
        return created;
    }

    public T? TryGet<T>() where T : class => _items.TryGetValue(typeof(T), out var o) ? (T)o : null;
}

/// <summary>
/// Discovers <see cref="IFeatureModule"/> types by reflection (ordered by <c>Order</c>), runs their
/// <see cref="IFeatureModule.HandleCommandLine"/>, creates the features (none with <c>--disconnect-all</c>),
/// starts the enabled ones and follows the toggles on <c>Store.Changed</c>. A failing module/feature is logged
/// and skipped — it never takes the island down.
/// </summary>
public sealed class FeatureManager
{
    public FeatureManager(FeatureContext ctx) : this(ctx, typeof(FeatureManager).Assembly) { }

    readonly FeatureContext _ctx;
    readonly HashSet<ActivityKind> _running = new();
    bool _started;

    /// <summary>Scans <paramref name="assembly"/> instead of the app (tests).</summary>
    public FeatureManager(FeatureContext ctx, Assembly assembly)
    {
        _ctx = ctx;
        var modules = new List<IFeatureModule>();
        foreach (var t in assembly.GetTypes())
        {
            if (!typeof(IFeatureModule).IsAssignableFrom(t) || t.IsAbstract || t.IsInterface || t.GetConstructor(Type.EmptyTypes) == null)
                continue;
            try { modules.Add((IFeatureModule)Activator.CreateInstance(t)!); }
            catch (Exception ex) { Log.Error(ex, "feature module " + t.Name); }
        }
        var ordered = modules.OrderBy(m => m.Order).ThenBy(m => m.GetType().Name, StringComparer.Ordinal).ToList();
        foreach (var m in ordered)
        {
            try { m.HandleCommandLine(ctx); }
            catch (Exception ex) { Log.Error(ex, "command line " + m.GetType().Name); }
        }
        var features = new List<IIslandFeature>();
        Features = features;
        if (ctx.Args.DisconnectAll) return;          // the app exits right after: create nothing
        foreach (var m in ordered)
        {
            try { features.Add(m.Create(ctx)); }
            catch (Exception ex) { Log.Error(ex, "feature create " + m.GetType().Name); }
        }
        ctx.Store.Changed += OnSettingsChanged;
    }

    public IReadOnlyList<IIslandFeature> Features { get; }

    /// <summary>Start() for kinds enabled in AppSettings.Features; Onboarding always. Not called in demo mode.</summary>
    public void StartEnabled()
    {
        _started = true;
        foreach (var f in Features)
            if (IsEnabled(f.Kind)) Start(f);
    }

    public bool IsEnabled(ActivityKind k) => _ctx.Settings().Features.IsEnabled(k);

    void OnSettingsChanged(AppSettings s)
    {
        if (!_started) return;
        foreach (var f in Features)
        {
            bool on = s.Features.IsEnabled(f.Kind);
            if (on && !_running.Contains(f.Kind)) Start(f);
            else if (!on && _running.Contains(f.Kind)) Stop(f);
        }
    }

    void Start(IIslandFeature f)
    {
        try { f.Start(); _running.Add(f.Kind); }
        catch (Exception ex) { Log.Error(ex, "feature start " + f.Kind); }
    }

    void Stop(IIslandFeature f)
    {
        _running.Remove(f.Kind);
        try { f.Stop(); }
        catch (Exception ex) { Log.Error(ex, "feature stop " + f.Kind); }
        _ctx.Hub.SetPresence(f.Kind, 0);
    }
}
