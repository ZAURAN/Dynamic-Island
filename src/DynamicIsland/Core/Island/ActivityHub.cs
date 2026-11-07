using System.Windows.Threading;

namespace DynamicIsland.Core.Island;

/// <summary>
/// Who is present in the island and the peek queue. UI thread only (not thread-safe).
/// Owns a 100 ms <see cref="DispatcherTimer"/> only while peeks exist.
/// </summary>
public sealed class ActivityHub
{
    readonly Dictionary<ActivityKind, (int Priority, long Raised)> _presence = new();
    long _seq;
    DispatcherTimer? _timer;

    public ActivityHub(Func<DateTimeOffset>? now = null) => Peeks = new PeekQueue(now ?? (() => DateTimeOffset.Now));

    /// <summary>Publishes a kind's compact priority; 0 removes it.</summary>
    public void SetPresence(ActivityKind kind, int priority)
    {
        bool had = _presence.TryGetValue(kind, out var cur);
        if (priority <= 0)
        {
            if (!had) return;
            _presence.Remove(kind);
        }
        else
        {
            if (had && cur.Priority == priority) return;
            _presence[kind] = (priority, ++_seq);
        }
        PresenceChanged?.Invoke();
    }

    /// <summary>Highest priority; ties → most recently raised.</summary>
    public ActivityKind? Primary => Ranked().Select(p => (ActivityKind?)p.Key).FirstOrDefault();

    /// <summary>Second by the same order (for the bubble).</summary>
    public ActivityKind? Secondary => Ranked().Skip(1).Select(p => (ActivityKind?)p.Key).FirstOrDefault();

    public event Action? PresenceChanged;

    public PeekQueue Peeks { get; }
    public event Action? PeekChanged;

    public void RequestPeek(PeekRequest r)
    {
        var before = Peeks.Current;
        Peeks.Enqueue(r);
        Peeks.Tick();
        AfterPeekMutation(before);
    }

    public void DismissPeek(string key)
    {
        var before = Peeks.Current;
        Peeks.Dismiss(key);
        Peeks.Tick();
        AfterPeekMutation(before);
    }

    IEnumerable<KeyValuePair<ActivityKind, (int Priority, long Raised)>> Ranked() =>
        _presence.OrderByDescending(p => p.Value.Priority).ThenByDescending(p => p.Value.Raised);

    void AfterPeekMutation(PeekRequest? before)
    {
        if (!ReferenceEquals(before, Peeks.Current)) PeekChanged?.Invoke();
        UpdateTimer();
    }

    void UpdateTimer()
    {
        if (Peeks.IsEmpty) { _timer?.Stop(); return; }
        if (_timer == null)
        {
            _timer = new DispatcherTimer(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(100) };
            _timer.Tick += (_, _) =>
            {
                if (Peeks.Tick()) PeekChanged?.Invoke();
                if (Peeks.IsEmpty) _timer.Stop();
            };
        }
        if (!_timer.IsEnabled) _timer.Start();
    }
}
