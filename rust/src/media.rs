//! Windows media sessions (SMTC) on a worker thread, artwork, accent color, default-output meter and volume.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, Result};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::*;
use windows::Media::Control::*;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_MEDIA: u32 = WM_APP + 1;
pub const NEUTRAL: (u8, u8, u8) = (245, 245, 247);

const KNOWN: &[(&str, &str)] = &[
    ("spotify", "Spotify"),
    ("yandex.music", "Яндекс Музыка"),
    ("yandexmusic", "Яндекс Музыка"),
    ("yandex.desktop.music", "Яндекс Музыка"),
    ("yandex", "Яндекс Браузер"),
    ("applemusic", "Apple Music"),
    ("itunes", "iTunes"),
    ("zunemusic", "Медиаплеер"),
    ("zunevideo", "Кино и ТВ"),
    ("wmplayer", "Windows Media Player"),
    ("youtube-music", "YouTube Music"),
    ("youtubemusic", "YouTube Music"),
    ("msedge", "Edge"),
    ("chrome", "Chrome"),
    ("firefox", "Firefox"),
    ("308046b0af4a39cb", "Firefox"),
    ("opera", "Opera"),
    ("brave", "Brave"),
    ("vivaldi", "Vivaldi"),
    ("vlc", "VLC"),
    ("aimp", "AIMP"),
    ("foobar2000", "foobar2000"),
    ("musicbee", "MusicBee"),
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("deezer", "Deezer"),
    ("tidal", "TIDAL"),
    ("amazonmusic", "Amazon Music"),
    ("soundcloud", "SoundCloud"),
];

/// SMTC source app id (AUMID or exe name) to a name for the player chips.
pub fn app_name(id: &str) -> String {
    let id = id.trim();
    if id.is_empty() {
        return "Плеер".into();
    }
    let lower = id.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(needle, _)| lower.contains(needle)) {
        return (*name).into();
    }
    if let Some(bang) = id.find('!').filter(|b| *b > 0) {
        let family = &id[..bang];
        let family = family.split('_').next().unwrap_or(family);
        return family.rsplit('.').next().unwrap_or(family).into();
    }
    let file = id.rsplit(['\\', '/']).next().unwrap_or(id);
    file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).into()
}

fn to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        (g - b) / d % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (if h < 0.0 { h + 360.0 } else { h }, s.min(1.0), l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h / 60.0 % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    (byte(r + m), byte(g + m), byte(b + m))
}

/// Saturation-weighted color around the dominant hue, lightened to L >= 0.55. Near-gray images give `NEUTRAL`.
pub fn dominant(bgra: &[u8], w: usize, h: usize) -> (u8, u8, u8) {
    const BUCKETS: usize = 24;
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return NEUTRAL;
    }
    let (mut weight, mut sr, mut sg, mut sb) = ([0.0; BUCKETS], [0.0; BUCKETS], [0.0; BUCKETS], [0.0; BUCKETS]);
    let step = (((w * h) as f64 / 4096.0).sqrt() as usize).max(1);
    let mut sampled = 0usize;
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            if bgra[i + 3] < 128 {
                continue;
            }
            sampled += 1;
            let (b, g, r) = (bgra[i] as f64, bgra[i + 1] as f64, bgra[i + 2] as f64);
            let (hue, s, l) = to_hsl(r, g, b);
            if s < 0.2 || !(0.08..=0.95).contains(&l) {
                continue;
            }
            let k = (hue / 360.0 * BUCKETS as f64) as usize % BUCKETS;
            weight[k] += s;
            sr[k] += r * s;
            sg[k] += g * s;
            sb[k] += b * s;
        }
    }
    let total: f64 = weight.iter().sum();
    if sampled == 0 || total < sampled as f64 * 0.02 {
        return NEUTRAL;
    }
    let around = |k: usize| [(k + BUCKETS - 1) % BUCKETS, k, (k + 1) % BUCKETS];
    let best = (0..BUCKETS)
        .max_by(|a, b| {
            let sum = |k: usize| around(k).iter().map(|i| weight[*i]).sum::<f64>();
            sum(*a).total_cmp(&sum(*b))
        })
        .unwrap_or(0);
    let (mut wr, mut wg, mut wb, mut ws) = (0.0, 0.0, 0.0, 0.0);
    for k in around(best) {
        wr += sr[k];
        wg += sg[k];
        wb += sb[k];
        ws += weight[k];
    }
    let (hh, ss, ll) = to_hsl(wr / ws, wg / ws, wb / ws);
    from_hsl(hh, ss, ll.max(0.55))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
}

