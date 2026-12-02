using Process = System.Diagnostics.Process;
using ProcessStartInfo = System.Diagnostics.ProcessStartInfo;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Island;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Agents;

/// <summary>
/// «Агенты»: Claude Code / Codex sessions from <see cref="AgentHub"/>. Compact — glyph, project, time, session count;
/// peeks — permission (sticky, orange rim, buttons), «Готово» (4 s), «Ждёт тебя» / «в терминале» notices;
/// page — the session list with permission buttons and «Открыть папку». UI thread only.
/// </summary>
public sealed class AgentsFeature : IIslandFeature
{
    const double MinPage = 128, MaxPage = 328, RowBase = 56, RowExtra = 36;
    static readonly TimeSpan ShortPeek = TimeSpan.FromSeconds(4);

    readonly FeatureContext _ctx;
    readonly AgentHub _hub;
    readonly DispatcherTimer _clock;
    readonly Dictionary<string, AgentState> _seen = new();
    readonly HashSet<string> _permissionPeeks = new();
    bool _running, _quiet;
    double _pageHeight = MinPage;

    /// <summary>Hub changed or a second passed: live elements re-read the hub.</summary>
    event Action? Updated;

    public AgentsFeature(FeatureContext ctx, AgentHub hub)
    {
        _ctx = ctx;
        _hub = hub;
        _clock = new DispatcherTimer(DispatcherPriority.Background, ctx.Ui) { Interval = TimeSpan.FromSeconds(1) };
        _clock.Tick += (_, _) => { _hub.Sweep(DateTimeOffset.Now); Updated?.Invoke(); };
    }

    public ActivityKind Kind => ActivityKind.Agents;
    public string Title => "Агенты";
    public string Glyph => "\uE99A";                 // Robot
    public bool HasExpandedPage => true;
    public double CompactContentWidth => 320;
    public double ExpandedPageHeight => _pageHeight;

    // ───────────────────────────── lifecycle ─────────────────────────────

    public void Start()
    {
        if (_running) return;
        _running = true;
        _hub.Changed += OnChanged;
        _hub.Completed += OnCompleted;
        _hub.PermissionRaised += OnPermission;
        OnChanged();
        foreach (var s in _hub.Sessions)
            if (s.Pending is { } p) OnPermission(p);
    }

    public void Stop()
    {
        if (!_running) return;
        _running = false;
        _hub.Changed -= OnChanged;
        _hub.Completed -= OnCompleted;
        _hub.PermissionRaised -= OnPermission;
        _clock.Stop();
        foreach (var key in _permissionPeeks) _ctx.Hub.DismissPeek(key);
        _permissionPeeks.Clear();
        // nobody can answer them in the island now; answering one shows the session's next queued request — loop until none
        while (_hub.Sessions.Select(s => s.Pending).OfType<AgentPermission>().FirstOrDefault() is { } p)
            _hub.Resolve(p.RequestId, PermissionDecision.Terminal);
        _ctx.Hub.SetPresence(Kind, 0);
    }

    void OnChanged()
    {
        _ctx.Hub.SetPresence(Kind, _hub.PresencePriority);
        var sessions = _hub.Sessions;

        var seen = new Dictionary<string, AgentState>();
        foreach (var s in sessions)
        {
            var key = Key(s);
            seen[key] = s.State;
            bool known = _seen.TryGetValue(key, out var was);
            if (_quiet || (known && was == s.State)) continue;
            if (s.State == AgentState.WaitingInput)
                Notice(s, "input", $"Ждёт тебя · {s.ProjectName}", s.Action == "Прервано" ? "Ход прерван" : $"{Name(s.Provider)} ждёт ответа", warning: false);
            else if (s.State == AgentState.WaitingPermission && s.Pending == null && was != AgentState.WaitingPermission)
                Notice(s, "terminal", $"Нужно разрешение · {s.ProjectName}", "Ответьте в терминале" + (s.Action != null ? ": " + s.Action : ""), warning: true);
        }
        _seen.Clear();
        foreach (var (k, v) in seen) _seen[k] = v;

        foreach (var key in _permissionPeeks.ToList())
            if (!sessions.Any(s => s.Pending != null && PermissionKey(s.Pending) == key))
            {
                _permissionPeeks.Remove(key);
                _ctx.Hub.DismissPeek(key);
            }

        double height = PageHeight(sessions);
        if (Math.Abs(height - _pageHeight) > 0.5)
        {
            _pageHeight = height;
            _ctx.Island?.RequestLayout();
        }
        _clock.IsEnabled = _running && sessions.Count > 0;
        Updated?.Invoke();
    }

