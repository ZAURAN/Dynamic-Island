using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using DynamicIsland.Core.Chat;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Chat;

/// <summary>
/// «Спросить»: provider switch and «Новый чат» on top, the transcript, the input with send/stop.
/// Enter — send, Shift+Enter — new line, Esc — collapse. Rebuilt from <see cref="ChatViewModel"/> on every change.
/// </summary>
sealed class ChatPage : Grid
{
    static readonly Regex Inline = new(@"(\*\*[^*\n]+\*\*|`[^`\n]+`)", RegexOptions.Compiled);

    readonly ChatViewModel _vm;
    readonly Action _beginTyping, _escape;
    readonly SegmentedControl _providers = new() { Items = ["Claude Code", "Codex"], Width = 200, HorizontalAlignment = HorizontalAlignment.Left };
    readonly Border _newChat;
    readonly ScrollViewer _scroll = new() { VerticalScrollBarVisibility = ScrollBarVisibility.Hidden, Margin = new Thickness(0, 10, 0, 0) };
    readonly StackPanel _transcript = new();
    readonly TextBox _input;
    readonly TextBlock _placeholder;
    readonly IconButton _send = new() { Width = 30, Height = 30, FontSize = 13, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(6, 0, 0, 5) };
    readonly TextBlock _status = new() { TextWrapping = TextWrapping.Wrap, Margin = new Thickness(14, 6, 14, 0), FontSize = 11 };
    string? _copiedText;

    public ChatPage(ChatViewModel vm, Action beginTyping, Action escape)
    {
        _vm = vm;
        _beginTyping = beginTyping;
        _escape = escape;
        Width = IslandWindow.PageWidth;
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition());
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        // header
        var header = new Grid { Height = 30 };
        _providers.SelectionChanged += i => _vm.SelectProvider((ChatProvider)i);
        // ponytail: SegmentedControl (UI/Controls) also paints its Background square behind the rounded track; clip until it's fixed there.
        _providers.Clip = new RectangleGeometry(new Rect(0, 0, 200, 30), 9, 9);
        header.Children.Add(_providers);
        _newChat = Pill("", "Новый чат", _vm.NewChat);
        _newChat.HorizontalAlignment = HorizontalAlignment.Right;
        header.Children.Add(_newChat);
        Children.Add(header);

        // transcript
        _scroll.Content = _transcript;
        _scroll.OpacityMask = new LinearGradientBrush(
            [new GradientStop(Colors.Transparent, 0), new GradientStop(Colors.Black, 1)], new Point(0, 0), new Point(0, 14)) { MappingMode = BrushMappingMode.Absolute };
        SetRow(_scroll, 1);
        Children.Add(_scroll);

