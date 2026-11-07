using System.Windows.Media;
using DynamicIsland.Platform;

namespace DynamicIsland.UI;

/// <summary>
/// The one <see cref="CompositionTarget.Rendering"/> subscription shared by every spring in the app.
/// Attached only while some frame callback reports it is still moving; at rest there are zero frames.
/// UI thread only.
/// </summary>
public static class SpringDriver
{
    static readonly List<Func<double, bool>> Active = new();
    static bool _attached;
    static TimeSpan _last;

    /// <summary>Is a rendering hook attached right now (diagnostics / idle check).</summary>
    public static bool IsAttached => _attached;

    /// <summary>Registers <paramref name="frame"/> (dt seconds → still moving?) until it returns false.</summary>
    public static void Run(Func<double, bool> frame)
    {
        if (!Active.Contains(frame)) Active.Add(frame);
        if (_attached) return;
        _attached = true;
        _last = TimeSpan.Zero;
        CompositionTarget.Rendering += OnRendering;
    }

    static void OnRendering(object? sender, EventArgs e)
    {
        var now = ((RenderingEventArgs)e).RenderingTime;
        double dt = _last == TimeSpan.Zero ? 1.0 / 60 : (now - _last).TotalSeconds;
        if (dt <= 0) return;                 // Rendering can fire twice for one frame
        _last = now;
        dt = Math.Min(dt, 1.0 / 30);         // a stalled frame must not teleport the shape

        for (int i = Active.Count - 1; i >= 0; i--)
        {
            bool keep;
            try { keep = Active[i](dt); }
            catch (Exception ex) { Log.Error(ex, "spring frame"); keep = false; }
            if (!keep) Active.RemoveAt(i);
        }
        if (Active.Count == 0)
        {
            CompositionTarget.Rendering -= OnRendering;
            _attached = false;
        }
    }
}