    void OnCompleted(AgentSession s)
    {
        if (_quiet) return;
        _ctx.Hub.RequestPeek(new PeekRequest(Kind, "agents-done:" + Key(s), ShortPeek, false, Priorities.AgentDone, s));
    }

    void OnPermission(AgentPermission p)
    {
        var key = PermissionKey(p);
        if (_permissionPeeks.Add(key))
            _ctx.Hub.RequestPeek(new PeekRequest(Kind, key, TimeSpan.Zero, true, Priorities.AgentPermission, p));
    }

    void Notice(AgentSession s, string what, string title, string subtitle, bool warning) =>
        _ctx.Hub.RequestPeek(new PeekRequest(Kind, $"agents-{what}:{Key(s)}", ShortPeek, false,
            warning ? Priorities.AgentPermission : Priorities.AgentDone, new NoticeInfo(s, title, subtitle, warning)));

    sealed record NoticeInfo(AgentSession Session, string Title, string Subtitle, bool Warning);

    static string Key(AgentSession s) => s.Provider + ":" + s.Id;
    static string PermissionKey(AgentPermission p) => "agents-perm:" + p.RequestId;
    static string Name(AgentProvider p) => p == AgentProvider.Codex ? "Codex" : "Claude";

    static bool HasMessage(AgentSession s) => s.State is AgentState.Done or AgentState.Error && !string.IsNullOrWhiteSpace(s.LastMessage);

    static double PageHeight(IReadOnlyList<AgentSession> sessions) =>
        sessions.Count == 0 ? MinPage
        : Math.Clamp(sessions.Sum(s => RowBase + (HasMessage(s) ? RowExtra : 0) + (s.Pending != null ? RowExtra : 0)), MinPage, MaxPage);

    // ───────────────────────────── compact & bubble ─────────────────────────────

    AgentSession? Primary => _hub.Sessions.FirstOrDefault();

    public FrameworkElement CreateCompactLeft()
    {
        var glyph = new AgentGlyph(16);
        var name = Text("CompactText");
        name.Margin = new Thickness(8, 0, 0, 0);
        name.MaxWidth = 170;
        var row = AgentViews.Row(glyph, name);
        Live(row, () =>
        {
            if (Primary is not { } s) return;
            glyph.Set(s.Provider, AgentHub.IsWorking(s.State));
            name.Text = s.ProjectName;
        });
        return row;
    }

    public FrameworkElement CreateCompactRight()
    {
        var countText = Text("CaptionText");
        countText.Foreground = Brush("TextPrimaryBrush");
        countText.FontWeight = FontWeights.SemiBold;
        countText.HorizontalAlignment = HorizontalAlignment.Center;
        var count = new Border
        {
            Height = 18, MinWidth = 18, CornerRadius = new CornerRadius(9), Padding = new Thickness(5, 0, 5, 0),
            Margin = new Thickness(0, 0, 8, 0), Background = Brush("ButtonFillBrush"), Child = countText,
        };
        var label = Text("TabularText");
        var check = AgentViews.CheckMark(17, draw: false);
        var row = AgentViews.Row(count, label, check);
        Live(row, () =>
        {
            int n = _hub.Sessions.Count;
            count.Visibility = n > 1 ? Visibility.Visible : Visibility.Collapsed;
            countText.Text = n.ToString();
            var s = Primary;
            check.Visibility = s?.State == AgentState.Done ? Visibility.Visible : Visibility.Collapsed;
            (label.Text, label.Foreground) = s?.State switch
            {
                AgentState.Thinking or AgentState.RunningTool => (Elapsed(s), Brush("TextSecondaryBrush")),
                AgentState.WaitingPermission => (s.Pending != null ? "Разрешение" : "В терминале", Brush("OrangeBrush")),
                AgentState.WaitingInput => ("Ждёт тебя", Brush("TextSecondaryBrush")),
                AgentState.Error => ("Ошибка", Brush("RedBrush")),
                _ => ("", Brush("TextSecondaryBrush")),
            };
            label.Visibility = label.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        });
        return row;
    }