#[derive(Clone)]
pub struct Artwork {
    pub id: u64,
    pub bgra: Arc<Vec<u8>>,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub track: Option<Track>,
    pub playing: bool,
    pub position: Option<Duration>,
    pub duration: Option<Duration>,
    pub position_at: Option<Instant>,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_play_pause: bool,
    pub artwork: Option<Artwork>,
    pub accent: Option<(u8, u8, u8)>,
    pub sessions: Vec<(String, String)>,
    pub current: Option<String>,
    /// Bumps when the shown track changes: the island peeks.
    pub track_serial: u64,
}

impl Snapshot {
    /// Players report position only now and then, so it is extrapolated while playing.
    pub fn estimated_position(&self, now: Instant) -> Option<Duration> {
        let mut p = self.position?;
        if let (true, Some(at)) = (self.playing, self.position_at) {
            p += now.saturating_duration_since(at);
        }
        Some(self.duration.filter(|d| !d.is_zero()).map_or(p, |d| p.min(d)))
    }
}

pub enum Cmd {
    Refresh(bool),
    PlayPause,
    Next,
    Previous,
    Seek(Duration),
    Select(String),
}

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;
const PLAYING: GlobalSystemMediaTransportControlsSessionPlaybackStatus = GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

struct Subscribed {
    session: Session,
    tokens: (i64, i64, i64),
}

struct Worker {
    hwnd: isize,
    tx: mpsc::Sender<Cmd>,
    shared: Arc<Mutex<Snapshot>>,
    manager: Option<Manager>,
    subs: HashMap<String, Subscribed>,
    selected: Option<String>,
    shown: Option<String>,
    track: Option<Track>,
    artwork: Option<Artwork>,
    accent: Option<(u8, u8, u8)>,
    serial: u64,
    art_id: u64,
    timeline_start: Duration,
}

fn ticks(d: windows::Foundation::TimeSpan) -> Duration {
    Duration::from_nanos(d.Duration.max(0) as u64 * 100)
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).is_ok_and(|st| st == PLAYING)
}

fn first_non_empty(values: &[String]) -> String {
    values.iter().map(|v| v.trim()).find(|v| !v.is_empty()).unwrap_or("").to_string()
}

