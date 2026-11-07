using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Chat;

public sealed class ChatModule : IFeatureModule
{
    public int Order => 30;
    public IIslandFeature Create(FeatureContext ctx) => new ChatFeature(ctx);
}

/// <summary>
/// «Спросить»: ask Claude Code / Codex from the island. Owns the Ctrl+Alt+Space hotkey and keyboard mode:
/// typing activates the island (and pins it open); Esc collapses and gives activation back to the previous window.
/// No compact/peek presence. UI thread only.
/// </summary>
sealed class ChatFeature : IIslandFeature
{
    public const ModifierKeys HotkeyModifiers = ModifierKeys.Control | ModifierKeys.Alt;
    public const Key HotkeyKey = Key.Space;

    readonly FeatureContext _ctx;
    readonly ChatViewModel _vm;
    IslandWindow? _hooked;
    bool _started, _hotkeyOn, _keyboard;
    IntPtr _previousForeground;
    double _height;

    public ChatFeature(FeatureContext ctx)
    {
        _ctx = ctx;
        _vm = new ChatViewModel(new ChatRunner(new CliLocator(), ctx.Paths), ctx.Ui, ctx.Settings().DefaultChatProvider);
        _height = _vm.PageHeight;
        _vm.Changed += () =>
        {
            if (_vm.PageHeight == _height) return;
            _height = _vm.PageHeight;
            _ctx.Island?.RequestLayout();
        };
    }

    public ActivityKind Kind => ActivityKind.Chat;
    public string Title => "Спросить";
    public string Glyph => "";
    public bool HasExpandedPage => true;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => _vm.PageHeight;

    public FrameworkElement CreateCompactLeft() => new Border();
    public FrameworkElement CreateCompactRight() => new Border();
    public FrameworkElement CreatePeek(PeekRequest request) => new Border();
    public FrameworkElement CreateBubbleIcon() => new TextBlock { Text = Glyph, Style = (Style)Application.Current.FindResource("GlyphText"), FontSize = 15 };

    public FrameworkElement? CreateExpandedPage()
    {
        HookIsland();
        return new ChatPage(_vm, BeginTyping, Escape);
    }

    public void Start()
    {
        _started = true;
        HookIsland();
        ApplyHotkey(_ctx.Settings());
        _ctx.Store.Changed += ApplyHotkey;
    }

    public void Stop()
    {
        _started = false;
        _ctx.Store.Changed -= ApplyHotkey;
        if (_hotkeyOn) Hotkeys.Unregister(HotkeyModifiers, HotkeyKey);
        _hotkeyOn = false;
        _vm.Stop();
        EndTyping(restoreForeground: false);
    }

    public void ApplyDemo(string scenario)
    {
        if (scenario != "chat") return;
        _vm.LoadDemo();
        _ctx.Island?.ExpandTo(ActivityKind.Chat);
        _ctx.Island?.SetPinned(true);
    }

    HotkeyService Hotkeys => _ctx.Services.Get(() => new HotkeyService());

    void ApplyHotkey(AppSettings s)
    {
        if (!_started) return;
        bool want = s.ChatHotkey;
        if (want == _hotkeyOn && !(want && Hotkeys.IsTaken(HotkeyModifiers, HotkeyKey))) return;
        if (want) _hotkeyOn = Hotkeys.Register(HotkeyModifiers, HotkeyKey, OnHotkey);   // taken → logged, IsTaken for settings
        else { Hotkeys.Unregister(HotkeyModifiers, HotkeyKey); _hotkeyOn = false; }
    }

    void OnHotkey()
    {
        var island = _ctx.Island;
        if (island == null) return;
        if (_keyboard && island.Visual is { Mode: IslandMode.Expanded, Content: ActivityKind.Chat }) { Escape(); return; }
        island.ExpandTo(ActivityKind.Chat);
        BeginTyping();
    }

    /// <summary>Hotkey or a click into the input: let the island take the keyboard and keep it open.</summary>
    void BeginTyping()
    {
        var island = _ctx.Island;
        if (island == null) return;
        if (!_keyboard)
        {
            var fg = GetForegroundWindow();
            _previousForeground = fg != new WindowInteropHelper(island).Handle ? fg : IntPtr.Zero;
            _keyboard = true;
            island.SetPinned(true);
            island.EnterKeyboardMode();
        }
        _vm.RequestFocus();
    }

    void EndTyping(bool restoreForeground)
    {
        if (!_keyboard) return;
        _keyboard = false;
        var island = _ctx.Island;
        island?.LeaveKeyboardMode();
        island?.SetPinned(false);
        if (restoreForeground && _previousForeground != IntPtr.Zero) SetForegroundWindow(_previousForeground);
        _previousForeground = IntPtr.Zero;
    }

    void Escape()
    {
        EndTyping(restoreForeground: true);
        _ctx.Island?.Collapse();
    }

    void HookIsland()
    {
        if (_ctx.Island is not { } island || ReferenceEquals(island, _hooked)) return;
        _hooked = island;
        island.Deactivated += (_, _) => EndTyping(restoreForeground: false);   // the user clicked another window
    }

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
}