    public FrameworkElement CreateBubbleIcon()
    {
        var glyph = new AgentGlyph(18);
        Live(glyph, () => { if (Primary is { } s) glyph.Set(s.Provider, AgentHub.IsWorking(s.State)); else glyph.Set(AgentProvider.Claude, false); });
        return glyph;
    }

    // ───────────────────────────── peeks ─────────────────────────────

    public FrameworkElement CreatePeek(PeekRequest request) => request.Payload switch
    {
        AgentPermission p => PermissionPeek(p),
        AgentSession s => DonePeek(s),
        NoticeInfo n => NoticePeek(n),
        _ => new Border(),
    };

    FrameworkElement PermissionPeek(AgentPermission p)
    {
        var session = _hub.Sessions.FirstOrDefault(s => s.Provider == p.Provider && s.Id == p.SessionId);
        var glyph = new AgentGlyph(16);
        glyph.Set(p.Provider, false);
        var title = Text("PeekTitleText", string.IsNullOrEmpty(p.Action) ? "Нужно разрешение" : p.Action);
        title.Margin = new Thickness(8, 0, 8, 0);
        var project = Text("PeekSubtitleText", session?.ProjectName ?? Name(p.Provider));
        var top = new Grid { Height = 22 };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(glyph);
        Grid.SetColumn(title, 1);
        top.Children.Add(title);
        Grid.SetColumn(project, 2);
        top.Children.Add(project);

        var buttons = PermissionButtons(p.RequestId);
        buttons.VerticalAlignment = VerticalAlignment.Bottom;
        var body = new Grid { Margin = new Thickness(18, 8, 18, 14), Children = { top, buttons } };   // top clears the 7 DIP rim band
        top.VerticalAlignment = VerticalAlignment.Top;

        // the peek's padding is 18,10 — reach the shape's edges for the rim
        return new Grid { Margin = new Thickness(-18, -10, -18, -10), Children = { AgentViews.PulseRim(IslandLayout.Peek.BottomRadius), body } };
    }

