using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Threading;

namespace DynamicIsland.Platform;

/// <summary>
/// Foreground-window changes via <c>SetWinEventHook(EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT)</c>; re-asserts
/// HWND_TOPMOST of the island on each one. Also follows location changes of the foreground window itself
/// (hooked per foreground process, debounced) so F11 / borderless-fullscreen switches are noticed.
/// Create on the UI thread (hooks are delivered to its message loop).
/// </summary>
public sealed class ForegroundWatcher : IDisposable
{
    static readonly string[] ShellClasses = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
    const int QUNS_BUSY = 2, QUNS_RUNNING_D3D_FULL_SCREEN = 3, QUNS_PRESENTATION_MODE = 4;

    readonly IntPtr _island;
    readonly Native.WinEventProc _proc;               // kept referenced: the hook calls into it
    readonly DispatcherTimer _debounce;
    IntPtr _fgHook, _locHook;
    uint _locPid;

    public ForegroundWatcher(IntPtr islandHwnd)
    {
        _island = islandHwnd;
        _proc = OnWinEvent;
        _debounce = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(150) };
        _debounce.Tick += (_, _) => { _debounce.Stop(); Raise(); };
        _fgHook = Native.SetWinEventHook(Native.EVENT_SYSTEM_FOREGROUND, Native.EVENT_SYSTEM_FOREGROUND, IntPtr.Zero, _proc,
                                         0, 0, Native.WINEVENT_OUTOFCONTEXT | Native.WINEVENT_SKIPOWNPROCESS);
        if (_fgHook == IntPtr.Zero) Log.Warn("SetWinEventHook(FOREGROUND) failed");
        HookLocation(Native.GetForegroundWindow());
    }

    public event Action? ForegroundChanged;

    /// <summary>
    /// The foreground window covers the whole monitor (not the desktop/taskbar, not a maximized captioned window),
    /// or Windows reports a D3D full-screen app / presentation mode.
    /// </summary>
    public bool IsFullscreenOn(MonitorInfo m)
    {
        try
        {
            if (Native.SHQueryUserNotificationState(out int state) == 0 &&
                state is QUNS_BUSY or QUNS_RUNNING_D3D_FULL_SCREEN or QUNS_PRESENTATION_MODE)
                return true;

            var hwnd = Native.GetForegroundWindow();
            if (hwnd == IntPtr.Zero || hwnd == _island || !Native.IsWindowVisible(hwnd)) return false;
            var cls = new StringBuilder(64);
            Native.GetClassName(hwnd, cls, cls.Capacity);
            if (ShellClasses.Contains(cls.ToString())) return false;

            if (Native.DwmGetWindowAttribute(hwnd, Native.DWMWA_EXTENDED_FRAME_BOUNDS, out var r, Marshal.SizeOf<Native.RECT>()) != 0
                && !Native.GetWindowRect(hwnd, out r))
                return false;
            var b = m.BoundsPx;
            bool covers = r.Left <= b.X && r.Top <= b.Y && r.Right >= b.X + b.Width && r.Bottom >= b.Y + b.Height;
            if (!covers) return false;
            long style = Native.GetWindowLongPtr(hwnd, Native.GWL_STYLE).ToInt64();
            // auto-hidden taskbar: a normal maximized window also covers the monitor — not «fullscreen».
            return !(Native.IsZoomed(hwnd) && (style & Native.WS_CAPTION) == Native.WS_CAPTION);
        }
        catch (Exception ex)
        {
            Log.Warn(ex, "fullscreen check");
            return false;
        }
    }

    /// <summary>The foreground window reaches under the island (a maximized browser's tabs, for one): top within <paramref name="heightPx"/> of the monitor top, spanning its center.</summary>
    public bool IsUnderIsland(MonitorInfo m, int halfWidthPx, int heightPx)
    {
        try
        {
            var hwnd = Native.GetForegroundWindow();
            if (hwnd == IntPtr.Zero || hwnd == _island || !Native.IsWindowVisible(hwnd)) return false;
            var cls = new StringBuilder(64);
            Native.GetClassName(hwnd, cls, cls.Capacity);
            if (ShellClasses.Contains(cls.ToString())) return false;

            if (Native.DwmGetWindowAttribute(hwnd, Native.DWMWA_EXTENDED_FRAME_BOUNDS, out var r, Marshal.SizeOf<Native.RECT>()) != 0
                && !Native.GetWindowRect(hwnd, out r))
                return false;
            var b = m.BoundsPx;
            int center = b.X + b.Width / 2;
            return r.Top < b.Y + heightPx && r.Bottom > b.Y && r.Left < center + halfWidthPx && r.Right > center - halfWidthPx;
        }
        catch (Exception ex)
        {
            Log.Warn(ex, "island overlap check");
            return false;
        }
    }

    public void ReassertTopmost() =>
        Native.SetWindowPos(_island, Native.HWND_TOPMOST, 0, 0, 0, 0,
                            Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOACTIVATE | Native.SWP_NOOWNERZORDER);

    void OnWinEvent(IntPtr hook, uint evt, IntPtr hwnd, int idObject, int idChild, uint thread, uint time)
    {
        if (evt == Native.EVENT_SYSTEM_FOREGROUND)
        {
            HookLocation(hwnd);
            ReassertTopmost();
            Raise();
            return;
        }
        if (evt == Native.EVENT_OBJECT_LOCATIONCHANGE && idObject == Native.OBJID_WINDOW && idChild == 0
            && hwnd == Native.GetForegroundWindow())
        {
            _debounce.Stop();
            _debounce.Start();
        }
    }

    void HookLocation(IntPtr fg)
    {
        if (fg == IntPtr.Zero) return;
        Native.GetWindowThreadProcessId(fg, out uint pid);
        if (pid == _locPid && _locHook != IntPtr.Zero) return;
        if (_locHook != IntPtr.Zero) Native.UnhookWinEvent(_locHook);
        _locPid = pid;
        _locHook = pid == (uint)Environment.ProcessId ? IntPtr.Zero
            : Native.SetWinEventHook(Native.EVENT_OBJECT_LOCATIONCHANGE, Native.EVENT_OBJECT_LOCATIONCHANGE, IntPtr.Zero, _proc,
                                     pid, 0, Native.WINEVENT_OUTOFCONTEXT);
    }

    void Raise()
    {
        try { ForegroundChanged?.Invoke(); }
        catch (Exception ex) { Log.Error(ex, "ForegroundChanged handler"); }
    }

    public void Dispose()
    {
        _debounce.Stop();
        if (_fgHook != IntPtr.Zero) Native.UnhookWinEvent(_fgHook);
        if (_locHook != IntPtr.Zero) Native.UnhookWinEvent(_locHook);
        _fgHook = _locHook = IntPtr.Zero;
    }
}
