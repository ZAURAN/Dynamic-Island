using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Media;

public sealed class MediaModule : IFeatureModule
{
    public int Order => 10;
    public IIslandFeature Create(FeatureContext ctx) => new MediaFeature(ctx);
}

/// <summary>
/// «Музыка»: compact (artwork + equalizer), track-change peek, expanded player. State lives here; views
/// re-read it on <see cref="Changed"/> while loaded (see <see cref="MediaViews"/>). UI thread only.
/// </summary>
public sealed class MediaFeature : IIslandFeature
{
    public const string PeekKey = "media";
    static readonly TimeSpan PausedPresence = TimeSpan.FromMinutes(5);
    static readonly TimeSpan TrackPeek = TimeSpan.FromSeconds(3);

    readonly FeatureContext _ctx;
    readonly DispatcherTimer _pausedTimer;
    MediaService? _media;
    AudioService? _audio;
    DateTimeOffset? _pausedAt;
    bool _everPlayed, _chips;
    Demo? _demo;

    public MediaFeature(FeatureContext ctx)
    {
        _ctx = ctx;
        _pausedTimer = new DispatcherTimer(DispatcherPriority.Background, ctx.Ui) { Interval = PausedPresence };
        _pausedTimer.Tick += (_, _) => { _pausedTimer.Stop(); UpdatePresence(); };
    }

    /// <summary>What the views show.</summary>
    public MediaSnapshot Snapshot { get; private set; } = new();
    /// <summary>Last track seen this run — «Ничего не играет» shows it.</summary>
    public MediaTrack? LastTrack { get; private set; }
    /// <summary>Peak level source for the equalizer (0..1).</summary>
    public Func<float> Peak { get; private set; } = () => 0;
    public event Action? Changed;

    /// <summary>System output volume; null without a device. The demo shows a fixed level and never touches the real one.</summary>
    public (float Level, bool Muted)? Volume => _demo != null ? (0.6f, false) : _audio?.ReadVolume();
    public void SetVolume(float level) { if (_demo == null) _audio?.SetVolume(level); }
    public void ToggleMute() { if (_demo == null) _audio?.ToggleMute(); }
    void OnVolumeChanged(float level, bool muted) => Changed?.Invoke();

    public ActivityKind Kind => ActivityKind.Media;
    public string Title => "Музыка";
    public string Glyph => "";
    public bool HasExpandedPage => true;
    public double CompactContentWidth => 240;
    public double ExpandedPageHeight => _chips ? MediaViews.PageHeight + MediaViews.ChipsHeight : MediaViews.PageHeight;

    public FrameworkElement CreateCompactLeft() => MediaViews.CompactArtwork(this);
    public FrameworkElement CreateCompactRight() => MediaViews.CompactEqualizer(this);
    public FrameworkElement CreatePeek(PeekRequest request) => MediaViews.Peek(this);
    public FrameworkElement? CreateExpandedPage() => MediaViews.Page(this);
    public FrameworkElement CreateBubbleIcon() => MediaViews.BubbleIcon(this);

    public void Start()
    {
        _media ??= new MediaService(_ctx.Ui);
        _media.Changed += OnMediaChanged;
        _media.TrackChanged += OnTrackChanged;
        _media.Start();
        _audio = _ctx.Services.Get(() => new AudioService(_ctx.Ui));
        _audio.Start();
        _audio.VolumeChanged += OnVolumeChanged;
        Peak = _audio.ReadPeak;
    }

    readonly List<DispatcherTimer> _demoTimers = [];   // demo only: repeating fake track peeks, stopped with the feature

    public void Stop()
    {
        foreach (var t in _demoTimers) t.Stop();
        _demoTimers.Clear();
        if (_media != null)
        {
            _media.Changed -= OnMediaChanged;
            _media.TrackChanged -= OnTrackChanged;
            _media.Stop();
        }
        if (_audio != null) _audio.VolumeChanged -= OnVolumeChanged;
        _audio?.Stop();
        Peak = () => 0;
        _pausedTimer.Stop();
        _ctx.Hub.DismissPeek(PeekKey);
        Apply(new MediaSnapshot());
        _ctx.Hub.SetPresence(Kind, 0);
    }

