using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DynamicIsland.Core.Media;
using Microsoft.Win32;
using Windows.Media.Control;
using Windows.Storage.Streams;
using Manager = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;

namespace DynamicIsland.Platform;

public sealed record MediaTrack(string Title, string Artist, string Album, string SourceAppId, string SourceAppName);

public sealed record MediaSessionInfo(string Id, string AppName);

/// <summary>What the player reports right now. Treat as immutable once published (UI thread).</summary>
public sealed class MediaSnapshot
{
    public MediaTrack? Track;
    public bool IsPlaying;
    public TimeSpan? Position;
    public TimeSpan? Duration;
    public DateTimeOffset PositionAt;
    public bool CanSeek, CanNext, CanPrevious, CanPlayPause;
    public BitmapSource? Artwork;                       // frozen
    public (byte r, byte g, byte b) Accent = ColorExtractor.Neutral;
    public IReadOnlyList<MediaSessionInfo> Sessions = [];
    public string? CurrentSessionId;

    /// <summary>Extrapolates <see cref="Position"/> while playing (players report it only now and then), clamped to the duration.</summary>
    public TimeSpan? EstimatedPosition(DateTimeOffset now)
    {
        if (Position is not { } p) return null;
        if (IsPlaying && now > PositionAt) p += now - PositionAt;
        if (Duration is { } d && d > TimeSpan.Zero && p > d) p = d;
        return p < TimeSpan.Zero ? TimeSpan.Zero : p;
    }
}

/// <summary>
/// Windows media sessions (SMTC, <see cref="Manager"/>): what plays, artwork + accent, commands.
/// WinRT events are marshalled to the UI thread; every public member is UI-thread only. Errors are logged,
/// never thrown. Re-acquires the manager after resume, after a failing call, and every 15 s while it reports
/// no sessions (covers a restarted media service whose old proxy just goes quiet).
/// </summary>
public sealed class MediaService
{
    static readonly TimeSpan HealthInterval = TimeSpan.FromSeconds(15);

    readonly Dispatcher _ui;
    readonly DispatcherTimer _health, _reacquire;
    readonly List<Session> _hooked = new();
    readonly Dictionary<string, Session> _byId = new();
    readonly Dictionary<string, bool> _wasPlaying = new();
    Manager? _manager;
    bool _started, _queued, _busy, _again, _propsDirty = true, _suppressTrack = true;
    int _generation;
    string? _selectedId, _propsFor, _trackKey;
    Session? _shown;
    TimeSpan _timelineStart;
    DateTimeOffset _playingSince;
    MediaTrack? _track;
    BitmapSource? _art;
    (byte r, byte g, byte b) _accent = ColorExtractor.Neutral;

    public MediaService(Dispatcher ui)
    {
        _ui = ui;
        _health = new DispatcherTimer(DispatcherPriority.Background, ui) { Interval = HealthInterval };
        _health.Tick += (_, _) => CheckHealth();
        _reacquire = new DispatcherTimer(DispatcherPriority.Background, ui);
        _reacquire.Tick += (_, _) => { _reacquire.Stop(); _ = AcquireAsync(); };
    }

    public MediaSnapshot Current { get; private set; } = new();
    public event Action? Changed;
    /// <summary>Title/artist/app changed (not on the first snapshot after Start, not on a user session switch).</summary>
    public event Action<MediaTrack>? TrackChanged;

    public void Start()
    {
        if (_started) return;
        _started = true;
        _suppressTrack = true;
        SystemEvents.PowerModeChanged += OnPowerModeChanged;
        _health.Start();
        _ = AcquireAsync();
    }

    public void Stop()
    {
        if (!_started) return;
        _started = false;
        SystemEvents.PowerModeChanged -= OnPowerModeChanged;
        _health.Stop();
        _reacquire.Stop();
        Detach();
        _shown = null;
        _byId.Clear();
        Current = new MediaSnapshot();
        Changed?.Invoke();
    }

    public void SelectSession(string id)
    {
        if (_selectedId == id) return;
        _selectedId = id;
        _suppressTrack = true;            // the user picked it: no «track changed» peek
        QueueRefresh(props: true);
    }

