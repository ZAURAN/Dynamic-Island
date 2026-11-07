# Interfaces — read this first

Every executor reads this file before writing code. Names are English. Shapes here are contracts: change one only through the orchestrator.

## Project rules

1. **Git on drive E:** — the drive does not record file owners. Run every git command with
   `GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*'` in the environment (bash: prefix the command; PowerShell: set `$env:` vars first). Never change global git config.
2. **Never touch the user's real agent configs** — `%USERPROFILE%\.claude\settings.json`, anything under `%USERPROFILE%\.codex\` — from tests or manual checks. Tests use temp dirs; manual runs use the `--claude-settings` / `--codex-home` overrides pointing into a temp dir. Reading `~/.codex/sessions/*.jsonl` for structure is allowed; never copy message contents into fixtures — write synthetic fixtures.
3. **Never register autostart, Start-menu shortcuts or install into `%LOCALAPPDATA%\Programs` on this machine.** Any run with `--data-dir` or `--demo` is sandboxed (rule in «App entry»). `install.ps1` may only be exercised with `-Destination <temp> -NoAutostart -NoShortcut -NoLaunch`.
4. **Real CLI calls are rationed:** at most 3 short `claude -p` and 3 short `codex exec` runs per ticket, trivial prompts («ответь одним словом: да»), cwd in a temp dir, `codex exec` always with `--skip-git-repo-check -s read-only`.
5. **Threading:** every mutation of hubs, view models and UI happens on the WPF Dispatcher. Services marshal with `Dispatcher.InvokeAsync`. Core classes are not thread-safe and say so.
6. **Errors never crash the island:** a service catches, logs via `Log.Error(ex, "context")`, and degrades its feature. Global handlers (Dispatcher, TaskScheduler, AppDomain) log and keep running.
7. **UI text is Russian**, code identifiers and logs are English.
8. **Stack:** .NET 8 SDK 8.0.425 (installed), C# 12, WPF + WinForms (NotifyIcon only). Windows 11 26200 dev machine; target Win10 2004+.
   **Check command (one):** `dotnet test DynamicIsland.sln` — builds everything and runs all tests; must be 0 errors, 0 failed. Warnings as errors are not enabled.
   **Single test class:** `dotnet test DynamicIsland.sln --filter FullyQualifiedName~SpringTests`.
   **Commands:** build `dotnet build DynamicIsland.sln -c Debug`, test `dotnet test DynamicIsland.sln`, demo screenshot `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario <name> -Out shots\<name>.png`. Every ticket ends with build + tests green and, if it touched UI, screenshots of its demo scenarios looked at (Read the PNG).
9. **Packages allowed:** `NAudio` (audio meter/volume), `xunit`, `xunit.runner.visualstudio`, `Microsoft.NET.Test.Sdk`. Anything else — ask the orchestrator (report `NEEDS_CONTEXT`).

## Границы, решённые в спецификации

### Layout

```
DynamicIsland.sln
src/DynamicIsland/DynamicIsland.csproj   WinExe; net8.0-windows10.0.19041.0; UseWPF + UseWindowsForms; Nullable enable;
                                         app.manifest: PerMonitorV2 DPI, supportedOS Win10; RootNamespace DynamicIsland
  App.xaml(.cs)          entry, arg parsing, global handlers, composition (AppHost)
  Core/                  pure logic — no WPF/WinRT types (except System.Windows.Media.Color is NOT allowed either; use (byte r,g,b))
  Platform/              Win32/WinRT/process/registry/network services
  UI/                    IslandWindow, shared controls, theme resources, SettingsWindow
  Features/<Name>/       one folder per activity: its service glue, view model, views
  Demo/                  demo scenarios
tests/DynamicIsland.Tests/   xUnit, net8.0-windows10.0.19041.0, references src project
tools/shot.ps1           launches `--demo`, captures top-center region of primary monitor to PNG, kills the process
install.ps1, uninstall.ps1, README.md (Russian)
```

### App entry (`App.xaml.cs`)

Arguments: `--demo <scenario>`, `--data-dir <path>`, `--port <n>`, `--claude-settings <path>`, `--codex-home <path>`, `--connect-claude`, `--connect-codex`, `--disconnect-all`, `--settings` (open settings on start), `--autostart` (passed by the Run key; behaves as normal start).

- **Sandboxed run** = `--demo` or `--data-dir` given: never writes the Run key, never touches real `~/.claude` / `~/.codex` unless the override paths are given, mutex name `Local\DynamicIsland.<sha1(dataDir)[..8]>`. `--demo` also uses a fresh temp data dir, starts **no** real services (no SMTC, no audio meter, no hook server, no watchers), and feeds view models from `Demo/DemoScenarios`.
- **Normal run**: mutex `Local\DynamicIsland.Singleton`; if taken → POST `http://127.0.0.1:<port>/di-hook/app/<token>/show-settings`, exit.
- `--disconnect-all` → uninstall Claude hooks and Codex hooks from the (possibly overridden) paths, exit 0. Used by `uninstall.ps1`.
- `--connect-claude` / `--connect-codex` → install the hooks without UI (used for E2E checks with overrides), then continue running.

`AppPaths` (Platform): `DataDir` (`%APPDATA%\DynamicIsland` or `--data-dir`), `LocalDir` (`%LOCALAPPDATA%\DynamicIsland`, or `<data-dir>\local` when sandboxed), `LogsDir = LocalDir\logs`, `ChatWorkspace = LocalDir\chat-workspace`, `ClaudeSettingsPath` (`%USERPROFILE%\.claude\settings.json` or override), `CodexHome` (`%CODEX_HOME%` or `%USERPROFILE%\.codex`, or override).

`Log` (Platform, static): `Info/Warn/Error(Exception?, string)`, file `LogsDir\island.log`, rolls at 1 MB, keeps 3.

### Settings (`Core/Settings`)