    // ───────────────────────── commands (views) ─────────────────────────

    public void PlayPause()
    {
        if (_demo != null) { _demo.PlayPause(); return; }
        if (_media != null) _ = _media.PlayPauseAsync();
    }

    public void Next()
    {
        if (_demo != null) { _demo.Skip(+1); return; }
        if (_media != null) _ = _media.NextAsync();
    }

    public void Previous()
    {
        if (_demo != null) { _demo.Skip(-1); return; }
        if (_media != null) _ = _media.PreviousAsync();
    }

    /// <summary>Seek to a fraction of the duration (progress bar release).</summary>
    public void Seek(double fraction)
    {
        if (!Snapshot.CanSeek || Snapshot.Duration is not { } d) return;
        var p = TimeSpan.FromTicks((long)(d.Ticks * Math.Clamp(fraction, 0, 1)));
        if (_demo != null) { _demo.Seek(p); return; }
        if (_media != null) _ = _media.SeekAsync(p);
    }

    public void SelectSession(string id)
    {
        if (_demo != null) { _demo.Select(id); return; }
        _media?.SelectSession(id);
    }

    // ───────────────────────── state ─────────────────────────

    void OnMediaChanged() => Apply(_media!.Current);

    void OnTrackChanged(MediaTrack t) => PeekTrack();

    /// <summary>
    /// One coalescing key (and one request instance) for every media peek: rapid skips restart the shown
    /// peek's 3 s instead of queueing; the live peek view shows the new track by itself.
    /// </summary>
    void PeekTrack() => _ctx.Hub.RequestPeek(_trackPeek ??= new PeekRequest(Kind, PeekKey, TrackPeek, false, Priorities.MediaPlaying, null));

    PeekRequest? _trackPeek;

    void Apply(MediaSnapshot s)
    {
        Snapshot = s;
        if (s.Track != null) LastTrack = s.Track;
        UpdatePresence();
        bool chips = s.Sessions.Count > 1;
        if (chips != _chips)
        {
            _chips = chips;
            _ctx.Island?.RequestLayout();
        }
        Changed?.Invoke();
    }

    /// <summary>Playing → MediaPlaying; paused after playing → MediaPaused for 5 min; otherwise gone.</summary>
    void UpdatePresence()
    {
        var s = Snapshot;
        int priority = Priorities.None;
        if (s.Track != null && s.IsPlaying)
        {
            _everPlayed = true;
            _pausedAt = null;
            _pausedTimer.Stop();
            priority = Priorities.MediaPlaying;
        }
        else if (s.Track != null && _everPlayed)
        {
            var now = DateTimeOffset.Now;
            if (_pausedAt == null)
            {
                _pausedAt = now;
                _pausedTimer.Stop();
                _pausedTimer.Start();
            }
            if (now - _pausedAt < PausedPresence) priority = Priorities.MediaPaused;
        }
        _ctx.Hub.SetPresence(Kind, priority);
    }

    // ───────────────────────── demo ─────────────────────────

    public void ApplyDemo(string scenario)
    {
        if (scenario is not ("media" or "media-peek" or "media-expanded")) return;
        _demo = new Demo(this, sessions: scenario == "media-expanded" ? 2 : 1);
        var started = DateTimeOffset.Now;
        Peak = () => Demo.FakePeak(DateTimeOffset.Now - started);
        _demo.Publish();
        if (scenario == "media-peek")
        {
            PeekTrack();
            Every(TimeSpan.FromSeconds(5), PeekTrack);
        }
        if (scenario == "media-expanded" && _ctx.Island is { } island)
        {
            island.ExpandTo(Kind);
            island.SetPinned(true);
        }
        MediaViews.LogEqualizerFps(_ctx.Ui);
    }

    void Every(TimeSpan interval, Action action)
    {
        var t = new DispatcherTimer(DispatcherPriority.Normal, _ctx.Ui) { Interval = interval };
        t.Tick += (_, _) => action();
        t.Start();
        _demoTimers.Add(t);
    }

