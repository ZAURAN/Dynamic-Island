namespace DynamicIsland.Core.Island;

/// <summary>A temporary peek. <c>Sticky</c> = shown until <c>Dismiss(CoalesceKey)</c>, Duration ignored.</summary>
public sealed record PeekRequest(ActivityKind Kind, string CoalesceKey, TimeSpan Duration,
                                 bool Sticky, int Priority, object? Payload);

/// <summary>
/// Pure peek queue; time injected. One peek at a time, in priority order (FIFO within a priority);
/// at least 0.8 s between any two changes of <see cref="Current"/> to a new request; a higher priority
/// replaces a lower current (a preempted sticky goes back to the queue, a transient one is dropped).
/// Not thread-safe.
/// </summary>
public sealed class PeekQueue
{
    static readonly TimeSpan MinGap = TimeSpan.FromSeconds(0.8);

    readonly Func<DateTimeOffset> _now;
    readonly List<PeekRequest> _queue = new();
    DateTimeOffset _shownAt;
    DateTimeOffset _lastChange = DateTimeOffset.MinValue;

    public PeekQueue(Func<DateTimeOffset> now) => _now = now;

    public PeekRequest? Current { get; private set; }

    /// <summary>Nothing shown and nothing waiting.</summary>
    public bool IsEmpty => Current == null && _queue.Count == 0;

    public void Enqueue(PeekRequest r)
    {
        if (Current != null && Current.CoalesceKey == r.CoalesceKey)
        {
            Current = r;
            _shownAt = _now();
            return;
        }
        int same = _queue.FindIndex(q => q.CoalesceKey == r.CoalesceKey);
        if (same >= 0) _queue[same] = r;
        else Insert(r);
    }

    public void Dismiss(string coalesceKey)
    {
        _queue.RemoveAll(q => q.CoalesceKey == coalesceKey);
        if (Current?.CoalesceKey != coalesceKey) return;
        Current = null;
        _lastChange = _now();
    }

    /// <summary>Advances time; true if <see cref="Current"/> changed.</summary>
    public bool Tick()
    {
        var now = _now();
        bool changed = false;

        if (Current is { Sticky: false } c && now - _shownAt >= c.Duration)
        {
            Current = null;
            _lastChange = now;
            changed = true;
        }

        if (_queue.Count == 0 || now - _lastChange < MinGap) return changed;

        var next = _queue[0];
        if (Current != null)
        {
            if (next.Priority <= Current.Priority) return changed;
            if (Current.Sticky) Insert(Current);     // comes back after the higher one
        }
        _queue.Remove(next);
        Current = next;
        _shownAt = now;
        _lastChange = now;
        return true;
    }

    void Insert(PeekRequest r)
    {
        int i = _queue.FindIndex(q => q.Priority < r.Priority);
        if (i < 0) _queue.Add(r); else _queue.Insert(i, r);
    }
}