    public Task PlayPauseAsync() => Command("play/pause", s =>
    {
        var c = s.GetPlaybackInfo().Controls;
        if (Current.IsPlaying) return c.IsPauseEnabled ? s.TryPauseAsync().AsTask() : s.TryTogglePlayPauseAsync().AsTask();
        return c.IsPlayEnabled ? s.TryPlayAsync().AsTask() : s.TryTogglePlayPauseAsync().AsTask();
    });

    public Task NextAsync() => Command("next", s => s.TrySkipNextAsync().AsTask());

    public Task PreviousAsync() => Command("previous", s => s.TrySkipPreviousAsync().AsTask());

    public Task SeekAsync(TimeSpan p)
    {
        if (!Current.CanSeek) return Task.CompletedTask;
        if (Current.Duration is { } d && p > d) p = d;
        if (p < TimeSpan.Zero) p = TimeSpan.Zero;
        Current.Position = p;                         // optimistic: the bar stays where it was dropped
        Current.PositionAt = DateTimeOffset.Now;
        Changed?.Invoke();
        long ticks = (_timelineStart + p).Ticks;
        return Command("seek", s => s.TryChangePlaybackPositionAsync(ticks).AsTask());
    }

    async Task Command(string what, Func<Session, Task<bool>> run)
    {
        var s = _shown;
        if (s == null) return;
        try
        {
            if (!await run(s)) Log.Info($"media {what}: refused by {s.SourceAppUserModelId}");
        }
        catch (Exception ex) { Log.Error(ex, "media " + what); }
    }

    // ───────────────────────── manager & events ─────────────────────────

    async Task AcquireAsync()
    {
        if (!_started) return;
        int gen = ++_generation;
        try
        {
            var m = await Manager.RequestAsync();
            if (!_started || gen != _generation) return;
            Detach();
            _manager = m;
            m.SessionsChanged += OnSessionsChanged;
            m.CurrentSessionChanged += OnCurrentSessionChanged;
            HookSessions();
            QueueRefresh(props: true);
        }
        catch (Exception ex)
        {
            Log.Error(ex, "media: session manager unavailable");
            ReacquireSoon(TimeSpan.FromSeconds(10));
        }
    }

    void Detach()
    {
        foreach (var s in _hooked) Unhook(s);
        _hooked.Clear();
        if (_manager == null) return;
        try
        {
            _manager.SessionsChanged -= OnSessionsChanged;
            _manager.CurrentSessionChanged -= OnCurrentSessionChanged;
        }
        catch (Exception ex) { Log.Warn(ex, "media: detach"); }
        _manager = null;
    }

    void HookSessions()
    {
        foreach (var s in _hooked) Unhook(s);
        _hooked.Clear();
        if (_manager == null) return;
        foreach (var s in _manager.GetSessions())
        {
            try
            {
                s.MediaPropertiesChanged += OnMediaPropertiesChanged;
                s.PlaybackInfoChanged += OnPlaybackInfoChanged;
                s.TimelinePropertiesChanged += OnTimelinePropertiesChanged;
                _hooked.Add(s);
            }
            catch (Exception ex) { Log.Warn(ex, "media: hook session"); }
        }
    }

    void Unhook(Session s)
    {
        try
        {
            s.MediaPropertiesChanged -= OnMediaPropertiesChanged;
            s.PlaybackInfoChanged -= OnPlaybackInfoChanged;
            s.TimelinePropertiesChanged -= OnTimelinePropertiesChanged;
        }
        catch { /* session already gone */ }
    }

    // WinRT raises these on worker threads.
    void OnSessionsChanged(Manager m, SessionsChangedEventArgs a) => Post(() => { HookSessions(); QueueRefresh(props: true); });
    void OnCurrentSessionChanged(Manager m, CurrentSessionChangedEventArgs a) => Post(() => QueueRefresh(props: true));
    void OnMediaPropertiesChanged(Session s, MediaPropertiesChangedEventArgs a) => Post(() => QueueRefresh(props: true));
    void OnPlaybackInfoChanged(Session s, PlaybackInfoChangedEventArgs a) => Post(() => QueueRefresh(props: false));
    void OnTimelinePropertiesChanged(Session s, TimelinePropertiesChangedEventArgs a) => Post(() => QueueRefresh(props: false));

