//! Windows media sessions (SMTC) on a worker thread: track, artwork, accent color, commands.

use super::color::dominant;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, Result};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::*;
use windows::Media::Control::*;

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
    Quit,
}

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;
const PLAYING: GlobalSystemMediaTransportControlsSessionPlaybackStatus = GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

struct Subscribed {
    session: Session,
    tokens: (i64, i64, i64),
}

struct Worker {
    notify: Box<dyn Fn() + Send>,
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
        (self.notify)();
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
            Cmd::Refresh(_) | Cmd::Select(_) | Cmd::Quit => {}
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
                Ok(Cmd::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(cmd) => _ = self.apply(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // a restarted media service leaves the old proxy silent
                    if self.subs.is_empty() {
                        self.manager = None;
                    }
                    _ = self.refresh(false);
                }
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

/// Starts the worker; `notify` runs on the worker thread after every new snapshot. `Cmd::Quit` ends it.
pub fn start(notify: impl Fn() + Send + 'static) -> (mpsc::Sender<Cmd>, Arc<Mutex<Snapshot>>) {
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Mutex::new(Snapshot::default()));
    let worker = Worker {
        notify: Box::new(notify),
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
