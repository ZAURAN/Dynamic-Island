using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace DynamicIsland.Platform;

/// <summary>Relaunch after exit: a hidden PowerShell waits for our pid to be gone, then starts the exe again.</summary>
public static class RestartCommand
{
    public static ProcessStartInfo Build(int pid, string exePath, IReadOnlyList<string> args)
    {
        static string Q(string v) => "'" + v.Replace("'", "''") + "'";
        var script = $"Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath {Q(exePath)}";
        if (args.Count > 0) script += " -ArgumentList " + string.Join(",", args.Select(Q));
        var psi = new ProcessStartInfo("powershell.exe") { CreateNoWindow = true, UseShellExecute = false };
        psi.ArgumentList.Add("-NoProfile");
        psi.ArgumentList.Add("-WindowStyle");
        psi.ArgumentList.Add("Hidden");
        psi.ArgumentList.Add("-Command");
        psi.ArgumentList.Add(script);
        return psi;
    }
}

/// <summary>
/// WinForms <see cref="NotifyIcon"/>: «Настройки», «Скрыть/Показать остров», «Перезапустить», «Выход»; double click → settings.
/// The icon is drawn here (white capsule with a thin dark outline so it reads on a light and on a dark taskbar).
/// NotifyIcon re-adds itself when Explorer restarts. UI thread only.
/// </summary>
public sealed class TrayIcon : IDisposable
{
    readonly Action _openSettings, _restart, _exit;
    readonly Func<bool> _isHidden;
    readonly Action<bool> _setHidden;
    readonly NotifyIcon _icon;
    readonly ToolStripMenuItem _hideItem;
    Icon? _drawn;

    public TrayIcon(Action openSettings, Func<bool> isHidden, Action<bool> setHidden, Action restart, Action exit)
    {
        _openSettings = openSettings; _isHidden = isHidden; _setHidden = setHidden; _restart = restart; _exit = exit;
        var menu = new ContextMenuStrip();
        menu.Items.Add("Настройки", null, (_, _) => OnSettings());
        _hideItem = new ToolStripMenuItem(HideText(false));
        _hideItem.Click += (_, _) => OnToggleHidden();
        menu.Items.Add(_hideItem);
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Перезапустить", null, (_, _) => OnRestart());
        menu.Items.Add("Выход", null, (_, _) => OnExit());
        menu.Opening += (_, _) => _hideItem.Text = HideText(_isHidden());
        _icon = new NotifyIcon { Text = "Dynamic Island", ContextMenuStrip = menu };
        _icon.DoubleClick += (_, _) => OnSettings();
        _drawn = Draw(PickSize());
        _icon.Icon = _drawn;
    }

    public static string HideText(bool hidden) => hidden ? "Показать остров" : "Скрыть остров";

    public string HideItemText => _hideItem.Text;

    public void Show() => _icon.Visible = true;

    // The handlers the menu items call (also the test seam — no clicking needed).
    public void OnSettings() => Safe(_openSettings, "tray settings");
    public void OnToggleHidden() => Safe(() => { _setHidden(!_isHidden()); _hideItem.Text = HideText(_isHidden()); }, "tray hide");
    public void OnRestart() => Safe(_restart, "tray restart");
    public void OnExit() => Safe(_exit, "tray exit");

    static void Safe(Action a, string what)
    {
        try { a(); }
        catch (Exception ex) { Log.Error(ex, what); }
    }

    static int PickSize()
    {
        int want = SystemInformation.SmallIconSize.Width;
        return new[] { 16, 20, 24, 32 }.OrderBy(s => Math.Abs(s - want)).First();
    }

    /// <summary>The capsule at 16/20/24/32 px: white fill, 1 px dark edge, transparent around.</summary>
    public static Bitmap DrawBitmap(int size)
    {
        var bmp = new Bitmap(size, size, System.Drawing.Imaging.PixelFormat.Format32bppArgb);
        using var g = Graphics.FromImage(bmp);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.Clear(Color.Transparent);
        float h = size * 0.42f, y = (size - h) / 2f, x = 1f, w = size - 2f;
        using var path = new GraphicsPath();
        float d = h;
        path.AddArc(x, y, d, d, 90, 180);
        path.AddArc(x + w - d, y, d, d, 270, 180);
        path.CloseFigure();
        using var fill = new SolidBrush(Color.White);
        using var edge = new Pen(Color.FromArgb(190, 20, 20, 24), Math.Max(1f, size / 20f));
        g.FillPath(fill, path);
        g.DrawPath(edge, path);
        return bmp;
    }

    static Icon Draw(int size)
    {
        using var bmp = DrawBitmap(size);
        IntPtr h = bmp.GetHicon();
        try { return (Icon)Icon.FromHandle(h).Clone(); }
        finally { DestroyIcon(h); }
    }

    public void Dispose()
    {
        _icon.Visible = false;       // no ghost icon left in the tray
        _icon.Dispose();
        _drawn?.Dispose();
        _drawn = null;
    }

    [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr handle);
}