        // input
        _input = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, MaxHeight = 66, MinHeight = 20,
            VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
            Background = Brushes.Transparent, BorderThickness = new Thickness(0), FocusVisualStyle = null,
            Foreground = Res<Brush>("TextPrimaryBrush"), CaretBrush = Brushes.White, SelectionBrush = Res<Brush>("BlueBrush"),
            FontFamily = Res<FontFamily>("TextFont"), FontSize = 14, VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(0, 9, 0, 9),
        };
        _placeholder = new TextBlock
        {
            Foreground = Res<Brush>("TextTertiaryBrush"), FontFamily = Res<FontFamily>("TextFont"), FontSize = 14,
            IsHitTestVisible = false, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(2, 0, 0, 0),
        };
        _input.PreviewMouseLeftButtonDown += (_, _) => { if (!_input.IsKeyboardFocusWithin) _beginTyping(); };
        _input.TextChanged += (_, _) => { _vm.Draft = _input.Text; UpdateInputState(); };
        _input.PreviewKeyDown += OnInputKey;
        PreviewKeyDown += (_, e) => { if (e.Key == Key.Escape) { e.Handled = true; _escape(); } };
        _send.Click += (_, _) => { if (_vm.Session.IsBusy) _vm.Stop(); else _vm.Send(); };

        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(_placeholder);
        row.Children.Add(_input);
        SetColumn(_send, 1);
        row.Children.Add(_send);
        var box = new Border
        {
            CornerRadius = new CornerRadius(20), MinHeight = 40, Padding = new Thickness(16, 0, 5, 0),
            Background = Res<Brush>("ButtonFillBrush"), Margin = new Thickness(0, 10, 0, 0), Child = row, Cursor = Cursors.IBeam,
        };
        box.PreviewMouseLeftButtonDown += (_, _) => { if (!_input.IsKeyboardFocusWithin) { _beginTyping(); FocusInput(); } };
        SetRow(box, 2);
        Children.Add(box);

        SetRow(_status, 3);
        Children.Add(_status);

        Loaded += (_, _) =>
        {
            _vm.Changed += Render;
            _vm.FocusRequested += FocusInput;
            Render();
            if (_vm.FocusPending) FocusInput();
        };
        Unloaded += (_, _) => { _vm.Changed -= Render; _vm.FocusRequested -= FocusInput; };
    }

    void OnInputKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter && (Keyboard.Modifiers & ModifierKeys.Shift) == 0)
        {
            e.Handled = true;
            _vm.Send();
        }
    }

    void FocusInput() => Dispatcher.BeginInvoke(DispatcherPriority.Input, () =>
    {
        _input.Focus();
        Keyboard.Focus(_input);
        _input.CaretIndex = _input.Text.Length;
        _vm.FocusPending = false;
    });

    void Render()
    {
        var session = _vm.Session;
        Height = _vm.PageHeight;
        _providers.SelectedIndex = (int)_vm.Provider;
        _providers.IsEnabled = !session.IsBusy;
        _newChat.Visibility = session.Messages.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (_input.Text != _vm.Draft) { _input.Text = _vm.Draft; _input.CaretIndex = _input.Text.Length; }

        bool atBottom = _scroll.VerticalOffset >= _scroll.ScrollableHeight - 8;
        _transcript.Children.Clear();
        for (int i = 0; i < session.Messages.Count; i++)
        {
            var m = session.Messages[i];
            bool streaming = session.IsBusy && i == session.Messages.Count - 1;
            _transcript.Children.Add(m.FromUser ? Question(m.Text) : Answer(m.Text, streaming));
        }
        _scroll.Visibility = session.Messages.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (atBottom || session.IsBusy) _scroll.Dispatcher.BeginInvoke(DispatcherPriority.Loaded, _scroll.ScrollToEnd);

        if (session.Error != null) Status(session.Error, "OrangeBrush");
        else if (!_vm.IsAvailable) Status(ChatRunner.InstallHint(_vm.Provider), "OrangeBrush");
        else if (session.Messages.Count == 0) Status("Enter — отправить · Shift+Enter — новая строка · Esc — свернуть", "TextTertiaryBrush");
        else _status.Visibility = Visibility.Collapsed;

        UpdateInputState();
    }

    void UpdateInputState()
    {
        bool busy = _vm.Session.IsBusy;
        _placeholder.Text = $"Спросите {_vm.ProviderName}…";
        _placeholder.Visibility = _input.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        var accent = Res<Brush>(_vm.Provider == ChatProvider.Claude ? "ClaudeBrush" : "CodexBrush");
        _send.Glyph = busy ? "" : "";
        _send.Background = _send.HoverBackground = accent;
        _send.Foreground = _vm.Provider == ChatProvider.Claude ? Brushes.White : Brushes.Black;
        _send.IsEnabled = busy || (_input.Text.Trim().Length > 0 && _vm.IsAvailable);
        _send.ToolTip = busy ? "Стоп" : "Отправить";
    }

    void Status(string text, string brush)
    {
        _status.Text = text;
        _status.Foreground = Res<Brush>(brush);
        _status.Visibility = Visibility.Visible;
    }

    // ── transcript pieces ──

    static FrameworkElement Question(string text) => new Border
    {
        HorizontalAlignment = HorizontalAlignment.Right, MaxWidth = 400, Margin = new Thickness(60, 2, 0, 8),
        CornerRadius = new CornerRadius(16), Padding = new Thickness(12, 7, 12, 8), Background = Res<Brush>("ButtonFillBrush"),
        Child = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, FontSize = 13.5, FontFamily = Res<FontFamily>("TextFont"), Foreground = Brushes.White },
    };

    FrameworkElement Answer(string text, bool streaming)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 0, 10) };
        if (text.Length == 0)
        {
            stack.Children.Add(Caption(streaming ? $"{_vm.ProviderName} думает…" : "Пустой ответ"));
            return stack;
        }
        foreach (var b in ChatBlocks.Split(text))
            stack.Children.Add(b.IsCode ? Code(b) : Prose(b.Text));
        if (!streaming)
        {
            var copy = Pill("", _copiedText == text ? "Скопировано" : "Копировать", () => Copy(text), small: true);
            copy.HorizontalAlignment = HorizontalAlignment.Left;
            copy.Margin = new Thickness(0, 4, 0, 0);
            stack.Children.Add(copy);
        }
        return stack;
    }

    static FrameworkElement Prose(string text)
    {
        var tb = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap, FontSize = 13.5, LineHeight = 19, Margin = new Thickness(0, 2, 0, 4),
            FontFamily = Res<FontFamily>("TextFont"), Foreground = Brushes.White,
        };
        foreach (var part in Inline.Split(text))
        {
            if (part.Length == 0) continue;
            if (part.StartsWith("**") && part.EndsWith("**") && part.Length > 4)
                tb.Inlines.Add(new Run(part[2..^2]) { FontWeight = FontWeights.SemiBold });
            else if (part.StartsWith('`') && part.EndsWith('`') && part.Length > 2)
                tb.Inlines.Add(new Run(part[1..^1]) { FontFamily = Res<FontFamily>("MonoFont"), FontSize = 12.5, Background = CodeBack });
            else tb.Inlines.Add(new Run(part));
        }
        return tb;
    }

    static FrameworkElement Code(ChatBlock b)
    {
        var grid = new Grid();
        grid.Children.Add(new TextBlock
        {
            Text = b.Text, TextWrapping = TextWrapping.Wrap, FontFamily = Res<FontFamily>("MonoFont"), FontSize = 12, LineHeight = 17,
            Foreground = Res<Brush>("TextPrimaryBrush"), Margin = new Thickness(0, b.Language != null ? 14 : 0, 0, 0),
        });
        if (b.Language != null)
            grid.Children.Add(new TextBlock
            {
                Text = b.Language, FontSize = 10.5, FontFamily = Res<FontFamily>("TextFont"), Foreground = Res<Brush>("TextTertiaryBrush"),
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top,
            });
        return new Border { Background = CodeBack, CornerRadius = new CornerRadius(10), Padding = new Thickness(12, 8, 12, 9), Margin = new Thickness(0, 4, 0, 6), Child = grid };
    }

    static TextBlock Caption(string text) => new()
    {
        Text = text, FontSize = 12, FontFamily = Res<FontFamily>("TextFont"), Foreground = Res<Brush>("TextSecondaryBrush"), Margin = new Thickness(0, 2, 0, 4),
    };

    static readonly Brush CodeBack = Frozen(Color.FromArgb(0x2E, 0x76, 0x76, 0x80));

    void Copy(string text)
    {
        try { Clipboard.SetText(text); _copiedText = text; }
        catch (Exception ex) { Log.Warn(ex, "chat: clipboard"); }
        Render();
    }

    static Border Pill(string glyph, string text, Action click, bool small = false)
    {
        var fg = Res<Brush>(small ? "TextSecondaryBrush" : "TextPrimaryBrush");
        var pill = new Border
        {
            Height = small ? 24 : 30, CornerRadius = new CornerRadius(small ? 12 : 15), Padding = new Thickness(small ? 9 : 12, 0, small ? 10 : 13, 0),
            Background = small ? Brushes.Transparent : Res<Brush>("ButtonFillBrush"), Cursor = Cursors.Hand,
            Child = new StackPanel
            {
                Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center,
                Children =
                {
                    new TextBlock { Text = glyph, FontFamily = Res<FontFamily>("IconFont"), FontSize = small ? 11 : 12, Foreground = fg, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 1, 6, 0) },
                    new TextBlock { Text = text, FontFamily = Res<FontFamily>("TextFont"), FontSize = small ? 11.5 : 13, FontWeight = small ? FontWeights.Normal : FontWeights.SemiBold, Foreground = fg, VerticalAlignment = VerticalAlignment.Center },
                },
            },
        };
        var normal = pill.Background;
        pill.MouseEnter += (_, _) => pill.Background = Res<Brush>("ButtonFillHoverBrush");
        pill.MouseLeave += (_, _) => pill.Background = normal;
        pill.MouseLeftButtonUp += (_, _) => click();
        _ = new PressScale(pill);
        return pill;
    }

    static T Res<T>(string key) => (T)Application.Current.FindResource(key);

    static Brush Frozen(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
}