```csharp
public enum IdleStyle { Pill, Sliver, Hidden }
public enum ChatProvider { Claude, Codex }
public sealed class AppSettings {
    public int SchemaVersion { get; set; } = 1;
    public bool FirstRunDone { get; set; }
    public bool Autostart { get; set; } = true;
    public string? MonitorDeviceName { get; set; }          // null = primary
    public bool HideInFullscreen { get; set; } = true;
    public IdleStyle IdleStyle { get; set; } = IdleStyle.Pill;
    public FeatureToggles Features { get; set; } = new();   // Media, Agents, Chat, Timer, Shelf, VolumeHud, Battery, Keyboard, Privacy — all true
    public ChatProvider DefaultChatProvider { get; set; } = ChatProvider.Claude;
    public bool ChatHotkey { get; set; } = true;             // Ctrl+Alt+Space
    public bool ClaudeConnected { get; set; }
    public bool CodexApprovalsConnected { get; set; }
    public bool ApprovalsInIsland { get; set; } = true;
    public int ApprovalTimeoutSec { get; set; } = 60;        // clamp 15..300
    public int HookPort { get; set; } = 47823;
    public string HookToken { get; set; } = "";              // 32 hex chars, generated on first load if empty
}
public sealed class SettingsStore {           // path injected
    public SettingsStore(string filePath);
    public AppSettings Load();                // missing → defaults; corrupt → rename to *.broken-<ts>, defaults; unknown fields ignored
    public void Save(AppSettings s);          // atomic: write temp + File.Replace/Move
    public event Action<AppSettings>? Changed; // raised after Save
}
```
JSON: System.Text.Json, camelCase, enums as strings, indented.

### Island core (`Core/Island`)

```csharp
public enum IslandMode { Hidden, Idle, Compact, Peek, Expanded }
public enum ActivityKind { Media, Agents, Timer, Shelf, Chat, Volume, Battery, Keyboard, Privacy, Onboarding }

public static class Priorities {               // compact presence
    public const int AgentPermission = 100, TimerFinished = 90, AgentWorking = 70,
                     MediaPlaying = 60, TimerRunning = 50, AgentDone = 40, MediaPaused = 20, None = 0;
}

public sealed class Spring {                   // one scalar
    public Spring(double value, double response, double dampingFraction);
    public double Value { get; } public double Velocity { get; } public double Target { get; set; }
    public void Retune(double response, double dampingFraction);   // keeps value+velocity
    public bool Step(double dtSeconds);        // semi-implicit Euler, substeps ≤ 1/120 s; returns true while moving
    public bool IsAtRest { get; }              // |x-target| < 0.01 && |v| < 0.01
    public void Snap(double value);
}

public readonly record struct IslandSize(double Width, double Height, double BottomRadius);

public static class IslandLayout {             // all DIP; values from spec «Дизайн»
    public static IslandSize IdlePill, IdleSliver, Peek /*default 400×76×28*/, Bubble;
    public const double ShoulderRadius = 8, BubbleGap = 6, HoverMargin = 24;
    public static IslandSize Compact(double contentWidth);         // clamps 300..420, h 36, r 16
    public static IslandSize Expanded(double pageHeight);          // w 560, h clamp 200..400, r 36
    public static (double w, double h) WindowSize = (760, 460);
}

public sealed record PeekRequest(ActivityKind Kind, string CoalesceKey, TimeSpan Duration,
                                 bool Sticky, int Priority, object? Payload);   // Sticky = until Dismiss(key)

public sealed class PeekQueue {                // pure; time injected
    public PeekQueue(Func<DateTimeOffset> now);
    public void Enqueue(PeekRequest r);        // same CoalesceKey as current → replace payload, restart timer; queued same key → replace
    public void Dismiss(string coalesceKey);
    public PeekRequest? Current { get; }
    public bool Tick();                         // advances; returns true if Current changed; ≥ 0.8 s between peeks; higher Priority jumps the queue (never preempts a Sticky current of higher/equal priority)
}

public sealed class ActivityHub {              // UI thread only
    public void SetPresence(ActivityKind kind, int priority);   // 0 removes
    public ActivityKind? Primary { get; }       // highest priority; ties → most recently raised
    public ActivityKind? Secondary { get; }     // next one (for the bubble), null if none
    public event Action? PresenceChanged;
    public PeekQueue Peeks { get; }
    public event Action? PeekChanged;           // raised by hub when Peeks.Tick() reports change (hub owns a 100 ms DispatcherTimer only while peeks exist)
    public void RequestPeek(PeekRequest r);
    public void DismissPeek(string key);
}

public sealed record PresenterInput(ActivityKind? Primary, ActivityKind? Secondary, PeekRequest? Peek,
    bool Hovering, bool Pinned /*chat focus or drag in progress*/, bool ForceExpanded /*hotkey/click*/,
    ActivityKind? RequestedPage, bool HiddenByFullscreen, bool HiddenByUser, IdleStyle IdleStyle,
    double CompactContentWidth, double ExpandedPageHeight);
public sealed record IslandVisual(IslandMode Mode, ActivityKind? Content, IslandSize Size, ActivityKind? Bubble);

public static class IslandPresenter {          // pure — the single place deciding what the island shows
    public static IslandVisual Compute(PresenterInput i);
    // order: hidden → Hidden; (Hovering||Pinned||ForceExpanded) → Expanded (page = RequestedPage ?? Primary ?? Media);
    // Peek != null → Peek; Primary != null → Compact (+ Bubble = Secondary); else Idle by IdleStyle (Hidden style → Hidden mode but hover zone stays).
}
```

### Feature contract (`UI/IIslandFeature.cs`)

```csharp
public interface IIslandFeature {
    ActivityKind Kind { get; }
    string Title { get; }                 // Russian tab name: «Музыка», «Агенты», «Спросить», «Таймер», «Полка»
    string Glyph { get; }                 // Segoe Fluent Icons code point for tab and bubble
    bool HasExpandedPage { get; }
    double CompactContentWidth { get; }   // DIP, feeds IslandLayout.Compact
    double ExpandedPageHeight { get; }
    FrameworkElement CreateCompactLeft();
    FrameworkElement CreateCompactRight();
    FrameworkElement CreatePeek(PeekRequest request);
    FrameworkElement? CreateExpandedPage();
    FrameworkElement CreateBubbleIcon();
    void Start();                          // feature enabled → start its services, publish presence
    void Stop();                           // disabled → stop services, SetPresence(kind, 0)
    void ApplyDemo(string scenario);       // demo mode: fill view model with fake data
}
```
Features: `Media`, `Agents`, `Chat`, `Timer`, `Shelf` (pages), and HUD-only `Volume`, `Battery`, `Keyboard`, `Privacy` (no page, no tab; Privacy also draws the indicator dots through `IslandWindow.SetPrivacyDots(bool mic, bool cam)`).

