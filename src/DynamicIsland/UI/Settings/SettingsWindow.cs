using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shapes;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;
using DynamicIsland.UI.Controls;
using Microsoft.Win32;

namespace DynamicIsland.UI.Settings;

/// <summary>
/// «Настройки» in the manner of macOS System Settings: grouped section cards, iOS switches, light/dark after Windows
/// (<c>AppsUseLightTheme</c>). Every control saves through <c>SettingsStore</c> at once; nothing needs a restart.
/// UI thread only. Built in code so the theme can be swapped by rebuilding.
/// </summary>
public sealed class SettingsWindow : Window
{
    static readonly (int sec, string label)[] Timeouts = [(15, "15 с"), (30, "30 с"), (60, "1 мин"), (120, "2 мин"), (300, "5 мин")];

    readonly FeatureContext _ctx;
    readonly AgentConnections _agents;
    readonly ChatHotkeyState _hotkey;
    readonly Func<IReadOnlyList<MonitorInfo>> _monitors;
    readonly Func<bool> _isLight;
    readonly ScrollViewer _scroll = new() { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    bool _light;
    SettingsPalette _p = SettingsPalette.Light;
    bool _rebuildQueued;

    public SettingsWindow(FeatureContext ctx, AgentConnections agents, Func<IReadOnlyList<MonitorInfo>> monitors, Func<bool> isLight)
    {
        _ctx = ctx; _agents = agents; _monitors = monitors; _isLight = isLight;
        _hotkey = ctx.Services.Get(() => new ChatHotkeyState());
        Title = "Dynamic Island — Настройки";
        Width = 520; Height = 720; MinWidth = 440; MinHeight = 420;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        UseLayoutRounding = true;
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
        FontFamily = (FontFamily)Application.Current.FindResource("TextFont");
        Content = _scroll;
        Rebuild();

        Action queue = QueueRebuild;
        agents.Changed += queue;
        _hotkey.Changed += queue;
        UserPreferenceChangedEventHandler pref = (_, e) => { if (e.Category == UserPreferenceCategory.General) Dispatcher.BeginInvoke(ThemeMaybeChanged); };
        SystemEvents.UserPreferenceChanged += pref;
        Closed += (_, _) =>
        {
            agents.Changed -= queue;
            _hotkey.Changed -= queue;
            SystemEvents.UserPreferenceChanged -= pref;
        };
        SourceInitialized += (_, _) => ApplyTitleBarTheme();
    }

    /// <summary>Re-reads Windows' theme; rebuilds only when it changed.</summary>
    public void ThemeMaybeChanged()
    {
        if (_isLight() != _light) Rebuild();
    }

    void QueueRebuild()
    {
        if (_rebuildQueued) return;
        _rebuildQueued = true;
        Dispatcher.BeginInvoke(() => { _rebuildQueued = false; Rebuild(); });
    }

    void Apply(Action<AppSettings> change)
    {
        var s = _ctx.Settings();
        change(s);
        _ctx.Store.Save(s);
    }

    // ───────────────────────────── content ─────────────────────────────

    void Rebuild()
    {
        _light = _isLight();
        _p = SettingsPalette.For(_light);
        Background = Brush(_p.Window);
        Foreground = Brush(_p.Text);
        _scroll.Resources[typeof(ScrollBar)] = SlimScrollBar.Style(_p.TextSecondary);
        double offset = _scroll.VerticalOffset;
        var s = _ctx.Settings();
        var root = new StackPanel { Margin = new Thickness(20, 16, 20, 24) };

        root.Children.Add(new TextBlock
        {
            Text = "Настройки", FontSize = 26, FontWeight = FontWeights.SemiBold, Margin = new Thickness(4, 0, 0, 14),
            FontFamily = (FontFamily)Application.Current.FindResource("DisplayFont"), Foreground = Brush(_p.Text),
        });

        root.Children.Add(Section("Основные",
            Row("Запускать вместе с Windows", Toggle(s.Autostart, v => Apply(x => x.Autostart = v))),
            Row("Монитор", MonitorPicker(s)),
            Row("Прятать в полноэкранных приложениях", Toggle(s.HideInFullscreen, v => Apply(x => x.HideInFullscreen = v)),
                "Игры, видео и презентации"),
            Row("Не закрывать вкладки браузера", Toggle(s.TuckOverWindows, v => Apply(x => x.TuckOverWindows = v)),
                "У развёрнутого окна остров сжимается в полоску"),
            Row("Вид в простое", Segments(["Капсула", "Полоска", "Скрыт"], (int)s.IdleStyle, i => Apply(x => x.IdleStyle = (IdleStyle)i), 210))));

        var f = s.Features;
        root.Children.Add(Section("Активности",
            Row("Музыка", Toggle(f.Media, v => Apply(x => x.Features.Media = v))),
            Row("ИИ-агенты", Toggle(f.Agents, v => Apply(x => x.Features.Agents = v)), "Claude Code и Codex"),
            Row("Чат", Toggle(f.Chat, v => Apply(x => x.Features.Chat = v))),
            Row("Таймер", Toggle(f.Timer, v => Apply(x => x.Features.Timer = v))),
            Row("Полка", Toggle(f.Shelf, v => Apply(x => x.Features.Shelf = v))),
            Row("Громкость", Toggle(f.VolumeHud, v => Apply(x => x.Features.VolumeHud = v))),
            Row("Батарея", Toggle(f.Battery, v => Apply(x => x.Features.Battery = v))),
            Row("Раскладка и Caps Lock", Toggle(f.Keyboard, v => Apply(x => x.Features.Keyboard = v))),
            Row("Микрофон и камера", Toggle(f.Privacy, v => Apply(x => x.Features.Privacy = v))),
            Row("Загрузки", Toggle(f.Downloads, v => Apply(x => x.Features.Downloads = v)), "Готовый файл в папке «Загрузки»")));

        root.Children.Add(Section("ИИ-агенты", AgentRows(s)));

        root.Children.Add(Section("Горячая клавиша",
            Row("Открывать чат сочетанием", Toggle(s.ChatHotkey, v => Apply(x => x.ChatHotkey = v))),
            Row("Сочетание", HotkeyPicker(s), HotkeyStatus(s))));

        _scroll.Content = root;
        _scroll.ScrollToVerticalOffset(offset);
        ApplyTitleBarTheme();
    }

    UIElement[] AgentRows(AppSettings s)
    {
        var rows = new List<UIElement>
        {
            Row("Claude Code", AgentButton(_agents.CanTouchClaude, _agents.ClaudeConnected, _agents.ToggleClaude),
                AgentStatus(_agents.ClaudeFound, _agents.ClaudeConnected, _agents.CanTouchClaude)),
            Row("Codex", AgentButton(_agents.CanTouchCodex, _agents.CodexConnected, _agents.ToggleCodex),
                AgentStatus(_agents.CodexFound, _agents.CodexConnected, _agents.CanTouchCodex) + " · только ответы на разрешения"),
        };
        if (_agents.Error is { } error) rows.Add(Note(error, _p.Danger));
        if (_agents.ShowCodexHint) rows.Add(Note(Features.Agents.AgentsModule.CodexTrustHint, _p.TextSecondary));
        rows.Add(Row("Отвечать на разрешения в острове", Toggle(s.ApprovalsInIsland, v => Apply(x => x.ApprovalsInIsland = v)),
            "Кнопки «Разрешить» и «Отклонить» в острове"));
        rows.Add(Row("Время на ответ", TimeoutPicker(s), "Потом вопрос уйдёт в терминал"));
        rows.Add(Row("Чат по умолчанию", Segments(["Claude", "Codex"], (int)s.DefaultChatProvider, i => Apply(x => x.DefaultChatProvider = (ChatProvider)i), 170)));
        return rows.ToArray();
    }

    static string AgentStatus(bool found, bool connected, bool canTouch) =>
        !canTouch ? "Недоступно в тестовом запуске"
        : connected ? (found ? "Подключено" : "Подключено · программа не найдена")
        : found ? "Найден, не подключён" : "Не найден";

    string HotkeyStatus(AppSettings s)
    {
        if (!s.ChatHotkey) return "Выключено";
        if (_hotkey.Active is { } a)
            return "Сейчас активно: " + a.Id + (a.Id != HotkeyChoices.Find(s.ChatHotkeyCombo).Id ? " (выбранное занято другой программой)" : "");
        if (!s.Features.Chat) return "Чат выключен в «Активностях»";
        return _hotkey.Busy.Count >= HotkeyChoices.All.Count ? "Все сочетания заняты другими программами" : "Пока не назначено";
    }

    // ───────────────────────────── building blocks ─────────────────────────────

    static SolidColorBrush Brush(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }

    FrameworkElement Section(string title, params UIElement[] rows)
    {
        var card = new StackPanel();
        for (int i = 0; i < rows.Length; i++)
        {
            if (i > 0) card.Children.Add(new Border { Height = 1, Background = Brush(_p.Separator), Margin = new Thickness(16, 0, 0, 0) });
            card.Children.Add(rows[i]);
        }
        return new StackPanel
        {
            Margin = new Thickness(0, 0, 0, 22),
            Children =
            {
                new TextBlock { Text = title, FontSize = 13, FontWeight = FontWeights.SemiBold, Foreground = Brush(_p.TextSecondary), Margin = new Thickness(16, 0, 0, 6) },
                new Border { CornerRadius = new CornerRadius(10), Background = Brush(_p.Card), Child = card, SnapsToDevicePixels = true },
            },
        };
    }

    FrameworkElement Row(string label, FrameworkElement control, string? sub = null)
    {
        var grid = new Grid { MinHeight = 44, Margin = new Thickness(16, 0, 16, 0) };
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 8, 12, 8) };
        texts.Children.Add(new TextBlock { Text = label, FontSize = 14, Foreground = Brush(_p.Text), TextWrapping = TextWrapping.Wrap });
        if (sub != null)
            texts.Children.Add(new TextBlock { Text = sub, FontSize = 12, Foreground = Brush(_p.TextSecondary), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 1, 0, 0) });
        grid.Children.Add(texts);
        control.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(control, 1);
        grid.Children.Add(control);
        return grid;
    }

    FrameworkElement Note(string text, Color color) => new TextBlock
    {
        Text = text, FontSize = 12.5, Foreground = Brush(color), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(16, 8, 16, 10),
    };

    static ToggleSwitch Toggle(bool on, Action<bool> changed)
    {
        var t = new ToggleSwitch { IsChecked = on };
        t.Checked += (_, _) => changed(true);
        t.Unchecked += (_, _) => changed(false);
        return t;
    }

    FrameworkElement Segments(string[] items, int selected, Action<int> changed, double width)
    {
        var seg = new SegmentedControl
        {
            Width = width, Items = items, SelectedIndex = selected, Foreground = Brush(_p.Text),
            Background = Brush(_p.ControlFill), ThumbBrush = Brush(_p.Thumb), FontSize = 12.5,
        };
        // UserControl paints a square Background behind the rounded root: clip to the pill.
        seg.SizeChanged += (_, e) => seg.Clip = new RectangleGeometry(new Rect(0, 0, e.NewSize.Width, e.NewSize.Height), 9, 9);
        seg.SelectionChanged += changed;
        return seg;
    }

    FrameworkElement AgentButton(bool canTouch, bool connected, Action toggle)
    {
        var b = PillButton(connected ? "Отключить" : "Подключить", connected ? _p.Danger : _p.Accent, toggle);
        b.IsEnabled = canTouch;
        b.Opacity = canTouch ? 1 : 0.4;
        return b;
    }

    Border PillButton(string text, Color textColor, Action click)
    {
        var label = new TextBlock { Text = text, FontSize = 13, FontWeight = FontWeights.SemiBold, Foreground = Brush(textColor), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var pill = new Border
        {
            Height = 28, MinWidth = 96, Padding = new Thickness(14, 0, 14, 0), CornerRadius = new CornerRadius(14),
            Background = Brush(_p.ControlFill), Child = label, Cursor = Cursors.Hand,
        };
        pill.MouseLeftButtonUp += (_, e) => { if (pill.IsEnabled) click(); e.Handled = true; };
        _ = new PressScale(pill);
        return pill;
    }

    // Pickers: value + chevron, a themed popup list with a check mark (macOS pop-up button).

    FrameworkElement Picker(IReadOnlyList<(string label, bool dim)> items, int selected, Action<int> chosen, double minWidth = 150)
    {
        var value = new TextBlock { Text = items[Math.Clamp(selected, 0, items.Count - 1)].label, FontSize = 14, Foreground = Brush(_p.TextSecondary), VerticalAlignment = VerticalAlignment.Center };
        var chevron = new TextBlock
        {
            Text = "", FontSize = 11, Foreground = Brush(_p.TextSecondary), Margin = new Thickness(8, 1, 0, 0), VerticalAlignment = VerticalAlignment.Center,
            FontFamily = (FontFamily)Application.Current.FindResource("IconFont"),
        };
        var face = new Border
        {
            MinWidth = minWidth, Height = 28, Padding = new Thickness(12, 0, 10, 0), CornerRadius = new CornerRadius(8),
            Background = Brush(_p.ControlFill), Cursor = Cursors.Hand,
            Child = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Children = { value, chevron } },
        };
        var list = new StackPanel { Margin = new Thickness(4) };
        var popup = new Popup
        {
            PlacementTarget = face, Placement = PlacementMode.Bottom, StaysOpen = false, AllowsTransparency = true, PopupAnimation = PopupAnimation.Fade,
            Child = new Border
            {
                Margin = new Thickness(10), CornerRadius = new CornerRadius(10), Background = Brush(_p.Card), MinWidth = minWidth,
                BorderBrush = Brush(_p.Separator), BorderThickness = new Thickness(1), Child = list,
                Effect = new DropShadowEffect { BlurRadius = 18, ShadowDepth = 4, Direction = 270, Opacity = 0.3 },
            },
        };
        for (int i = 0; i < items.Count; i++)
        {
            int index = i;
            var check = new TextBlock
            {
                Text = i == selected ? "" : "", Width = 18, FontSize = 11, Foreground = Brush(_p.Accent), VerticalAlignment = VerticalAlignment.Center,
                FontFamily = (FontFamily)Application.Current.FindResource("IconFont"),
            };
            var text = new TextBlock { Text = items[i].label, FontSize = 14, Foreground = Brush(items[i].dim ? _p.TextSecondary : _p.Text), VerticalAlignment = VerticalAlignment.Center };
            var item = new Border
            {
                Height = 30, Padding = new Thickness(8, 0, 14, 0), CornerRadius = new CornerRadius(6), Background = Brushes.Transparent, Cursor = Cursors.Hand,
                Child = new StackPanel { Orientation = Orientation.Horizontal, Children = { check, text } },
            };
            item.MouseEnter += (_, _) => item.Background = Brush(_p.ControlFill);
            item.MouseLeave += (_, _) => item.Background = Brushes.Transparent;
            item.MouseLeftButtonUp += (_, _) => { popup.IsOpen = false; chosen(index); };
            list.Children.Add(item);
        }
        face.MouseLeftButtonUp += (_, _) => popup.IsOpen = !popup.IsOpen;
        return new Grid { Children = { face, popup } };
    }

    FrameworkElement MonitorPicker(AppSettings s)
    {
        IReadOnlyList<MonitorInfo> all;
        try { all = _monitors(); }
        catch (Exception ex) { Log.Error(ex, "settings monitors"); all = []; }
        var items = new List<(string, bool)> { ("Основной", false) };
        items.AddRange(all.Select(m => (m.FriendlyName + (m.IsPrimary ? " · основной" : ""), false)));
        int selected = s.MonitorDeviceName == null ? 0
            : Math.Max(0, 1 + all.ToList().FindIndex(m => string.Equals(m.DeviceName, s.MonitorDeviceName, StringComparison.OrdinalIgnoreCase)));
        return Picker(items, selected, i => Apply(x => x.MonitorDeviceName = i == 0 ? null : all[i - 1].DeviceName), 190);
    }

    FrameworkElement TimeoutPicker(AppSettings s)
    {
        var options = Timeouts.ToList();
        if (options.All(o => o.sec != s.ApprovalTimeoutSec))
        {
            options.Add((s.ApprovalTimeoutSec, s.ApprovalTimeoutSec + " с"));
            options.Sort((a, b) => a.sec.CompareTo(b.sec));
        }
        int selected = options.FindIndex(o => o.sec == s.ApprovalTimeoutSec);
        return Picker(options.Select(o => (o.label, false)).ToList(), selected, i => Apply(x => x.ApprovalTimeoutSec = options[i].sec), 100);
    }

    FrameworkElement HotkeyPicker(AppSettings s)
    {
        var items = HotkeyChoices.All.Select(c => (c.Id + (_hotkey.Busy.Contains(c.Id) && _hotkey.Active != c ? " — занято" : ""), _hotkey.Busy.Contains(c.Id) && _hotkey.Active != c)).ToList();
        int selected = HotkeyChoices.All.ToList().FindIndex(c => c.Id == HotkeyChoices.Find(s.ChatHotkeyCombo).Id);
        var p = Picker(items, selected, i => Apply(x => x.ChatHotkeyCombo = HotkeyChoices.All[i].Id), 170);
        p.IsEnabled = s.ChatHotkey;
        p.Opacity = s.ChatHotkey ? 1 : 0.4;
        return p;
    }

    // ───────────────────────────── window chrome ─────────────────────────────

    void ApplyTitleBarTheme()
    {
        var hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero) return;
        int dark = _light ? 0 : 1;
        _ = DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, ref dark, sizeof(int));
    }

    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
}

/// <summary>One settings window per app: «Настройки» again brings the open one to the front.</summary>
public sealed class SettingsLauncher
{
    readonly Func<SettingsWindow> _create;
    SettingsWindow? _window;

    public SettingsLauncher(Func<SettingsWindow> create) => _create = create;

    public bool IsOpen => _window != null;

    public void Show()
    {
        try
        {
            if (_window == null)
            {
                _window = _create();
                _window.Closed += (_, _) => _window = null;
                _window.Show();
            }
            if (_window.WindowState == WindowState.Minimized) _window.WindowState = WindowState.Normal;
            _window.Activate();
        }
        catch (Exception ex)
        {
            _window = null;
            Log.Error(ex, "open settings");
        }
    }
}
