using System.Net.Http;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Demo;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland;

/// <summary>Entry: arguments, global error handlers, single instance, composition (AppHost).</summary>
public partial class App : Application
{
    /// <summary>Parsed command line, for modules that need flags such as <c>--connect-claude</c>.</summary>
    public static AppArgs Args { get; private set; } = AppArgs.Parse([]);

    SingleInstance? _instance;
    IslandWindow? _window;

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        // ponytail: software rendering — the D3D device costs ~55 MB of working set for one small layered
        // window (R16i: < 150 MB) and a layered window is read back to system memory every frame anyway;
        // animations cost ~40 % more CPU. Revisit with a hardware path if animation CPU becomes the problem.
        RenderOptions.ProcessRenderMode = RenderMode.SoftwareOnly;
        Args = AppArgs.Parse(e.Args);

        var dataDir = Args.DataDir ?? (Args.Demo != null ? DemoScenarios.CreateTempDataDir() : null);
        var paths = new AppPaths(dataDir, Args.ClaudeSettings, Args.CodexHome);
        try { paths.EnsureCreated(); } catch (Exception ex) { MessageBox.Show(ex.Message, "Dynamic Island"); Shutdown(1); return; }
        Log.Init(paths.LogsDir);
        InstallGlobalHandlers();
        Log.Info($"start pid={Environment.ProcessId} args=[{string.Join(' ', e.Args)}] data={paths.DataDir}");
        if (Args.Unknown.Count > 0) Log.Warn("unknown arguments ignored: " + string.Join(' ', Args.Unknown));

        var store = new SettingsStore(paths.SettingsFile);
        if (Args.DisconnectAll)
        {
            // Modules uninstall what they installed in IFeatureModule.HandleCommandLine; no feature is created.
            _ = new FeatureManager(new FeatureContext(new ActivityHub(), paths, store, store.Load(), Dispatcher, Args.Demo != null, Args));
            Log.Info("--disconnect-all done");
            Shutdown(0);
            return;
        }

        _instance = new SingleInstance();
        if (!_instance.TryAcquire(SingleInstance.NameFor(paths.IsSandboxed ? paths.DataDir : null)))
        {
            Log.Info("another instance owns the mutex — exiting");
            if (!paths.IsSandboxed) NotifyFirstInstance(store.Load());
            Shutdown(0);
            return;
        }

        var settings = store.Load();
        if (Args.Demo != null) DemoScenarios.PrepareSettings(Args.Demo, settings);
        var hub = new ActivityHub();
        // The context owns the current settings and subscribes to store.Changed before anyone else.
        var ctx = new FeatureContext(hub, paths, store, settings, Dispatcher, isDemo: Args.Demo != null, Args);

        FeatureManager? manager = null;
        IReadOnlyList<IIslandFeature> features;
        if (Args.Demo != null && DemoScenarios.IsShellScenario(Args.Demo))
            features = DemoScenarios.ShellFeatures(ctx);
        else
        {
            manager = new FeatureManager(ctx);      // runs modules' HandleCommandLine (--connect-*) before Create
            features = manager.Features;
        }

        _window = new IslandWindow(hub, features, ctx.Settings);
        ctx.Island = _window;
        store.Changed += s => _window.MoveToMonitor(s.MonitorDeviceName);   // also re-reads idle style / fullscreen preference
        _window.Show();

        if (Args.Demo != null) DemoScenarios.Run(Args.Demo, ctx, features);
        else manager!.StartEnabled();
    }

    protected override void OnExit(ExitEventArgs e)
    {
        Log.Info($"exit code={e.ApplicationExitCode}");
        _instance?.Dispose();
        base.OnExit(e);
    }

    void InstallGlobalHandlers()
    {
        DispatcherUnhandledException += (_, e) =>
        {
            Log.Error(e.Exception, "unhandled on dispatcher — island keeps running");
            e.Handled = true;
        };
        TaskScheduler.UnobservedTaskException += (_, e) =>
        {
            Log.Error(e.Exception, "unobserved task exception");
            e.SetObserved();
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
            Log.Error(e.ExceptionObject as Exception, $"unhandled (terminating={e.IsTerminating})");
    }

    /// <summary>Second normal launch: ask the running island to open its settings.</summary>
    static void NotifyFirstInstance(AppSettings s)
    {
        int port = Args.Port ?? s.HookPort;
        try
        {
            using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(2) };
            http.PostAsync($"http://127.0.0.1:{port}/di-hook/app/{s.HookToken}/show-settings", null).GetAwaiter().GetResult();
        }
        catch (Exception ex) { Log.Warn(ex, "show-settings request to the first instance failed"); }
    }
}