### Feature composition (`UI/Composition`) — so parallel tickets never edit one shared file

```csharp
public interface IFeatureModule {                 // one per feature, in Features/<Name>/<Name>Module.cs
    int Order { get; }                            // tab order: Media 10, Agents 20, Chat 30, Timer 40, Shelf 50; HUD 100+
    IIslandFeature Create(FeatureContext ctx);
}
public sealed class FeatureContext {
    public ActivityHub Hub { get; } public AppPaths Paths { get; } public SettingsStore Store { get; }
    public Func<AppSettings> Settings { get; } public Dispatcher Ui { get; } public bool IsDemo { get; }
    public ServiceRegistry Services { get; }      // shared singletons between features (AudioService, AgentHub, HookServer…)
    public IslandWindow? Island { get; set; }     // set right after the window is created, before any Start()
    public Action ShowSettings { get; set; } = () => { };   // replaced by ticket 07
}
public sealed class ServiceRegistry { public T Get<T>(Func<T> factory) where T : class; public T? TryGet<T>() where T : class; }
public sealed class FeatureManager {
    public FeatureManager(FeatureContext ctx);    // discovers IFeatureModule types in the assembly by reflection, ordered by Order
    public IReadOnlyList<IIslandFeature> Features { get; }
    public void StartEnabled();                   // Start() for kinds enabled in AppSettings.Features; Onboarding always
    // subscribes Store.Changed: toggled off → Stop(), on → Start(). Kind→toggle: Media→Media, Agents→Agents, Chat→Chat, Timer→Timer,
    // Shelf→Shelf, Volume→VolumeHud, Battery→Battery, Keyboard→Keyboard, Privacy→Privacy.
    public bool IsEnabled(ActivityKind k);
}
```
App-level services that must run regardless of a toggle (the hook server) are created and started inside the module's `Create`, not in `Start`.

### Island window (`UI/IslandWindow`)

Owns: the transparent topmost window, shape geometry, springs (`width`, `height`, `radius`, `bubbleX`, `bubbleScale`), content transitions, hover tracking, focus mode, tab strip.

```csharp
public sealed partial class IslandWindow : Window {
    public IslandWindow(ActivityHub hub, IReadOnlyList<IIslandFeature> features, Func<AppSettings> settings);
    public void ExpandTo(ActivityKind page);      // used by hotkey (Chat) and bubble click
    public void Collapse();
    public void SetPinned(bool pinned);           // chat focus / drag
    public void EnterKeyboardMode();              // removes WS_EX_NOACTIVATE, Activate(); LeaveKeyboardMode() restores
    public void LeaveKeyboardMode();
    public void SetHiddenByFullscreen(bool hidden);
    public void SetHiddenByUser(bool hidden);
    public void SetPrivacyDots(bool mic, bool cam);
    public void MoveToMonitor(string? deviceName);
    public event Action<IReadOnlyList<string>>? FilesDropped;   // shelf
}
```
Rules: window styles `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` (set in `SourceInitialized`), `ShowInTaskbar=false`, `Topmost=true`, `AllowsTransparency=true`, background transparent; size `IslandLayout.WindowSize`, top edge at monitor top, centered. Rendering hook (`CompositionTarget.Rendering`) is attached only while a spring moves; detached at rest. Hover = `CursorTracker` (Platform, 20 Hz `GetCursorPos`) → dwell 120 ms to expand, 350 ms outside shape+24 DIP to collapse. Shape geometry built by `IslandShapeGeometry.Build(IslandSize size, double centerX, double shoulder)` → `StreamGeometry` (flat top at y = 0, concave shoulders, bottom corners radius R).

### Platform services

```csharp
MonitorService    : IReadOnlyList<MonitorInfo> All(); MonitorInfo Resolve(string? deviceName); event Action? DisplaysChanged;
                    record MonitorInfo(string DeviceName, string FriendlyName, Int32Rect BoundsPx, double DpiScale, bool IsPrimary)
ForegroundWatcher : SetWinEventHook(EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT); event Action? ForegroundChanged;
                    bool IsFullscreenOn(MonitorInfo m)  // fg window covers monitor bounds, not Progman/WorkerW/Shell_TrayWnd; or SHQueryUserNotificationState ∈ {BUSY, RUNNING_D3D_FULL_SCREEN, PRESENTATION_MODE}
                    re-asserts HWND_TOPMOST on each foreground change
CursorTracker     : Start(int hz)/Stop(); event Action<Point /*screen px*/>? Moved; bool LeftButtonDown
AutostartService  : bool IsEnabled(); void Enable(string exePath); void Disable();  // HKCU\...\Run value "DynamicIsland" = "\"<exe>\" --autostart"
SingleInstance    : bool TryAcquire(string name)
TrayIcon          : WinForms NotifyIcon, icon drawn at runtime; menu «Настройки», «Скрыть остров»/«Показать остров», «Перезапустить», «Выход»; double-click → settings
HotkeyService     : bool Register(ModifierKeys, Key, Action) → false if taken (RegisterHotKey on a message-only HwndSource)
CliLocator        : string? Find(string name)   // PATH + %APPDATA%\npm; prefers name.exe, then name.cmd
                    ProcessStartInfo Build(string resolvedPath, IEnumerable<string> fixedArgs) // .cmd → cmd.exe /d /s /c with quoted args; user text never in args
```

### Media (`Features/Media` + `Platform/MediaService`, `Platform/AudioService`, `Core/Media/ColorExtractor`)

