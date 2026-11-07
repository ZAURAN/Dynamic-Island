namespace DynamicIsland.Core.Countdown;

/// <summary>Countdown with an injected clock. Not thread-safe (UI thread).</summary>
public sealed class TimerModel
{
    enum State { Idle, Running, Paused, Finished }

    readonly Func<DateTimeOffset> _now;
    State _state;
    DateTimeOffset _endAt;
    TimeSpan _left;

    public TimerModel(Func<DateTimeOffset> now) => _now = now;

    /// <summary>The length of the current countdown; grows with <see cref="Add"/>. Zero when idle.</summary>
    public TimeSpan Duration { get; private set; }

    public TimeSpan Remaining
    {
        get
        {
            Sync();
            return _state switch
            {
                State.Running => _endAt - _now(),
                State.Paused => _left,
                _ => TimeSpan.Zero,
            };
        }
    }

    public bool IsRunning { get { Sync(); return _state == State.Running; } }
    public bool IsFinished { get { Sync(); return _state == State.Finished; } }

    public void Start(TimeSpan duration)
    {
        if (duration <= TimeSpan.Zero) { Reset(); return; }
        Duration = duration;
        _endAt = _now() + duration;
        _state = State.Running;
    }

    public void Pause()
    {
        Sync();
        if (_state != State.Running) return;
        _left = _endAt - _now();
        _state = State.Paused;
    }

    public void Resume()
    {
        Sync();
        if (_state != State.Paused) return;
        _endAt = _now() + _left;
        _state = State.Running;
    }

    public void Reset()
    {
        _state = State.Idle;
        Duration = TimeSpan.Zero;
        _left = TimeSpan.Zero;
    }

    /// <summary>Shifts the remaining time (clamped at 0; reaching 0 finishes it). Ignored when idle or finished.</summary>
    public void Add(TimeSpan delta)
    {
        Sync();
        if (_state is State.Idle or State.Finished) return;
        var left = Remaining + delta;
        if (left < TimeSpan.Zero) left = TimeSpan.Zero;
        Duration = TimeSpan.FromTicks(Math.Max(Duration.Ticks + delta.Ticks, left.Ticks));
        if (left == TimeSpan.Zero) { _state = State.Finished; return; }
        if (_state == State.Running) _endAt = _now() + left; else _left = left;
    }

    void Sync()
    {
        if (_state == State.Running && _endAt <= _now()) _state = State.Finished;
    }
}
