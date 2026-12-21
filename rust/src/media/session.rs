//! Windows media sessions (SMTC) on a worker thread: track, artwork, accent color, commands.

use super::color::dominant;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Ref, Result, HSTRING};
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
    match file.len().checked_sub(4) {
        Some(cut) if file.is_char_boundary(cut) && file[cut..].eq_ignore_ascii_case(".exe") => file[..cut].into(),
        _ => file.into(),
    }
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
    live: Arc<Mutex<Live>>,
}

/// What a session last said about itself. Written by its events, only read by the worker.
/// `GetPlaybackInfo` and `GetTimelineProperties` hand out an object that Windows replaces without a lock when the player
/// changes: a call from another thread at that moment frees it twice and takes the process down (0xc0000374). Inside the
/// event the replacement is already over, so these two are called there and nowhere else.
#[derive(Default)]
struct Live {
    info: Option<Info>,
    line: Option<Line>,
}

#[derive(Clone, Copy, Default)]
struct Info {
    playing: bool,
    next: bool,
    prev: bool,
    play_pause: bool,
    seek: bool,
}

#[derive(Clone, Copy)]
struct Line {
    start: Duration,
    end: Duration,
    position: Duration,
    at: Instant,
}

impl Info {
    fn read(s: &Session) -> Result<Self> {
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        Ok(Self {
            playing: info.PlaybackStatus()? == PLAYING,
            next: c.IsNextEnabled()?,
            prev: c.IsPreviousEnabled()?,
            play_pause: c.IsPlayPauseToggleEnabled()? || c.IsPlayEnabled()? || c.IsPauseEnabled()?,
            seek: c.IsPlaybackPositionEnabled()?,
        })
    }
}

impl Line {
    fn read(s: &Session) -> Result<Self> {
        let tl = s.GetTimelineProperties()?;
        // ponytail: position age taken as «now»; use LastUpdatedTime if the progress bar visibly lags
        Ok(Self { start: ticks(tl.StartTime()?), end: ticks(tl.EndTime()?), position: ticks(tl.Position()?), at: Instant::now() })
    }
}

impl Live {
    /// A pause or a resume need not come with a new position: the time played so far is kept, the pause is not counted.
    fn set_info(&mut self, info: Info, now: Instant) {
        let was = self.info.replace(info).is_some_and(|i| i.playing);
        if let (true, Some(line)) = (was != info.playing, &mut self.line) {
            if was {
                line.position += now.saturating_duration_since(line.at);
            }
            line.at = now;
        }
    }
}

fn lock(live: &Mutex<Live>) -> std::sync::MutexGuard<'_, Live> {
    live.lock().unwrap_or_else(|e| e.into_inner())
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

