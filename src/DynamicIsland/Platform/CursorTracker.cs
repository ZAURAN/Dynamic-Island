using System.Windows;
using System.Windows.Threading;

namespace DynamicIsland.Platform;

/// <summary>
/// Polls the cursor (GetCursorPos) on the UI thread — works for the 5 DIP sliver and during file drags,
/// where mouse events don't reach the island. <see cref="Moved"/> is raised every poll (screen px).
/// </summary>
public sealed class CursorTracker
{
    readonly DispatcherTimer _timer = new(DispatcherPriority.Input);

    public CursorTracker() => _timer.Tick += (_, _) => Poll();

    public event Action<Point>? Moved;

    public bool LeftButtonDown => (Native.GetAsyncKeyState(Native.VK_LBUTTON) & 0x8000) != 0;

    public void Start(int hz)
    {
        _timer.Interval = TimeSpan.FromMilliseconds(1000.0 / Math.Clamp(hz, 1, 120));
        _timer.Start();
    }

    public void Stop() => _timer.Stop();

    void Poll()
    {
        if (!Native.GetCursorPos(out var p)) return;
        try { Moved?.Invoke(new Point(p.X, p.Y)); }
        catch (Exception ex) { Log.Error(ex, "cursor handler"); }
    }
}