```csharp
public sealed record MediaTrack(string Title, string Artist, string Album, string SourceAppId, string SourceAppName);
public sealed record MediaSessionInfo(string Id, string AppName);
public sealed class MediaSnapshot {
    public MediaTrack? Track; public bool IsPlaying; public TimeSpan? Position; public TimeSpan? Duration;
    public DateTimeOffset PositionAt; public bool CanSeek, CanNext, CanPrevious, CanPlayPause;
    public BitmapSource? Artwork /*frozen*/; public (byte r, byte g, byte b) Accent;
    public IReadOnlyList<MediaSessionInfo> Sessions = []; public string? CurrentSessionId;
    public TimeSpan? EstimatedPosition(DateTimeOffset now);   // extrapolates while playing, clamps to Duration
}
public sealed class MediaService {    // GlobalSystemMediaTransportControlsSessionManager
    public MediaSnapshot Current { get; } public event Action? Changed; public event Action<MediaTrack>? TrackChanged;
    public Task PlayPauseAsync(); Task NextAsync(); Task PreviousAsync(); Task SeekAsync(TimeSpan p); void SelectSession(string id);
    public void Start(); public void Stop();     // re-acquires manager after resume (SystemEvents.PowerModeChanged)
}
public sealed class AudioService {    // NAudio
    public float ReadPeak();                     // 0..1, default render device; 0 on any error
    public event Action<float, bool>? VolumeChanged;   // level 0..1, muted
    public void Start(); public void Stop();     // re-subscribes on default device change
}
public static class ColorExtractor { public static (byte r, byte g, byte b) Dominant(ReadOnlySpan<byte> bgra, int width, int height); }
// saturated-pixel weighted average, lightened to HSL L ≥ 0.55; grayscale image → (245,245,247)
public static class AppNames { public static string Friendly(string sourceAppUserModelId); } // Spotify, Chrome, Edge, Firefox, Яндекс Музыка, Apple Music, VLC, … else exe name without extension
```

### Agents (`Core/Agents`, `Platform/HookServer`, `Platform/CodexRolloutWatcher`, `Features/Agents`)

```csharp
public enum AgentProvider { Claude, Codex }
public enum AgentState { Starting, Thinking, RunningTool, WaitingPermission, WaitingInput, Done, Error }
public enum AgentEventKind { SessionStart, PromptSubmitted, ToolStarted, ToolFinished, PermissionRequested,
                             NeedsPermissionInTerminal, WaitingInput, Stopped, Failed, TurnAborted, SessionEnd }
public sealed record AgentEvent(AgentProvider Provider, string SessionId, AgentEventKind Kind, DateTimeOffset At,
    string? Cwd = null, string? ToolName = null, string? Action = null /*Russian summary*/, string? Message = null);
public sealed class AgentSession {
    public string Id; public AgentProvider Provider; public string? Cwd; public string ProjectName; // folder name of Cwd, else "Сессия"
    public AgentState State; public string? Action; public DateTimeOffset TurnStartedAt, LastEventAt;
    public string? LastMessage; public AgentPermission? Pending;
}
public sealed record AgentPermission(string RequestId, AgentProvider Provider, string SessionId,
                                     string ToolName, string Action, DateTimeOffset At);
public enum PermissionDecision { Allow, Deny, Terminal }

public sealed class AgentHub {                    // UI thread only
    public IReadOnlyList<AgentSession> Sessions { get; }   // ordered: WaitingPermission, working, waiting input, done
    public event Action? Changed;
    public event Action<AgentSession>? Completed;           // for the «Готово» peek
    public event Action<AgentPermission>? PermissionRaised;
    public void Apply(AgentEvent e);
    public Task<PermissionDecision> RequestPermissionAsync(AgentPermission p, TimeSpan timeout, CancellationToken ct);  // Terminal on timeout/cancel
    public void Resolve(string requestId, PermissionDecision d);
    public void IgnoreCwd(string cwd);                       // chat workspace — sessions there are never shown
    public void Sweep(DateTimeOffset now);                   // working/waiting with no event 15 min → removed; Done after 5 min → removed
    public int PresencePriority { get; }                     // Priorities.AgentPermission / AgentWorking / AgentDone / None
}

public static class AgentActions {                // Russian action text from tool name + input (shared by Claude and Codex)
    public static string Describe(string toolName, JsonElement toolInput);
    // Bash/PowerShell/shell/exec_command → «Запускает <command ≤ 40 chars>»; Edit/Write/MultiEdit/NotebookEdit/apply_patch → «Правит <file name>»;
    // Read → «Читает <file name>»; Grep/Glob → «Ищет «<pattern>»»; WebFetch/WebSearch → «Ищет в сети»; Task/Agent → «Запустил подагента»;
    // TodoWrite → «Обновляет план»; mcp__<server>__<tool> → «MCP · <tool>»; otherwise the tool name.
}
public static class HookPayloadMapper {
    public static AgentEvent? Map(AgentProvider provider, JsonElement payload, DateTimeOffset now);
    // hook_event_name: SessionStart, UserPromptSubmit→PromptSubmitted, PreToolUse→ToolStarted, PostToolUse→ToolFinished,
    // PermissionRequest→PermissionRequested, Notification(notification_type permission_prompt)→NeedsPermissionInTerminal,
    // Notification(idle_prompt|agent_needs_input)→WaitingInput, Stop→Stopped(Message = last_assistant_message),
    // StopFailure→Failed, SessionEnd; unknown → null. Missing fields tolerated.
    public static string PermissionResponse(PermissionDecision d);
    // Allow → {"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}
    // Deny  → {"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"Отклонено в Dynamic Island"}}}
    // Terminal → "" (empty body = no decision → normal terminal prompt)
}

public sealed class HookServer {                  // TcpListener 127.0.0.1:port, minimal HTTP/1.1, Connection: close
    public HookServer(int port, string token, AgentHub hub, Func<AppSettings> settings, Dispatcher ui, Action showSettings);
    public bool Start();                          // false if port busy (logged); Stop()
    // POST /di-hook/claude/<token> and /di-hook/codex/<token>: body ≤ 1 MB JSON hook payload.
    //   PermissionRequest → if settings.ApprovalsInIsland && island visible: await hub.RequestPermissionAsync(timeout = ApprovalTimeoutSec) → body PermissionResponse(d); else 200 empty at once.
    //   other events → 200 empty at once, then hub.Apply on the Dispatcher.
    // POST /di-hook/app/<token>/show-settings → showSettings().
    // wrong token → 403; malformed → 400; never throws to the listener loop.
}

public sealed record HookEntry(string EventName, string? Matcher, string Command, string? CommandWindows, int TimeoutSec);
public static class HooksJsonInstaller {          // works for Claude settings.json and Codex hooks.json (same shape: {"hooks":{Event:[{matcher,hooks:[{type,command,...}]}]}})
    public const string Marker = "/di-hook/";
    public static void Install(string path, IReadOnlyList<HookEntry> entries); // backup "<path>.dynamic-island-<yyyyMMdd-HHmmss>.bak" if file exists; removes our old entries first (idempotent); keeps every other key/entry; atomic write
    public static void Uninstall(string path);    // removes entries whose command contains Marker; drops groups/events left empty; no-op if none
    public static bool IsInstalled(string path);
    // invalid JSON → throws HooksConfigException (message in Russian for UI); file missing → created (Install) / no-op (Uninstall)
}
public static class AgentHooks {
    public static IReadOnlyList<HookEntry> ForClaude(int port, string token);
    // events: SessionStart, UserPromptSubmit, PreToolUse, PostToolUse, Notification, Stop, SessionEnd → command
    //   `curl.exe -s --connect-timeout 1 -m 2 --data-binary "@-" http://127.0.0.1:<port>/di-hook/claude/<token> ; exit 0`, timeout 5;  // D02 (таск 03): без --connect-timeout отказ соединения на Windows 2.2 s, с ним 1.2–1.4 s
    // PermissionRequest → same with -m <300+20>, timeout 330.
    public static IReadOnlyList<HookEntry> ForCodex(int port, string token);
    // only PermissionRequest (activity comes from rollout files), command/commandWindows per Codex' Windows shell (verify in codex source), timeout 330.
}