fn is_playing(s: &Subscribed) -> bool {
    lock(&s.live).info.is_some_and(|i| i.playing)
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
        let mut present = Vec::new();
        for s in sessions {
            let id = s.SourceAppUserModelId()?.to_string();
            present.push(id.clone());
            if self.subs.contains_key(&id) {
                continue;
            }
            let live = Arc::new(Mutex::new(Live::default()));
            let (a, b, c) = (self.tx.clone(), self.tx.clone(), self.tx.clone());
            let (on_info, on_line) = (live.clone(), live.clone());
            let tokens = (
                s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    _ = a.send(Cmd::Refresh(true));
                    Ok(())
                }))?,
                s.PlaybackInfoChanged(&TypedEventHandler::new(move |s: Ref<Session>, _| {
                    let info = Info::read(s.ok()?)?;
                    lock(&on_info).set_info(info, Instant::now());
                    _ = b.send(Cmd::Refresh(false));
                    Ok(())
                }))?,
                s.TimelinePropertiesChanged(&TypedEventHandler::new(move |s: Ref<Session>, _| {
                    let line = Line::read(s.ok()?)?;
                    lock(&on_line).line = Some(line);
                    _ = c.send(Cmd::Refresh(false));
                    Ok(())
                }))?,
            );
            // no event tells the state a session starts with: the one read outside an event, once per session
            let (info, line) = (Info::read(&s)?, Line::read(&s)?);
            let mut first = lock(&live);
            first.info.get_or_insert(info);
            first.line.get_or_insert(line);
            drop(first);
            self.subs.insert(id, Subscribed { session: s, tokens, live });
        }
        self.subs.retain(|id, sub| {
            let keep = present.contains(id);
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
        if let Some(id) = current.as_ref().filter(|id| self.subs.get(*id).is_some_and(|s| is_playing(s))) {
            return Some(id.clone());
        }
        let playing = self.subs.iter().find(|(_, s)| is_playing(s)).map(|(id, _)| id.clone());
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
        if let Some((session, live)) = id.as_ref().and_then(|id| self.subs.get(id)).map(|s| (s.session.clone(), s.live.clone())) {
            let id = id.expect("session found by id");
            if props || self.shown.as_ref() != Some(&id) {
                self.read_properties(&id, &session)?;
            }
            self.shown = Some(id);
            let (info, line) = {
                let live = lock(&live);
                (live.info.unwrap_or_default(), live.line)
            };
            snap.track = self.track.clone();
            snap.artwork = self.artwork.clone();
            snap.accent = self.accent;
            snap.playing = info.playing;
            snap.can_next = info.next;
            snap.can_prev = info.prev;
            snap.can_play_pause = info.play_pause;
            self.timeline_start = line.map_or(Duration::ZERO, |l| l.start);
            if let Some(l) = line.filter(|l| l.end > l.start) {
                snap.duration = Some(l.end - l.start);
                snap.position = Some(l.position.saturating_sub(l.start));
                snap.position_at = Some(l.at);
                snap.can_seek = info.seek;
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
    fn known_players_get_friendly_names() {
        for (id, name) in [
            ("Spotify.exe", "Spotify"),
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"),
            ("Chrome", "Chrome"),
            ("chrome.exe", "Chrome"),
            ("MSEdge", "Edge"),
            ("308046B0AF4A39CB", "Firefox"),
            ("firefox.exe", "Firefox"),
            ("A025C540.Yandex.Music_vfvw9svesycw6!App", "Яндекс Музыка"),
            ("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", "Apple Music"),
            ("vlc.exe", "VLC"),
            ("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "Медиаплеер"),
        ] {
            assert_eq!(app_name(id), name, "{id}");
        }
    }

    #[test]
    fn unknown_apps_fall_back_to_the_exe_or_package_name() {
        assert_eq!(app_name(r"C:\Apps\Some Tool\MyPlayer.exe"), "MyPlayer");
        assert_eq!(app_name("someplayer.exe"), "someplayer");
        assert_eq!(app_name("Contoso.CoolPlayer_abc123xyz!App"), "CoolPlayer");
        assert_eq!(app_name("Tool.Exe"), "Tool", "the extension is matched case-insensitively");
    }

    #[test]
    fn empty_id_gets_a_generic_name() {
        assert_eq!(app_name(""), "Плеер");
        assert_eq!(app_name("  "), "Плеер");
    }

    thread_local! { static T0: Instant = Instant::now() + Duration::from_secs(60); }

    fn at(seconds: f64) -> Instant {
        T0.with(|t| if seconds >= 0.0 { *t + Duration::from_secs_f64(seconds) } else { *t - Duration::from_secs_f64(-seconds) })
    }

    fn snap(playing: bool, position: Option<u64>, duration: Option<u64>) -> Snapshot {
        Snapshot { playing, position: position.map(Duration::from_secs), duration: duration.map(Duration::from_secs), position_at: Some(at(0.0)), ..Default::default() }
    }

    #[test]
    fn playing_extrapolates_from_the_last_update() {
        assert_eq!(snap(true, Some(10), Some(100)).estimated_position(at(5.0)), Some(Duration::from_secs(15)));
    }

    #[test]
    fn playing_clamps_to_the_duration() {
        assert_eq!(snap(true, Some(98), Some(100)).estimated_position(at(5.0)), Some(Duration::from_secs(100)));
    }

    #[test]
    fn paused_does_not_move() {
        assert_eq!(snap(false, Some(10), Some(100)).estimated_position(at(30.0)), Some(Duration::from_secs(10)));
    }

    #[test]
    fn clock_before_the_update_does_not_go_back() {
        assert_eq!(snap(true, Some(10), Some(100)).estimated_position(at(-3.0)), Some(Duration::from_secs(10)));
    }

    #[test]
    fn unknown_duration_extrapolates_without_clamp() {
        assert_eq!(snap(true, Some(10), None).estimated_position(at(60.0)), Some(Duration::from_secs(70)));
    }

    #[test]
    fn a_pause_keeps_the_played_time_and_is_not_counted_itself() {
        let (on, off) = (Info { playing: true, ..Default::default() }, Info::default());
        let line = Line { start: Duration::ZERO, end: Duration::from_secs(100), position: Duration::from_secs(10), at: at(0.0) };
        let mut live = Live { info: Some(on), line: Some(line) };
        live.set_info(on, at(3.0));
        assert_eq!(live.line.unwrap().at, at(0.0), "nothing changed");
        live.set_info(off, at(5.0));
        assert_eq!(live.line.unwrap().position, Duration::from_secs(15));
        live.set_info(on, at(60.0));
        assert_eq!((live.line.unwrap().position, live.line.unwrap().at), (Duration::from_secs(15), at(60.0)));
    }

    #[test]
    fn no_position_stays_unknown() {
        assert_eq!(snap(true, None, Some(100)).estimated_position(at(5.0)), None);
    }
}