    /// <summary>Buttons bound to one request: a click answers exactly the request that was on screen, never a later one.</summary>
    StackPanel PermissionButtons(string requestId)
    {
        void Answer(PermissionDecision d) => _hub.Resolve(requestId, d);
        return new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Children =
            {
                AgentViews.Pill("Разрешить", Brush("OrangeBrush"), Brushes.Black, () => Answer(PermissionDecision.Allow)),
                AgentViews.Pill("Отклонить", Brush("ButtonFillBrush"), Brush("TextPrimaryBrush"), () => Answer(PermissionDecision.Deny)),
                AgentViews.Pill("В терминале", Brush("ButtonFillBrush"), Brush("TextPrimaryBrush"), () => Answer(PermissionDecision.Terminal)),
            },
        };
    }

    FrameworkElement DonePeek(AgentSession s) => PeekLayout(
        AgentViews.Circle(44, Color.FromRgb(0x30, 0xD1, 0x58), AgentViews.CheckMark(24, draw: true)),
        $"Готово · {s.ProjectName}", FirstLine(s.LastMessage) ?? $"{Name(s.Provider)} закончил", null);

    FrameworkElement NoticePeek(NoticeInfo n)
    {
        var glyph = new AgentGlyph(20);
        glyph.Set(n.Session.Provider, false);
        var tint = n.Warning ? Color.FromRgb(0xFF, 0x9F, 0x0A) : Color.FromRgb(0x76, 0x76, 0x80);
        return PeekLayout(AgentViews.Circle(44, tint, glyph), n.Title, n.Subtitle, n.Warning ? Brush("OrangeBrush") : null);
    }

    static FrameworkElement PeekLayout(FrameworkElement icon, string title, string subtitle, Brush? subtitleBrush)
    {
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(12, 0, 0, 0) };
        texts.Children.Add(Text("PeekTitleText", title));
        var sub = Text("PeekSubtitleText", subtitle);
        if (subtitleBrush != null) sub.Foreground = subtitleBrush;
        texts.Children.Add(sub);
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        icon.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(icon);
        Grid.SetColumn(texts, 1);
        grid.Children.Add(texts);
        return grid;
    }

    // ───────────────────────────── page ─────────────────────────────

    public FrameworkElement? CreateExpandedPage()
    {
        var page = new Page(this);
        Live(page.Root, page.Update);
        return page.Root;
    }

    /// <summary>Rows are kept per session and updated in place, so a click is never lost to a rebuild.</summary>
    sealed class Page
    {
        readonly AgentsFeature _f;
        readonly StackPanel _list = new();
        readonly ScrollViewer _scroll;
        readonly StackPanel _empty;
        readonly TextBlock _emptyHint;
        readonly Border _emptyButton;
        readonly Dictionary<string, SessionRow> _rows = new();
        List<SessionRow> _order = new();

        public Grid Root { get; } = new();

        public Page(AgentsFeature f)
        {
            _f = f;
            _scroll = new ScrollViewer
            {
                Content = _list, VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false,
            };
            var glyph = new AgentGlyph(28);
            glyph.Set(AgentProvider.Claude, false);
            glyph.Margin = new Thickness(0, 0, 0, 10);
            _emptyHint = Text("CaptionText");
            _emptyHint.HorizontalAlignment = HorizontalAlignment.Center;
            _emptyButton = AgentViews.Pill("Открыть настройки", Brush("ButtonFillBrush"), Brush("TextPrimaryBrush"), () => f._ctx.ShowSettings());
            _emptyButton.Margin = new Thickness(0, 12, 0, 0);
            _emptyButton.HorizontalAlignment = HorizontalAlignment.Center;
            var title = Text("BodyText", "Сессий нет");
            title.FontWeight = FontWeights.SemiBold;
            title.HorizontalAlignment = HorizontalAlignment.Center;
            _empty = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { glyph, title, _emptyHint, _emptyButton } };
            Root.Children.Add(_scroll);
            Root.Children.Add(_empty);
        }

        public void Update()
        {
            Root.Height = _f._pageHeight;
            var sessions = _f._hub.Sessions;
            bool empty = sessions.Count == 0;
            _empty.Visibility = empty ? Visibility.Visible : Visibility.Collapsed;
            _scroll.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
            bool connected = _f._ctx.Settings().ClaudeConnected;
            _emptyHint.Text = connected ? "Запустите Claude Code или Codex — сессии появятся здесь" : "Codex виден сам, Claude Code подключается в настройках";
            _emptyButton.Visibility = connected ? Visibility.Collapsed : Visibility.Visible;

            var order = new List<SessionRow>();
            foreach (var s in sessions)
            {
                var key = Key(s);
                if (!_rows.TryGetValue(key, out var row)) _rows[key] = row = new SessionRow(_f);
                row.Update(s, first: order.Count == 0);
                order.Add(row);
            }
            foreach (var key in _rows.Keys.Where(k => !sessions.Any(s => Key(s) == k)).ToList()) _rows.Remove(key);
            if (!order.SequenceEqual(_order))
            {
                _list.Children.Clear();
                foreach (var r in order) _list.Children.Add(r.Root);
                _order = order;
            }
        }
    }

    sealed class SessionRow
    {
        readonly AgentGlyph _glyph = new(18);
        readonly TextBlock _project = Text("BodyText"), _status = Text("CaptionText"), _time = Text("TabularText"), _message = Text("CaptionText");
        readonly FrameworkElement _check = AgentViews.CheckMark(16, draw: false);
        readonly IconButton _folder = new() { Icon = IslandIcons.GeometryFor(IslandIcons.Folder, 15), Width = 28, Height = 28, FontSize = 15, Margin = new Thickness(8, 0, 0, 0), ToolTip = "Открыть папку" };
        readonly AgentsFeature _f;
        readonly Border _buttons = new() { Margin = new Thickness(30, 8, 0, 0), Height = 28 };
        AgentSession? _session;
        string? _folderFor, _buttonsFor;

        public Border Root { get; }

        public SessionRow(AgentsFeature f)
        {
            _project.FontSize = 14;
            _project.FontWeight = FontWeights.SemiBold;
            _status.FontSize = 12;
            _time.FontSize = 12;
            _time.FontWeight = FontWeights.Normal;
            _time.Foreground = Brush("TextSecondaryBrush");
            _message.FontSize = 12;
            _message.TextWrapping = TextWrapping.Wrap;
            _message.LineHeight = 16;
            _message.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
            _message.MaxHeight = 32;
            _message.Margin = new Thickness(30, 2, 0, 2);
            _folder.Click += (_, _) => OpenFolder(_session?.Cwd);
            _f = f;

            var main = new Grid { Height = 40 };
            main.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) });
            main.ColumnDefinitions.Add(new ColumnDefinition());
            main.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            _glyph.HorizontalAlignment = HorizontalAlignment.Left;
            main.Children.Add(_glyph);
            var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { _project, _status } };
            Grid.SetColumn(texts, 1);
            main.Children.Add(texts);
            var right = AgentViews.Row(_time, _check, _folder);
            _check.Margin = new Thickness(6, 0, 0, 0);
            Grid.SetColumn(right, 2);
            main.Children.Add(right);

            Root = new Border
            {
                Padding = new Thickness(0, 8, 0, 8), BorderBrush = Brush("SeparatorBrush"),
                Child = new StackPanel { Children = { main, _message, _buttons } },
            };
        }

        public void Update(AgentSession s, bool first)
        {
            _session = s;
            Root.BorderThickness = new Thickness(0, first ? 0 : 1, 0, 0);
            bool working = AgentHub.IsWorking(s.State);
            _glyph.Set(s.Provider, working);
            _project.Text = s.ProjectName;
            (_status.Text, _status.Foreground) = s.State switch
            {
                AgentState.Thinking => (s.Action ?? "Думает…", Brush("TextSecondaryBrush")),
                AgentState.RunningTool => (s.Action ?? "Работает", Brush("TextSecondaryBrush")),
                AgentState.WaitingPermission when s.Pending != null => ("Просит: " + s.Pending.Action, Brush("OrangeBrush")),
                AgentState.WaitingPermission => ("Ждёт ответа в терминале", Brush("OrangeBrush")),
                AgentState.WaitingInput => (s.Action == "Прервано" ? "Прервано · ждёт тебя" : "Ждёт тебя", Brush("TextSecondaryBrush")),
                AgentState.Done => ("Готово", Brush("GreenBrush")),
                AgentState.Error => ("Ошибка", Brush("RedBrush")),
                _ => ("Запущен", Brush("TextSecondaryBrush")),
            };
            _time.Text = working ? Elapsed(s) : "";
            _time.Visibility = working ? Visibility.Visible : Visibility.Collapsed;
            _check.Visibility = s.State == AgentState.Done ? Visibility.Visible : Visibility.Collapsed;
            _message.Text = HasMessage(s) ? OneLine(s.LastMessage!) : "";
            _message.Visibility = HasMessage(s) ? Visibility.Visible : Visibility.Collapsed;
            if (s.Pending?.RequestId != _buttonsFor)
            {
                // new buttons per request: they answer only it, and appearing restarts FullClick's 0.4 s
                _buttonsFor = s.Pending?.RequestId;
                _buttons.Child = _buttonsFor is { } id ? _f.PermissionButtons(id) : null;
            }
            _buttons.Visibility = s.Pending != null ? Visibility.Visible : Visibility.Collapsed;
            if (_folderFor != s.Cwd)
            {
                _folderFor = s.Cwd;
                _folder.IsEnabled = !string.IsNullOrEmpty(s.Cwd) && Directory.Exists(s.Cwd);
            }
        }
    }

    static void OpenFolder(string? cwd)
    {
        if (string.IsNullOrEmpty(cwd) || !Directory.Exists(cwd)) return;
        try
        {
            var dir = Path.GetFullPath(cwd).TrimEnd('\\');
            if (dir.EndsWith(':')) dir += "\\";
            Process.Start(new ProcessStartInfo("explorer.exe") { ArgumentList = { dir }, UseShellExecute = false });
        }
        catch (Exception ex) { Log.Error(ex, "open session folder"); }
    }

    // ───────────────────────────── demo ─────────────────────────────

    public void ApplyDemo(string scenario)
    {
        if (scenario is not ("agents" or "agents-compact" or "permission" or "permission-expanded" or "done")) return;
        Start();
        var now = DateTimeOffset.Now;
        void E(string id, AgentEventKind kind, double secondsAgo, string? cwd = null, string? action = null, string? message = null) =>
            _hub.Apply(new AgentEvent(AgentProvider.Claude, id, kind, now.AddSeconds(-secondsAgo), cwd, Action: action, Message: message));
        const string island = "demo-island", landing = "demo-landing", api = "demo-api";
        const string landingAnswer = "Готово: все 34 теста прошли, сборка зелёная. Обновил README, поправил отступы в шапке лендинга и добавил тёмную тему.";

        _quiet = true;
        E(island, AgentEventKind.PromptSubmitted, 134, @"C:\Projects\dynamic-island");
        E(island, AgentEventKind.ToolStarted, 3, action: "Правит IslandWindow.cs");
        if (scenario is "agents" or "agents-compact")
        {
            E(landing, AgentEventKind.PromptSubmitted, 300, @"C:\Projects\landing");
            E(landing, AgentEventKind.Stopped, 58, message: landingAnswer);
            E(api, AgentEventKind.PromptSubmitted, 400, @"C:\Projects\api");
            E(api, AgentEventKind.WaitingInput, 100);
        }
        _quiet = false;

        switch (scenario)
        {
            case "agents":
                _ctx.Island?.ExpandTo(Kind);
                _ctx.Island?.SetPinned(true);
                break;
            case "permission" or "permission-expanded":
                if (scenario == "permission-expanded") { _ctx.Island?.ExpandTo(Kind); _ctx.Island?.SetPinned(true); }
                _ = _hub.RequestPermissionAsync(new AgentPermission("demo", AgentProvider.Claude, island, "Bash", "Запускает npm test", now),
                                                TimeSpan.FromHours(1), CancellationToken.None);
                break;
            case "done":
                E(landing, AgentEventKind.PromptSubmitted, 90, @"C:\Projects\landing");
                E(landing, AgentEventKind.Stopped, 0, message: landingAnswer);
                break;
        }
    }

    // ───────────────────────────── helpers ─────────────────────────────

    void Live(FrameworkElement element, Action update)
    {
        Action run = () =>
        {
            try { update(); }
            catch (Exception ex) { Log.Error(ex, "agents view"); }
        };
        element.Loaded += (_, _) => { Updated -= run; Updated += run; run(); };
        element.Unloaded += (_, _) => Updated -= run;
        run();
    }

    static string Elapsed(AgentSession s)
    {
        var t = DateTimeOffset.Now - s.TurnStartedAt;
        if (t < TimeSpan.Zero) t = TimeSpan.Zero;
        return t.TotalHours >= 1 ? $"{(int)t.TotalHours}:{t.Minutes:00}:{t.Seconds:00}" : $"{(int)t.TotalMinutes}:{t.Seconds:00}";
    }

    static string? FirstLine(string? text)
    {
        var line = text?.Split('\n').Select(l => l.Trim().TrimStart('#', '*', '>', '-', ' ')).FirstOrDefault(l => l.Length > 0);
        return string.IsNullOrEmpty(line) ? null : line;
    }

    static string OneLine(string text) => string.Join(' ', text.Split((char[])['\n', '\r', '\t'], StringSplitOptions.RemoveEmptyEntries).Select(l => l.Trim()));

    internal static Brush Brush(string key) => (Brush)Application.Current.FindResource(key);
    internal static FontFamily Font(string key) => (FontFamily)Application.Current.FindResource(key);

    internal static TextBlock Text(string style, string text = "") => new() { Style = (Style)Application.Current.FindResource(style), Text = text };
}