public sealed class CodexRolloutWatcher {         // %CODEX_HOME%\sessions\**\rollout-*.jsonl
    public CodexRolloutWatcher(string codexHome, Action<AgentEvent> onEvent);   // onEvent called on a worker thread — caller marshals
    public void Start(); public void Stop();
    // FileSystemWatcher (Created/Changed, *.jsonl, subdirs) + 2 s safety poll; on discovery read line 1 (session_meta) and the last 64 KB to
    // derive current state, then tail appended bytes only; ignores files not modified in 15 min, subagent sessions (session_meta.payload.source is an object with "subagent"),
    // and sessions whose cwd is ignored by the hub. Partial last line buffered. Unknown types skipped.
}
public static class CodexRolloutParser {
    public static AgentEvent? Parse(string jsonLine, string sessionId, DateTimeOffset now);
    // session_meta → SessionStart(Cwd); event_msg/task_started → PromptSubmitted; event_msg/item_completed with item.type CommandExecution → ToolFinished(Action from parsed_cmd[0].cmd);
    // response_item function_call|custom_tool_call → ToolStarted(Action via AgentActions or name); event_msg/task_complete → Stopped(Message = last_agent_message);
    // event_msg/turn_aborted → TurnAborted. Discriminate only on type + payload.type.
}
```

### Chat (`Core/Chat`, `Platform/ChatRunner`, `Features/Chat`)

```csharp
public abstract record ChatEvent;
public sealed record ChatSessionStarted(string SessionId) : ChatEvent;
public sealed record ChatTextDelta(string Text) : ChatEvent;        // append
public sealed record ChatTextReplace(string Text) : ChatEvent;      // full text so far (when the CLI sends whole messages)
public sealed record ChatCompleted(string? FinalText) : ChatEvent;
public sealed record ChatFailed(string Message) : ChatEvent;        // Russian, user-facing
public static class ClaudeStreamParser { public static IEnumerable<ChatEvent> Parse(string jsonLine); }
// system/init → ChatSessionStarted(session_id); stream_event with event.delta.type == "text_delta" → ChatTextDelta;
// assistant message (no partials seen) → ChatTextReplace(concatenated text blocks); result → ChatCompleted(result) or ChatFailed when is_error.
public static class CodexStreamParser { public static IEnumerable<ChatEvent> Parse(string jsonLine); }
// thread.started → ChatSessionStarted(thread_id); item.updated/item.completed with item.type agent_message → ChatTextReplace(item.text);
// turn.completed → ChatCompleted(null); turn.failed / error → ChatFailed(message).
public sealed class ChatRunner {
    public ChatRunner(CliLocator cli, AppPaths paths);
    public bool IsAvailable(ChatProvider p);
    public Task RunAsync(ChatProvider p, string prompt, string? resumeSessionId, Action<ChatEvent> onEvent, CancellationToken ct);
    // prompt goes through stdin (UTF-8, no BOM), never argv. cwd = paths.ChatWorkspace. Cancel → Process.Kill(entireProcessTree: true).
    // Claude: claude -p --output-format stream-json --verbose --include-partial-messages --tools "" --settings "<LocalDir>\chat-settings.json" (file contains {"disableAllHooks":true}) [--resume <id>]
    // Codex:  codex exec --json --skip-git-repo-check -s read-only --disable hooks -C <ChatWorkspace> - ; resume: codex exec resume <id> --json --skip-git-repo-check -
    // Verify every flag against `claude --help` / `codex exec --help` of the installed versions; drop a flag the CLI rejects and record that in the ticket report.
    // Non-zero exit with no ChatCompleted → ChatFailed with the last stderr line; no output for 5 min → kill + ChatFailed("Нет ответа 5 минут").
}
```

### Timer, Shelf, HUD (`Features/*`, `Platform/*`)

```csharp
public sealed class TimerModel {                   // Core/Timer — pure, clock injected
    public TimerModel(Func<DateTimeOffset> now);
    public TimeSpan Duration; public TimeSpan Remaining { get; } public bool IsRunning { get; } public bool IsFinished { get; }
    public void Start(TimeSpan duration); void Pause(); void Resume(); void Reset(); void Add(TimeSpan delta); // Add clamps ≥ 0
}
public sealed class ShelfStore {                   // Core/Shelf
    public ShelfStore(string filePath);           // DataDir\shelf.json
    public IReadOnlyList<string> Items { get; }   // full paths, newest first, max 24, no duplicates
    public void Add(IEnumerable<string> paths); void Remove(string path); void Clear(); int PruneMissing(); // persists atomically
}
PowerService    : event Action<int percent, bool charging>? ; bool HasBattery   // SystemEvents.PowerModeChanged + 30 s poll
KeyboardService : event Action<string code /*RU,EN…*/, string name>? LayoutChanged; event Action<bool>? CapsLockChanged;   // 4 Hz poll, only while started
PrivacyService  : event Action<bool micInUse, bool camInUse, string? appName>? Changed;   // 0.5 Hz poll of HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{microphone,webcam} (incl. NonPackaged): LastUsedTimeStop == 0 && LastUsedTimeStart > 0
```

## Test seams

- `IslandPresenter.Compute`, `PeekQueue`, `ActivityHub` priorities, `Spring` — pure, unit-tested.
- `HookPayloadMapper`, `AgentActions`, `CodexRolloutParser`, `ClaudeStreamParser`, `CodexStreamParser` — fixture JSON lines.
- `HooksJsonInstaller` — temp files: install into empty/missing/foreign-hooks/invalid files, idempotency, uninstall leaves foreign entries byte-equivalent in meaning.
- `AgentHub` — event sequences → states; permission timeout → Terminal; sweep.
- `HookServer` — real loopback HTTP from the test: event → 200 empty; PermissionRequest resolved by test → JSON body; wrong token → 403.
- `SettingsStore`, `ShelfStore`, `TimerModel`, `ColorExtractor`, `MediaSnapshot.EstimatedPosition` — pure/temp files.
- Visual: `tools\shot.ps1` + `--demo` scenarios: `idle`, `sliver`, `media`, `media-peek`, `media-expanded`, `agents`, `permission`, `done`, `chat`, `timer`, `timer-done`, `shelf`, `volume`, `battery`, `layout`, `privacy`, `bubble`, `onboarding`, `tour` (cycles all, 3 s each).

## Построено тасками

### T01 — каркас (добавления сверх контракта, все сигнатуры контракта без изменений)

- `IslandLayout.HiddenSize`; `PeekQueue.IsEmpty`; чистый `Core/Island/HoverDwell` (логика задержек наведения 120/350 мс).
- `FeatureToggles.IsEnabled(ActivityKind)`; `FeatureManager(FeatureContext ctx, Assembly assembly)` (сборка для поиска модулей — для тестов); `SettingsStore.FilePath`.
- `FeatureContext(ActivityHub hub, AppPaths paths, SettingsStore store, AppSettings settings, Dispatcher ui, bool isDemo, AppArgs args)`, свойство `Args`. Контекст подписан на `store.Changed` первым — `ctx.Settings()` в `Start`/`Stop` и любых обработчиках уже отдаёт сохранённые настройки. Поля настроек в App нет.
- `IslandWindow.RequestLayout()` — фича вызывает `ctx.Island?.RequestLayout()` после смены `CompactContentWidth`/`ExpandedPageHeight`: форма пружинит к новому размеру, показанный слой берёт новые размеры.
- `IFeatureModule.HandleCommandLine(FeatureContext ctx)` — метод по умолчанию (пустой). FeatureManager вызывает его у всех модулей по `Order` до любого `Create`, независимо от переключателей; флаги читать из `ctx.Args`; сервисы в нём не запускать. `--connect-claude`/`--connect-codex` — обработай в хуке, дальше `Create`/`Start` как обычно. `--disconnect-all` — App создаёт FeatureManager до мьютекса, вызываются только хуки, фичи не создаются, App выходит с 0. **App.xaml.cs таскам 03/04 править не нужно.**
- `IslandWindow`: `Monitor`, `Visual`, `PlayIntro()`, `PagePadding`, `TabStripHeight`, `PageWidth` — фичи берут размеры страницы отсюда.
- `ForegroundWatcher(IntPtr islandHwnd)`, `ReassertTopmost()`.
- Аргументы командной строки — `App.Args` / `ctx.Args` (тип `AppArgs`); `--connect-*` и `--disconnect-all` выполняют модули через `HandleCommandLine`.
- `AppPaths` принимает переопределения путей в конструкторе; `Log.Info/Warn/Error` имеют перегрузки с `Exception?`.
- Рендер: `RenderMode.SoftwareOnly` (аппаратный давал 162 МБ при пределе 150 МБ). Цена — анимации дороже по CPU; не переключать без замера.
- Общие контролы: `UI/Controls/*` (IconButton, SegmentedControl, ToggleSwitch, ProgressBarSlim, ProgressRing), тема — `UI/Theme.xaml`, пружины в UI — `UI/SpringDriver`.
- Демо: `Demo/DemoScenarios` маршрутизирует `--demo <scenario>` во все фичи через `ApplyDemo`; `Demo/ShapeDemoFeature` — заглушка только для демо (`shape-*`, `bubble`). `tour` — за таском 08.

### T02 — музыка

- `MediaService(Dispatcher ui)`; `MediaTrack` / `MediaSessionInfo` / `MediaSnapshot` живут в `DynamicIsland.Platform` (не Core — из-за `BitmapSource`); `MediaService.Accent(BitmapSource)`.
- `AudioService(Dispatcher ui)` — `Start`/`Stop` со счётчиком ссылок; общий экземпляр: `ctx.Services.Get(() => new AudioService(ctx.Ui))`.
- `ColorExtractor.Neutral`; `AppNames.Friendly` (неизвестное → имя exe/пакета, пустое → «Плеер»).
- `MediaModule` Order 10 (Media, «Музыка», глиф U+EC4F); `VolumeModule` Order 100 (Volume, без страницы и присутствия).
- Ключи всплытий: `"media"` (3 s, приоритет 60), `"volume"` (1.5 s, приоритет 80); `Payload = null`, виды живые; `record VolumeLevel(float Level, bool Muted)`.

### T05 — чат

- `ChatEvent`-ы как в контракте; `ClaudeStreamParser.Parse`, `CodexStreamParser.Parse`.
- `ChatRunner.RunAsync(provider, prompt, resumeSessionId, onEvent, ct)`, `IsAvailable`, `InstallHint`.
- Флаги Claude (сверены): `-p --output-format stream-json --verbose --include-partial-messages --tools "" --settings <файл с disableAllHooks> --strict-mcp-config --disable-slash-commands [--resume <id>]`.
- Флаги Codex: `exec --json --skip-git-repo-check -s read-only --disable hooks -C <dir> -`; `exec resume <id>` не принимает `-s`/`-C` → `-c sandbox_mode=read-only`, рабочая папка — cwd процесса.
- `CliLocator.Find/Build`: `.cmd` через `cmd.exe /d /s /c` только с фиксированными аргументами; аргументы с `"`, `%`, переводом строки отклоняются.
- `HotkeyService.Register / Unregister / IsTaken` — общий через `ctx.Services`. **D01:** `Ctrl+Alt+Space` на этой машине занят Claude Desktop (ошибка 1409) — нужны запасные сочетания (таск 07).
- `ChatModule`: Order 30, демо `chat`.
- Известно: у `UI/Controls/SegmentedControl` квадратный фон (обойдено Clip в чате) — для таска 08.

### T06 — вишки

- `DynamicIsland.Core.Countdown.TimerModel(Func<DateTimeOffset> now)`: `Duration { get; private set; }`, `Remaining`, `IsRunning`, `IsFinished`, `Start / Pause / Resume / Reset / Add` (клэмп ≥ 0).
- `DynamicIsland.Core.Shelf.ShelfStore(string path)`: `Items`, `Add / Remove / Clear / PruneMissing`; без дублей, новые сверху, максимум 24.
- `Platform.PowerService(Dispatcher)`: `HasBattery`, `Percent`, `IsCharging`, `event Changed(int, bool)`, `Start / Stop`.
- `Platform.KeyboardService(Dispatcher)`: `LayoutChanged(string, string)`, `CapsLockChanged(bool)`, `Start / Stop`, статический `DescribeLayout(int)`.
- `Platform.PrivacyService(Dispatcher)`: `Changed(bool mic, bool cam, string? app)`, `Start / Stop`, статические `Read`, `FindActive`, `AppNameFromKey`.
- Модули: `Features.TimerHud.TimerModule` (Order 40), `Features.Shelf.ShelfModule` (50), `Features.Battery.BatteryModule` (100), `Features.KeyboardHud.KeyboardModule` (101), `Features.Privacy.PrivacyModule` (102).
- **Пространства имён не называй как тип WPF/BCL** (`Keyboard`, `Timer`…): соседний код перестаёт видеть тип. Поэтому `Core.Countdown`, `Features.TimerHud`, `Features.KeyboardHud` при папках `Core/Timer`, `Features/Timer`, `Features/Keyboard`.
- Демо: `timer`, `timer-done`, `timer-expanded`, `shelf`, `shelf-drop`, `battery`, `battery-low`, `battery-critical`, `layout`, `layout-caps`, `privacy`.
- `IslandWindow`: повторное всплытие держит отступы 18/10, как первое.
- Тесты сборки идут последовательно: `[assembly: CollectionBehavior(DisableTestParallelization = true)]` в `tests/.../Extras/SequentialTests.cs`.

### T03 — Claude Code

- Сигнатуры контракта сохранены. Добавлено: `HookServer.CanShowPermission`, `HookServer.Port`, `HookServer.Stop`; `AgentHub.IsWorking`; `HooksConfigException` (русский текст); `HookEntry.CommandWindows` → поле `commandWindows` (для Codex).
- `AgentHooks` — partial: `Command(port, token, provider, maxSec)`, константы 320/330 s. Команда хука — с `--connect-timeout 1` (D02).
- `AgentsModule`: публичные статические `ConnectClaude`, `DisconnectClaude`, `Port`; partial `OnCommandLine` / `OnCreated` — точки для таска 04 (Codex).
- `HookServer`: ожидание PermissionRequest ограничено `ApprovalTimeoutSec + 3 s` вне Dispatcher; по пределу — 200 с пустым телом (терминал), остров показывает «ждёт в терминале».
- `Features.Agents.FullClick`: «Разрешить» срабатывает только на нажатие и отпускание на самой кнопке, нажатие не раньше 0.4 s после её появления. Всплытие раскрывает остров по нажатию, поэтому ответ из всплытия — второй клик на странице.
- Остров сам разрешений не даёт: только клик пользователя, иначе «терминал» (таймаут, отключение, скрытый остров).
- Демо: `agents`, `agents-compact`, `permission`, `permission-expanded`, `done`.
- «Остров виден» — эвристика (`IsVisible` + `Visual.Mode`): у `IslandWindow` нет публичного флага скрытия.


### T04 — Codex

- `AgentHooks.ForCodex(int port, string token)` → один `HookEntry`: `PermissionRequest`, matcher `*`, `command` + `commandWindows`, timeout 330.
- **Команда хука Codex на Windows:** Codex 0.160 запускает `commandWindows` через `powershell.exe -NoProfile -Command`, без оболочки сессии — через `%COMSPEC% /C "<cmd>"`. Поэтому `cmd.exe /d /c "curl … & exit /b 0"` (выход 0 в обеих). Вариант Claude `; exit 0` под cmd ломается (выход 7).
- `CodexRolloutParser.Parse(string line, string sessionId, DateTimeOffset now)` → `AgentEvent?`; `CodexRolloutParser.ReadMeta(string line)` → `CodexSessionMeta(Id, Cwd, IsSubagent)?`.
- `CodexRolloutWatcher(string codexHome, Action<AgentEvent> onEvent[, Func<DateTimeOffset> now])`: `IgnoreCwd`, `Start`, `Stop`, `Poll`; `onEvent` — на рабочем потоке. Файлы старше 15 мин не показываются.
- `CodexSessionJoin(AgentHub).ApplyFromFile(AgentEvent)` — склейка сессии из файла и из хука: по id, иначе по cwd (только при единственном кандидате).
- `AgentsModule.ConnectCodex / DisconnectCodex(FeatureContext)`, `CodexHooksPath(ctx)`, константа `CodexTrustHint` — подсказку о `/hooks` показывает таск 07, один раз.
- Переустановка хука, смена порта или позиции заставляют Codex снова спросить доверие.
- `AgentPermission(..., string? Cwd = null)`: `HookServer` передаёт cwd хука, `AgentHub` заполняет `s.Cwd ??= p.Cwd`.

### T07 — трей, настройки, автозапуск, первый запуск

- `AppSettings.ChatHotkeyCombo` (string, по умолчанию `"Ctrl+Alt+Space"`; допустимы id из `HotkeyChoices.All`; неизвестное значение читается как умолчание). `HotkeyChoices.All / Find / Order / Claim`, `ChatHotkeyState` в `ctx.Services` (D01).
- `AutostartService(string runKeyPath = RealRunKey)`: `IsEnabled()`, `Current()`, `Enable(exe)`, `Disable()`; статические `For(AppPaths)` (null в песочнице), `Apply(svc, want, exe)`, `CommandFor(exe)`. **`Enable` пишет только для exe с именем `DynamicIsland.exe`**, остальным отказывает с записью в лог.
- **`App.OnStartup` выходит сразу, если точка входа не `DynamicIsland`** (`Assembly.GetEntryAssembly()`); `App.StartupRan` — флаг для теста-сторожа. Причина: `new App()` ставит старт в очередь диспетчера, и любая прокачка диспетчера в тесте запускала полный старт внутри testhost (настоящие `Run`, `%APPDATA%`, `%LOCALAPPDATA%`).
- `FirstRun.Run(store, s, autostart, exe, cliExists)` → `FirstRunResult(Ran, ClaudeFound, CodexFound)` в `ctx.Services`; `OnboardingModule` (Order 200).
- `TrayIcon(openSettings, isHidden, setHidden, restart, exit)`: `OnSettings`, `OnToggleHidden`, `OnRestart`, `OnExit`, `Show`; `RestartCommand.Build(pid, exe, args)`.
- `AgentConnections(ctx, findCli)`: `ToggleClaude`, `ToggleCodex`, `Error`, `ShowCodexHint`, `CanTouchClaude`, `CanTouchCodex`, `Changed`; при смене `HookPort` переустанавливает хуки (сам `HookServer` перепривязывается только после перезапуска).
- `SettingsWindow(ctx, agents, monitors, isLight)`, `SettingsLauncher`; `ctx.ShowSettings` — настоящий.

### T08 — установка, README, шлифовка

- `install.ps1 -Destination -NoAutostart -NoShortcut -NoLaunch` (+ `-RunKeyPath`, `-ShortcutPath` для проверок); `uninstall.ps1 -Destination -Purge` (+ `-RunKeyPath`, `-ShortcutPath`, `-ClaudeSettings`, `-CodexHome`, `-DataDir`).
- `DemoScenarios.TourSteps / TourStep / ScenariosFor / TourTo / ResetForTour`; `--demo tour` — 18 шагов по 3 s.
- `IslandWindow.Alert(Color)` — вздрагивание и свечение самой формы (таймер). `IslandShapeGeometry.ShoulderX`; плечи полоски 8 DIP. `SlimScrollBar.Style(Color)` — тонкая полоса прокрутки в цвет темы.
- Замер: `--demo idle` 60 s ≈ 0.3 % одного ядра, 116 МБ; `--demo media` ≈ 1.6 % ядра, эквалайзер 21 кадр/с, 122 МБ.

### F1 — исправления по общему ревью

- `AgentHooks.Command(int port, string token, string provider, int maxSec, bool dropReply = false)`. Быстрые хуки Claude: `curl.exe -s -o NUL --connect-timeout 1 -m 2 --data-binary "@-" http://127.0.0.1:<port>/di-hook/claude/<token> ; exit 0` — ответ сервера до Claude не доходит. PermissionRequest и Codex отдают тело, как прежде. Старые хуки обновляются переподключением.
- `AgentHub`: второй PermissionRequest той же сессии ждёт в очереди и становится `Pending` после ответа на первый (новый `PermissionRaised`, новая задержка 0.4 s). Кнопки запоминают `RequestId` при создании. Конец сессии отправляет всю очередь в терминал.
- `App.GuardStartup(Action, Func<SingleInstance?>, Action<int>)`: сбой старта → `Log.Error`, мьютекс освобождён, `Shutdown(1)`.
- `uninstall.ps1`: до любого действия проверяет, что `-Destination` содержит `DynamicIsland.exe`, а `-DataDir` — `settings.json` острова; иначе «не папка программы» и код 1.
- `ShelfStore.IsGone(string)`; `PruneMissing` не проверяет UNC и сетевые диски, удаляет пункт, только если папка есть, а файла нет. Проверки и открытие — вне потока интерфейса. Значок «папка/файл» — по расширению.

### F2 — по слепой приёмке

- `UI.PrivacyDotsLayout`: `Reserve(mic, cam, mode)` (10 на точку + 6), `Widen`, `Content`, `Dots`, `Box`. Остров с точками шире на `2 × Reserve` в Compact/Peek/Expanded; в Idle/Hidden не расширяется. `IslandWindow.Visual.Size` включает расширение.
- `OnboardingFeature.PeekLifetime` = 8 s; карточка приветствия уступает любой `Primary`-активности и не всплывает, если активность уже есть. Предложение подключить — во вкладке развёрнутого вида и в настройках. В демо карточка остаётся `Sticky`.