impl Worker {
    fn acquire(&mut self) -> Result<()> {
        let manager = Manager::RequestAsync()?.join()?;
        let tx = self.tx.clone();
        manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            _ = tx.send(Cmd::Refresh(true));
            Ok(())
        }))?;
        let tx = self.tx.clone();
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            _ = tx.send(Cmd::Refresh(true));
            Ok(())
        }))?;
        self.manager = Some(manager);
        Ok(())
    }

    fn sync_sessions(&mut self, manager: &Manager) -> Result<()> {
        let sessions = manager.GetSessions()?;
        let mut live = Vec::new();
        for s in sessions {
            let id = s.SourceAppUserModelId()?.to_string();
            live.push(id.clone());
            if self.subs.contains_key(&id) {
                continue;
            }
            let send = |props: bool| {
                let tx = self.tx.clone();
                move || {
                    _ = tx.send(Cmd::Refresh(props));
                }
            };
            let (a, b, c) = (send(true), send(false), send(false));
            let tokens = (
                s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    a();
                    Ok(())
                }))?,
                s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    b();
                    Ok(())
                }))?,
                s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    c();
                    Ok(())
                }))?,
            );
            self.subs.insert(id, Subscribed { session: s, tokens });
        }
        self.subs.retain(|id, sub| {
            let keep = live.contains(id);
            if !keep {
                _ = sub.session.RemoveMediaPropertiesChanged(sub.tokens.0);
                _ = sub.session.RemovePlaybackInfoChanged(sub.tokens.1);
                _ = sub.session.RemoveTimelinePropertiesChanged(sub.tokens.2);
            }
            keep
        });
        Ok(())
    }

    /// User's pick, then a playing session (Windows' current first), then Windows' current, then any.
    fn pick(&mut self, manager: &Manager) -> Option<String> {
        if self.selected.as_ref().is_some_and(|id| !self.subs.contains_key(id)) {
            self.selected = None;
        }
        if self.selected.is_some() {
            return self.selected.clone();
        }
        let current = manager.GetCurrentSession().ok().and_then(|s| s.SourceAppUserModelId().ok()).map(|h| h.to_string());
        if let Some(id) = current.as_ref().filter(|id| self.subs.get(*id).is_some_and(|s| is_playing(&s.session))) {
            return Some(id.clone());
        }
        let playing = self.subs.iter().find(|(_, s)| is_playing(&s.session)).map(|(id, _)| id.clone());
        playing.or(current.filter(|id| self.subs.contains_key(id))).or_else(|| self.subs.keys().next().cloned())
    }

    fn read_properties(&mut self, id: &str, s: &Session) -> Result<()> {
        let p = s.TryGetMediaPropertiesAsync()?.join()?;
        let text = |h: Result<HSTRING>| h.map(|v| v.to_string()).unwrap_or_default();
        let title = text(p.Title()).trim().to_string();
        let track = (!title.is_empty()).then(|| Track {
            title,
            artist: first_non_empty(&[text(p.Artist()), text(p.AlbumArtist())]),
            album: text(p.AlbumTitle()),
            app: app_name(id),
        });
        if track != self.track {
            self.serial += 1;
            self.track = track;
        }
        (self.artwork, self.accent) = (None, None);
        if let Ok(thumb) = p.Thumbnail() {
            if let Ok((art, accent)) = self.load_artwork(&thumb) {
                self.artwork = Some(art);
                self.accent = Some(accent);
            }
        }
        Ok(())
    }

    fn load_artwork(&mut self, thumb: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<(Artwork, (u8, u8, u8))> {
        let stream = thumb.OpenReadAsync()?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (w0, h0) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        let k = (240.0 / w0.max(1) as f64).min(1.0);
        let (w, h) = (((w0 as f64 * k) as u32).max(1), ((h0 as f64 * k) as u32).max(1));
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(w)?;
        transform.SetScaledHeight(h)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let data = pixels.DetachPixelData()?.to_vec();
        let accent = dominant(&data, w as usize, h as usize);
        self.art_id += 1;
        Ok((Artwork { id: self.art_id, bgra: Arc::new(data), w, h }, accent))
    }

    fn refresh(&mut self, props: bool) -> Result<()> {
        if self.manager.is_none() {
            self.acquire()?;
        }
        let manager = self.manager.clone().expect("acquired above");
        self.sync_sessions(&manager)?;
        let id = self.pick(&manager);
        let mut snap = Snapshot { sessions: self.subs.keys().map(|id| (id.clone(), app_name(id))).collect(), current: id.clone(), ..Default::default() };
        snap.sessions.sort();
        if let Some(session) = id.as_ref().and_then(|id| self.subs.get(id)).map(|s| s.session.clone()) {
            let id = id.expect("session found by id");
            if props || self.shown.as_ref() != Some(&id) {
                self.read_properties(&id, &session)?;
            }
            self.shown = Some(id);
            let info = session.GetPlaybackInfo()?;
            let c = info.Controls()?;
            snap.track = self.track.clone();
            snap.artwork = self.artwork.clone();
            snap.accent = self.accent;
            snap.playing = info.PlaybackStatus()? == PLAYING;
            snap.can_next = c.IsNextEnabled()?;
            snap.can_prev = c.IsPreviousEnabled()?;
            snap.can_play_pause = c.IsPlayPauseToggleEnabled()? || c.IsPlayEnabled()? || c.IsPauseEnabled()?;
            let tl = session.GetTimelineProperties()?;
            self.timeline_start = ticks(tl.StartTime()?);
            let (start, end) = (self.timeline_start, ticks(tl.EndTime()?));
            if end > start {
                snap.duration = Some(end - start);
                snap.position = Some(ticks(tl.Position()?).saturating_sub(start));
                // ponytail: position age taken as «now»; use LastUpdatedTime if the progress bar visibly lags
                snap.position_at = Some(Instant::now());
                snap.can_seek = c.IsPlaybackPositionEnabled()?;
            }
        } else {
            self.shown = None;
            self.track = None;
        }
        snap.track_serial = self.serial;
        *self.shared.lock().expect("media lock") = snap;
        unsafe { _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_MEDIA, WPARAM(0), LPARAM(0)) };
        Ok(())
    }

    fn command(&mut self, cmd: Cmd) -> Result<()> {
        let session = self.shown.as_ref().and_then(|id| self.subs.get(id)).map(|s| s.session.clone());
        let Some(s) = session else { return Ok(()) };
        match cmd {
            Cmd::PlayPause => _ = s.TryTogglePlayPauseAsync()?.join()?,
            Cmd::Next => _ = s.TrySkipNextAsync()?.join()?,
            Cmd::Previous => _ = s.TrySkipPreviousAsync()?.join()?,
            Cmd::Seek(p) => _ = s.TryChangePlaybackPositionAsync(((p + self.timeline_start).as_nanos() / 100) as i64)?.join()?,
            Cmd::Refresh(_) | Cmd::Select(_) => {}
        }
        Ok(())
    }

    fn run(mut self, rx: mpsc::Receiver<Cmd>) {
        _ = self.refresh(true);
        loop {
            match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(Cmd::Refresh(mut props)) => {
                    // a burst of events (one track change raises several) becomes one read
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Refresh(p) => props |= p,
                            other => _ = self.apply(other),
                        }
                    }
                    if self.refresh(props).is_err() {
                        self.manager = None;
                    }
                }
                Ok(cmd) => _ = self.apply(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // a restarted media service leaves the old proxy silent
                    if self.subs.is_empty() {
                        self.manager = None;
                    }
                    _ = self.refresh(false);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn apply(&mut self, cmd: Cmd) -> Result<()> {
        if let Cmd::Select(id) = cmd {
            self.selected = Some(id);
            return self.refresh(true);
        }
        self.command(cmd)
    }
}

