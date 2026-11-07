using System.Runtime.InteropServices;
using System.Windows.Input;
using System.Windows.Interop;

namespace DynamicIsland.Platform;

/// <summary>
/// System-wide hotkeys via RegisterHotKey on a message-only window. Callbacks run on the creating (UI) thread.
/// Shared through <c>ctx.Services</c>; settings read <see cref="IsTaken"/> to say a combo belongs to another app.
/// UI thread only.
/// </summary>
public sealed class HotkeyService : IDisposable
{
    const int WM_HOTKEY = 0x0312;
    const uint MOD_NOREPEAT = 0x4000;

    readonly HwndSource _source;
    readonly Dictionary<(ModifierKeys, Key), int> _ids = new();
    readonly Dictionary<int, Action> _actions = new();
    readonly HashSet<(ModifierKeys, Key)> _taken = new();
    int _nextId = 1;

    public HotkeyService()
    {
        _source = new HwndSource(new HwndSourceParameters("DynamicIsland.Hotkeys") { ParentWindow = new IntPtr(-3) /* HWND_MESSAGE */, WindowStyle = 0 });
        _source.AddHook(WndProc);
    }

    /// <summary>False (logged, <see cref="IsTaken"/> = true) when another app already owns the combo.</summary>
    public bool Register(ModifierKeys modifiers, Key key, Action callback)
    {
        Unregister(modifiers, key);
        int id = _nextId++;
        // WPF ModifierKeys (Alt 1, Control 2, Shift 4, Windows 8) are the MOD_* values.
        if (!RegisterHotKey(_source.Handle, id, (uint)modifiers | MOD_NOREPEAT, (uint)KeyInterop.VirtualKeyFromKey(key)))
        {
            _taken.Add((modifiers, key));
            Log.Warn($"hotkey {modifiers}+{key} is taken by another app (error {Marshal.GetLastWin32Error()})");
            return false;
        }
        _taken.Remove((modifiers, key));
        _ids[(modifiers, key)] = id;
        _actions[id] = callback;
        return true;
    }

    public void Unregister(ModifierKeys modifiers, Key key)
    {
        _taken.Remove((modifiers, key));
        if (!_ids.Remove((modifiers, key), out var id)) return;
        _actions.Remove(id);
        UnregisterHotKey(_source.Handle, id);
    }

    /// <summary>The last <see cref="Register"/> of this combo failed because it is taken.</summary>
    public bool IsTaken(ModifierKeys modifiers, Key key) => _taken.Contains((modifiers, key));

    public void Dispose()
    {
        foreach (var id in _ids.Values) UnregisterHotKey(_source.Handle, id);
        _ids.Clear();
        _actions.Clear();
        _source.Dispose();
    }

    IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WM_HOTKEY && _actions.TryGetValue(wParam.ToInt32(), out var action))
        {
            handled = true;
            try { action(); }
            catch (Exception ex) { Log.Error(ex, "hotkey handler"); }
        }
        return IntPtr.Zero;
    }

    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint vk);
    [DllImport("user32.dll", SetLastError = true)] static extern bool UnregisterHotKey(IntPtr hwnd, int id);
}