    void OnPowerModeChanged(object? sender, PowerModeChangedEventArgs e)
    {
        if (e.Mode == PowerModes.Resume) Post(() => { Log.Info("media: resume — re-acquiring sessions"); ReacquireSoon(TimeSpan.FromSeconds(2)); });
    }

    void Post(Action a) => _ui.InvokeAsync(() =>
    {
        if (!_started) return;
        try { a(); } catch (Exception ex) { Log.Error(ex, "media event"); }
    });

    void ReacquireSoon(TimeSpan delay)
    {
        if (!_started || _reacquire.IsEnabled) return;
        _reacquire.Interval = delay > TimeSpan.Zero ? delay : TimeSpan.FromMilliseconds(1);
        _reacquire.Start();
    }

    void CheckHealth()
    {
        if (!_started) return;
        if (_manager == null) { ReacquireSoon(TimeSpan.Zero); return; }
        try
        {
            int n = _manager.GetSessions().Count;
            if (n == 0) ReacquireSoon(TimeSpan.Zero);
            else if (n != Current.Sessions.Count) { HookSessions(); QueueRefresh(props: true); }
        }
        catch (Exception ex)
        {
            Log.Warn(ex, "media: manager lost");
            ReacquireSoon(TimeSpan.Zero);
        }
    }

    // ───────────────────────── snapshot ─────────────────────────

    void QueueRefresh(bool props)
    {
        _propsDirty |= props;
        if (_busy) { _again = true; return; }
        if (_queued) return;
        _queued = true;
        _ui.InvokeAsync(RefreshLoop, DispatcherPriority.Background);
    }

    /// <summary>One refresh at a time; events arriving meanwhile run one more pass.</summary>
    async Task RefreshLoop()
    {
        _queued = false;
        _busy = true;
        try
        {
            do
            {
                _again = false;
                if (!_started || _manager == null) return;
                try { await RefreshOnce(_manager); }
                catch (Exception ex)
                {
                    Log.Warn(ex, "media refresh");
                    ReacquireSoon(TimeSpan.FromSeconds(2));
                    return;
                }
            } while (_again);
        }
        finally { _busy = false; }
    }

    async Task RefreshOnce(Manager m)
    {
        var now = DateTimeOffset.Now;
        var sessions = m.GetSessions();
        _byId.Clear();
        var infos = new List<MediaSessionInfo>();
        var seen = new Dictionary<string, int>();
        foreach (var s in sessions)
        {
            var aumid = s.SourceAppUserModelId ?? "";
            seen[aumid] = seen.GetValueOrDefault(aumid) + 1;
            int n = seen[aumid];
            var id = n == 1 ? aumid : $"{aumid}#{n}";
            _byId[id] = s;
            infos.Add(new MediaSessionInfo(id, n == 1 ? AppNames.Friendly(aumid) : $"{AppNames.Friendly(aumid)} {n}"));
        }

        string? id0 = Pick(m);
        var snap = new MediaSnapshot { Sessions = infos, CurrentSessionId = id0 };
        _shown = id0 != null ? _byId[id0] : null;
        if (_shown is { } shown)
        {
            if (_propsDirty || _propsFor != id0)
            {
                _propsDirty = false;
                _propsFor = id0;
                await ReadProperties(shown);
                if (!_started) return;
            }
            var pb = shown.GetPlaybackInfo();
            var c = pb.Controls;
            snap.Track = _track;
            snap.Artwork = _art;
            snap.Accent = _art != null ? _accent : ColorExtractor.Neutral;
            snap.IsPlaying = pb.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
            snap.CanNext = c.IsNextEnabled;
            snap.CanPrevious = c.IsPreviousEnabled;
            snap.CanPlayPause = c.IsPlayPauseToggleEnabled || c.IsPlayEnabled || c.IsPauseEnabled;

            // Paused → playing: the reported position is from the pause, so extrapolate from now, not from then.
            if (snap.IsPlaying && !_wasPlaying.GetValueOrDefault(id0!)) _playingSince = now;
            _wasPlaying[id0!] = snap.IsPlaying;

            var tl = shown.GetTimelineProperties();
            var duration = tl.EndTime - tl.StartTime;
            _timelineStart = tl.StartTime;
            if (duration > TimeSpan.Zero)
            {
                snap.Duration = duration;
                snap.Position = tl.Position - tl.StartTime;
                var at = tl.LastUpdatedTime;
                if (at.Year < 2000 || at > now) at = now;
                if (snap.IsPlaying && _playingSince > at) at = _playingSince;
                snap.PositionAt = at;
                snap.CanSeek = c.IsPlaybackPositionEnabled;
            }
        }
        else _propsFor = null;
        Publish(snap);
    }

