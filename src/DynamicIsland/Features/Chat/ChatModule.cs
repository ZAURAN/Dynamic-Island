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
using DynamicIsland.UI.Settings;

namespace DynamicIsland.Features.Chat;

public sealed class ChatModule : IFeatureModule
{
    public int Order => 30;
    public IIslandFeature Create(FeatureContext ctx) => new ChatFeature(ctx);
}

/// <summary>
/// «Спросить»: ask Claude Code / Codex from the island. Owns the chat hotkey (Ctrl+Alt+Space, or the first free of
/// the D01 fallbacks — see <see cref="HotkeyChoices"/>) and keyboard mode:
/// typing activates the island (and pins it open); Esc collapses and gives activation back to the previous window.
/// No compact/peek presence. UI thread only.
/// </summary>
sealed class ChatFeature : IIslandFeature
{
    readonly FeatureContext _ctx;
    readonly ChatViewModel _vm;
    IslandWindow? _hooked;
    bool _started, _keyboard;
    string? _combo;                // the combo id we last tried to get
    ChatHotkeyState HotkeyState => _ctx.Services.Get(() => new ChatHotkeyState());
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
        ReleaseHotkey();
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
        if (!s.ChatHotkey) { ReleaseHotkey(); _combo = null; return; }
        var preferred = HotkeyChoices.Find(s.ChatHotkeyCombo);
        var active = HotkeyState.Active;
        if (active == preferred || (active != null && _combo == preferred.Id)) return;   // held; unrelated settings change
        _combo = preferred.Id;
        // The preferred combo first; taken → the next free one (D01). Registering is the probe: a combo we win is
        // kept, so no combo is ever held "just to check".
        var old = active;
        if (old != null) Hotkeys.Unregister(old.Modifiers, old.Key);           // Register() of another combo must not clash with our own
        var won = HotkeyChoices.Claim(HotkeyChoices.Order(preferred.Id), c => Hotkeys.Register(c.Modifiers, c.Key, OnHotkey), HotkeyState);
        if (won == null) Log.Warn("chat hotkey: every offered combo is taken by other apps");
    }

    void ReleaseHotkey()
    {
        if (HotkeyState.Active is { } a) Hotkeys.Unregister(a.Modifiers, a.Key);
        HotkeyState.Busy.Clear();
        HotkeyState.Set(null);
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
