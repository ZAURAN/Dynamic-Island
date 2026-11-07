namespace DynamicIsland.Core.Island;

/// <summary>
/// Hover rule (spec «Движение»): cursor over the island for 120 ms → hovering; outside the shape
/// inflated by <see cref="IslandLayout.HoverMargin"/> for 350 ms → not hovering. Pure; not thread-safe.
/// </summary>
public sealed class HoverDwell
{
    public static readonly TimeSpan EnterDelay = TimeSpan.FromMilliseconds(120);
    public static readonly TimeSpan LeaveDelay = TimeSpan.FromMilliseconds(350);

    public bool IsHovering { get; private set; }

    /// <summary><paramref name="inside"/> — over the shape; <paramref name="near"/> — within shape + margin. True if <see cref="IsHovering"/> changed.</summary>
    public bool Update(bool inside, bool near, DateTimeOffset now)
    {
        if (_requireExit)
        {
            if (near) return false;
            _requireExit = false;
        }
        if (!IsHovering)
        {
            if (!inside) { _insideSince = null; return false; }
            _insideSince ??= now;
            if (now - _insideSince < EnterDelay) return false;
            IsHovering = true;
            _outsideSince = null;
            return true;
        }
        if (near) { _outsideSince = null; return false; }
        _outsideSince ??= now;
        if (now - _outsideSince < LeaveDelay) return false;
        IsHovering = false;
        _insideSince = null;
        return true;
    }

    /// <summary>Immediate hover (click on the island).</summary>
    public void Enter()
    {
        IsHovering = true;
        _requireExit = false;
        _outsideSince = null;
    }

    /// <summary>Stops hovering; with <paramref name="requireExit"/> the cursor must leave the zone before it can hover again.</summary>
    public void Reset(bool requireExit)
    {
        IsHovering = false;
        _insideSince = _outsideSince = null;
        _requireExit = requireExit;
    }

    DateTimeOffset? _insideSince, _outsideSince;
    bool _requireExit;
}