    /// <summary>Fake player for <c>--demo media*</c>: generated artworks, working buttons and seek.</summary>
    sealed class Demo
    {
        static readonly (string Title, string Artist, string Album, Color A, Color B)[] Tracks =
        [
            ("Полночный экспресс", "Неоновые сны", "Демо-альбом", Color.FromRgb(0xFF, 0x5E, 0x62), Color.FromRgb(0x7B, 0x2F, 0xF7)),
            ("Северное сияние", "Тихий океан", "Демо-альбом", Color.FromRgb(0x00, 0x9F, 0xFD), Color.FromRgb(0x2A, 0x2A, 0x72)),
            ("Янтарный вечер", "Город огней", "Демо-сингл", Color.FromRgb(0xF7, 0x97, 0x1E), Color.FromRgb(0xD3, 0x1A, 0x5A)),
        ];
        static readonly MediaSessionInfo[] AllSessions = [new("Spotify.exe", "Spotify"), new("Chrome", "Chrome")];

        readonly MediaFeature _f;
        readonly int _sessions;
        readonly BitmapSource?[] _art = new BitmapSource?[Tracks.Length];
        int _index;
        string _current = AllSessions[0].Id;
        bool _playing = true;
        TimeSpan _position = TimeSpan.FromSeconds(72);
        DateTimeOffset _at = DateTimeOffset.Now;

        public Demo(MediaFeature f, int sessions) { _f = f; _sessions = sessions; }

        static readonly TimeSpan Duration = TimeSpan.FromSeconds(208);

        public void Publish()
        {
            var t = Tracks[_index];
            var art = _art[_index] ??= Artwork(t.A, t.B);
            _f.Apply(new MediaSnapshot
            {
                Track = new MediaTrack(t.Title, t.Artist, t.Album, _current, AllSessions.First(s => s.Id == _current).AppName),
                IsPlaying = _playing, Position = _position, PositionAt = _at, Duration = Duration,
                CanSeek = true, CanNext = true, CanPrevious = true, CanPlayPause = true,
                Artwork = art, Accent = MediaService.Accent(art),
                Sessions = AllSessions.Take(_sessions).ToList(), CurrentSessionId = _current,
            });
        }

        void Freeze() { _position = _f.Snapshot.EstimatedPosition(DateTimeOffset.Now) ?? TimeSpan.Zero; _at = DateTimeOffset.Now; }

        public void PlayPause() { Freeze(); _playing = !_playing; Publish(); }

        public void Skip(int delta)
        {
            _index = (_index + delta + Tracks.Length) % Tracks.Length;
            _position = TimeSpan.Zero;
            _at = DateTimeOffset.Now;
            Publish();
            _f.PeekTrack();
        }

        public void Seek(TimeSpan p) { _position = p; _at = DateTimeOffset.Now; Publish(); }

        public void Select(string id) { Freeze(); _current = id; _index = (_index + 1) % Tracks.Length; Publish(); }

        /// <summary>Music-like level: beat pulses on a slow swell, a bit of noise.</summary>
        public static float FakePeak(TimeSpan t)
        {
            double s = t.TotalSeconds;
            double beat = Math.Pow(Math.Max(0, Math.Sin(s * Math.PI * 2 * 1.9)), 3);
            double swell = 0.55 + 0.35 * Math.Sin(s * 0.7);
            return (float)Math.Clamp(0.15 + 0.6 * beat * swell + 0.15 * Random.Shared.NextDouble(), 0, 1);
        }

        static BitmapSource Artwork(Color a, Color b)
        {
            const int size = 240;
            var dv = new DrawingVisual();
            using (var dc = dv.RenderOpen())
            {
                dc.DrawRectangle(new LinearGradientBrush(a, b, 45), null, new Rect(0, 0, size, size));
                dc.DrawEllipse(new SolidColorBrush(Color.FromArgb(0x55, 0xFF, 0xFF, 0xFF)), null, new Point(size * 0.68, size * 0.34), size * 0.2, size * 0.2);
                dc.DrawEllipse(new SolidColorBrush(Color.FromArgb(0x40, 0, 0, 0)), null, new Point(size * 0.3, size * 0.78), size * 0.32, size * 0.32);
            }
            var rtb = new RenderTargetBitmap(size, size, 96, 96, PixelFormats.Pbgra32);
            rtb.Render(dv);
            rtb.Freeze();
            return rtb;
        }
    }
}