pub fn start(hwnd: HWND) -> (mpsc::Sender<Cmd>, Arc<Mutex<Snapshot>>) {
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Mutex::new(Snapshot::default()));
    let worker = Worker {
        hwnd: hwnd.0 as isize,
        tx: tx.clone(),
        shared: shared.clone(),
        manager: None,
        subs: HashMap::new(),
        selected: None,
        shown: None,
        track: None,
        artwork: None,
        accent: None,
        serial: 0,
        art_id: 0,
        timeline_start: Duration::ZERO,
    };
    std::thread::spawn(move || worker.run(rx));
    (tx, shared)
}

/// Default output: peak level and master volume. Re-binds on demand so a changed default device is followed.
pub struct Audio {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
}

impl Audio {
    pub fn new() -> Self {
        let enumerator = unsafe {
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
        };
        let mut audio = Self { enumerator, meter: None, volume: None };
        audio.rebind();
        audio
    }

    pub fn rebind(&mut self) {
        let device = self.enumerator.as_ref().and_then(|e| unsafe { e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok() });
        self.meter = device.as_ref().and_then(|d| unsafe { d.Activate(CLSCTX_ALL, None).ok() });
        self.volume = device.as_ref().and_then(|d| unsafe { d.Activate(CLSCTX_ALL, None).ok() });
    }

    pub fn peak(&self) -> f64 {
        self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0) as f64
    }

    pub fn volume(&self) -> Option<(f32, bool)> {
        let v = self.volume.as_ref()?;
        unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names() {
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("Publisher.Cool_abc123!App"), "Cool");
        assert_eq!(app_name(r"C:\x\Player.exe"), "Player");
        assert_eq!(app_name("  "), "Плеер");
    }

    fn solid(b: u8, g: u8, r: u8) -> Vec<u8> {
        [b, g, r, 255].repeat(100)
    }

    #[test]
    fn dominant_keeps_hue_and_lightens() {
        let (r, g, b) = dominant(&solid(0, 0, 120), 10, 10);
        assert!(r > 200 && g < 60 && b < 60, "{r} {g} {b}");
    }

    #[test]
    fn dominant_gray_is_neutral() {
        assert_eq!(dominant(&solid(120, 120, 120), 10, 10), NEUTRAL);
        assert_eq!(dominant(&[], 0, 0), NEUTRAL);
    }

    #[test]
    fn position_is_extrapolated_only_while_playing_and_clamped() {
        let t = Instant::now();
        let mut s = Snapshot { position: Some(Duration::from_secs(10)), duration: Some(Duration::from_secs(12)), position_at: Some(t), playing: true, ..Default::default() };
        assert_eq!(s.estimated_position(t + Duration::from_secs(1)), Some(Duration::from_secs(11)));
        assert_eq!(s.estimated_position(t + Duration::from_secs(9)), Some(Duration::from_secs(12)));
        s.playing = false;
        assert_eq!(s.estimated_position(t + Duration::from_secs(1)), Some(Duration::from_secs(10)));
    }
}
