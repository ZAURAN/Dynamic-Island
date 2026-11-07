using System.Runtime.InteropServices;
using System.Windows;
using Microsoft.Win32;

namespace DynamicIsland.Platform;

public sealed record MonitorInfo(string DeviceName, string FriendlyName, Int32Rect BoundsPx, double DpiScale, bool IsPrimary);

/// <summary>Monitors in physical pixels with their effective DPI scale. <see cref="DisplaysChanged"/> on the UI thread.</summary>
public sealed class MonitorService : IDisposable
{
    readonly System.Windows.Threading.Dispatcher _ui;

    public MonitorService()
    {
        _ui = System.Windows.Threading.Dispatcher.CurrentDispatcher;
        SystemEvents.DisplaySettingsChanged += OnDisplaySettingsChanged;
    }

    public event Action? DisplaysChanged;

    public IReadOnlyList<MonitorInfo> All()
    {
        var names = FriendlyNames();
        var list = new List<MonitorInfo>();
        Native.MonitorEnumProc proc = (IntPtr h, IntPtr _, ref Native.RECT _, IntPtr _) =>
        {
            var mi = new Native.MONITORINFOEX { cbSize = Marshal.SizeOf<Native.MONITORINFOEX>() };
            if (!Native.GetMonitorInfo(h, ref mi)) return true;
            double scale = Native.GetDpiForMonitor(h, Native.MDT_EFFECTIVE_DPI, out uint dpi, out _) == 0 ? dpi / 96.0 : 1.0;
            var r = mi.rcMonitor;
            var bounds = new Int32Rect(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);
            var friendly = names.TryGetValue(mi.szDevice, out var n) && !string.IsNullOrWhiteSpace(n)
                ? n : $"Монитор {list.Count + 1}";
            list.Add(new MonitorInfo(mi.szDevice, $"{friendly} ({bounds.Width}×{bounds.Height})", bounds, scale,
                                     (mi.dwFlags & Native.MONITORINFOF_PRIMARY) != 0));
            return true;
        };
        Native.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, proc, IntPtr.Zero);
        GC.KeepAlive(proc);
        return list;
    }

    /// <summary>The named monitor, or the primary one when the name is null/unknown (unplugged).</summary>
    public MonitorInfo Resolve(string? deviceName)
    {
        var all = All();
        return all.FirstOrDefault(m => deviceName != null && string.Equals(m.DeviceName, deviceName, StringComparison.OrdinalIgnoreCase))
               ?? all.FirstOrDefault(m => m.IsPrimary)
               ?? all.FirstOrDefault()
               ?? new MonitorInfo(@"\\.\DISPLAY1", "Монитор", new Int32Rect(0, 0, 1920, 1080), 1, true);
    }

    void OnDisplaySettingsChanged(object? sender, EventArgs e) =>
        _ui.InvokeAsync(() =>
        {
            try { DisplaysChanged?.Invoke(); }
            catch (Exception ex) { Log.Error(ex, "DisplaysChanged handler"); }
        });

    public void Dispose() => SystemEvents.DisplaySettingsChanged -= OnDisplaySettingsChanged;

    /// <summary>GDI device name (\\.\DISPLAY1) → EDID friendly name ("DELL U2720Q"), via QueryDisplayConfig.</summary>
    static Dictionary<string, string> FriendlyNames()
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            if (Native.GetDisplayConfigBufferSizes(Native.QDC_ONLY_ACTIVE_PATHS, out uint np, out uint nm) != 0) return map;
            var paths = new Native.DISPLAYCONFIG_PATH_INFO[np];
            var modes = new Native.DISPLAYCONFIG_MODE_INFO[nm];
            if (Native.QueryDisplayConfig(Native.QDC_ONLY_ACTIVE_PATHS, ref np, paths, ref nm, modes, IntPtr.Zero) != 0) return map;
            for (int i = 0; i < np; i++)
            {
                var p = paths[i];
                var src = new Native.DISPLAYCONFIG_SOURCE_DEVICE_NAME();
                src.header.type = Native.DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                src.header.size = Marshal.SizeOf<Native.DISPLAYCONFIG_SOURCE_DEVICE_NAME>();
                src.header.adapterId = p.sourceAdapterId;
                src.header.id = p.sourceId;
                if (Native.DisplayConfigGetDeviceInfo(ref src) != 0) continue;
                var tgt = new Native.DISPLAYCONFIG_TARGET_DEVICE_NAME();
                tgt.header.type = Native.DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                tgt.header.size = Marshal.SizeOf<Native.DISPLAYCONFIG_TARGET_DEVICE_NAME>();
                tgt.header.adapterId = p.targetAdapterId;
                tgt.header.id = p.targetId;
                if (Native.DisplayConfigGetDeviceInfo(ref tgt) != 0) continue;
                map.TryAdd(src.viewGdiDeviceName, tgt.monitorFriendlyDeviceName);
            }
        }
        catch (Exception ex) { Log.Warn(ex, "monitor friendly names"); }
        return map;
    }
}
