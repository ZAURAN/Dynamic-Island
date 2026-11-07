using System.Diagnostics;
using System.Net.Http;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Demo;
using DynamicIsland.Features.Onboarding;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Settings;

namespace DynamicIsland;

/// <summary>Entry: arguments, global error handlers, single instance, composition (AppHost).</summary>
public partial class App : Application
{
    /// <summary>Parsed command line, for modules that need flags such as <c>--connect-claude</c>.</summary>
    public static AppArgs Args { get; private set; } = AppArgs.Parse([]);

    SingleInstance? _instance;
    IslandWindow? _window;
    TrayIcon? _tray;
    MonitorService? _monitors;
    bool _hiddenByUser;

    /// <summary>True once the real startup ran (below the host check); tests assert it stays false.</summary>
    public static bool StartupRan { get; private set; }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        // `new App()` queues OnStartup on the dispatcher; a test host that pumps it (testhost.exe) must not start the
        // island: it would write the real Run key and %APPDATA%. Only DynamicIsland's own entry point does.
        if (System.Reflection.Assembly.GetEntryAssembly() != typeof(App).Assembly) return;
        StartupRan = true;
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
        // the global handlers keep a running island alive; a half-built one must not live on without a window
        GuardStartup(() => StartIsland(e, paths), () => _instance, Shutdown);
    }

    void StartIsland(StartupEventArgs e, AppPaths paths)
    {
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

        // Shell (task 07): autostart, first run, agent connections, settings window, tray.
        string exe = Environment.ProcessPath ?? "";
        var autostart = AutostartService.For(paths);           // null in a sandbox: the real Run key is out of reach
        var cli = new CliLocator();
        var agents = ctx.Services.Get(() => new AgentConnections(ctx, cli.Find));
        if (Args.Demo == null)
        {
            var first = FirstRun.Run(store, settings, autostart, exe, n => cli.Find(n) != null);
            ctx.Services.Get(() => first);
            if (!first.Ran) AutostartService.Apply(autostart, settings.Autostart, exe);   // keep the Run value pointing at this exe
        }
        store.Changed += st => AutostartService.Apply(autostart, st.Autostart, exe);
        _monitors = new MonitorService();
        var settingsUi = new SettingsLauncher(() => new SettingsWindow(ctx, agents, _monitors.All, () => SettingsTheme.AppsUseLightTheme()));
        ctx.ShowSettings = settingsUi.Show;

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

        if (Args.Demo == null)
        {
            _tray = new TrayIcon(ctx.ShowSettings, () => _hiddenByUser,
                h => { _hiddenByUser = h; _window.SetHiddenByUser(h); }, Restart, () => Shutdown(0));
            _tray.Show();
        }

        if (Args.Demo != null) DemoScenarios.Run(Args.Demo, ctx, features);
        else manager!.StartEnabled();
        if (Args.OpenSettings) Dispatcher.BeginInvoke(ctx.ShowSettings);
    }

    /// <summary>Runs the startup body; any exception → <c>Log.Error</c>, the single-instance mutex is released, exit code 1.</summary>
    internal static void GuardStartup(Action start, Func<SingleInstance?> instance, Action<int> shutdown)
    {
        try { start(); }
        catch (Exception ex)
        {
            Log.Error(ex, "startup failed — exiting");
            instance()?.Dispose();          // the next launch (next Windows sign-in) must not find a living mutex
            shutdown(1);
        }
    }

    /// <summary>A hidden PowerShell waits for this process to end, then starts it again — no mutex or port clash.</summary>
    void Restart()
    {
        try
        {
            Process.Start(RestartCommand.Build(Environment.ProcessId, Environment.ProcessPath!, Environment.GetCommandLineArgs().Skip(1).ToList()));
        }
        catch (Exception ex) { Log.Error(ex, "restart"); return; }        // could not launch the helper: keep running
        Shutdown(0);
    }

    protected override void OnExit(ExitEventArgs e)
    {
        Log.Info($"exit code={e.ApplicationExitCode}");
        _tray?.Dispose();
        _monitors?.Dispose();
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