    /// <summary>User's pick → a playing session (Windows' current first) → Windows' current → the first.</summary>
    string? Pick(Manager m)
    {
        if (_selectedId != null && !_byId.ContainsKey(_selectedId)) _selectedId = null;
        if (_selectedId != null) return _selectedId;
        Session? current = null;
        try { current = m.GetCurrentSession(); } catch { }
        string? currentId = current == null ? null : _byId.FirstOrDefault(p => p.Value.SourceAppUserModelId == current.SourceAppUserModelId).Key;
        static bool Playing(Session s)
        {
            try { return s.GetPlaybackInfo().PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing; }
            catch { return false; }
        }
        if (currentId != null && Playing(_byId[currentId])) return currentId;
        foreach (var (id, s) in _byId) if (Playing(s)) return id;
        return currentId ?? _byId.Keys.FirstOrDefault();
    }

    async Task ReadProperties(Session s)
    {
        var p = await s.TryGetMediaPropertiesAsync();
        var aumid = s.SourceAppUserModelId ?? "";
        var title = p?.Title?.Trim() ?? "";
        _track = title.Length == 0 ? null
            : new MediaTrack(title, FirstNonEmpty(p!.Artist, p.AlbumArtist), p.AlbumTitle ?? "", aumid, AppNames.Friendly(aumid));
        (_art, _accent) = (null, ColorExtractor.Neutral);
        if (p?.Thumbnail == null) return;
        try { (_art, _accent) = await LoadArtwork(p.Thumbnail); }
        catch (Exception ex) { Log.Warn(ex, "media: artwork from " + aumid); }
    }

    static string FirstNonEmpty(params string?[] values) => values.FirstOrDefault(v => !string.IsNullOrWhiteSpace(v))?.Trim() ?? "";

    static async Task<(BitmapSource?, (byte, byte, byte))> LoadArtwork(IRandomAccessStreamReference thumb)
    {
        var bytes = new MemoryStream();
        using (var ras = await thumb.OpenReadAsync())
        using (var s = ras.AsStreamForRead())
            await s.CopyToAsync(bytes);
        if (bytes.Length == 0) return (null, ColorExtractor.Neutral);
        return await Task.Run(() =>
        {
            bytes.Position = 0;
            var img = new BitmapImage();
            img.BeginInit();
            img.CacheOption = BitmapCacheOption.OnLoad;
            img.DecodePixelWidth = 240;                // ≥ 2× the largest artwork (112 DIP) at 200 % scale
            img.StreamSource = bytes;
            img.EndInit();
            img.Freeze();
            return ((BitmapSource?)img, Accent(img));
        });
    }

    /// <summary>Accent of a frozen bitmap via <see cref="ColorExtractor"/>.</summary>
    public static (byte r, byte g, byte b) Accent(BitmapSource img)
    {
        var bgra = new FormatConvertedBitmap(img, PixelFormats.Bgra32, null, 0);
        int w = bgra.PixelWidth, h = bgra.PixelHeight;
        var px = new byte[w * h * 4];
        bgra.CopyPixels(px, w * 4, 0);
        return ColorExtractor.Dominant(px, w, h);
    }

    void Publish(MediaSnapshot snap)
    {
        var key = snap.Track is { } t ? $"{t.SourceAppId}\n{t.Title}\n{t.Artist}" : null;
        bool changed = key != null && key != _trackKey && !_suppressTrack;
        if (key != null && key != _trackKey)
        {
            Log.Info($"media: track changed in {snap.Track!.SourceAppName} (sessions={snap.Sessions.Count})");
            _trackKey = key;
        }
        _suppressTrack = false;
        Current = snap;
        Changed?.Invoke();
        if (changed) TrackChanged?.Invoke(snap.Track!);
    }
}
