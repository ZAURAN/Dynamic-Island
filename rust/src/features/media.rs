//! Музыка: the playing track from Windows media sessions — artwork and equalizer in compact, the new track in a peek,
//! the player in the expanded page (C# `MediaModule`, `MediaViews`).

use super::volume::VolumeFeature;
use super::{priority, Area, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::media::audio::{self, Audio, OnChange};
use crate::media::color::{dominant, NEUTRAL};
use crate::media::session::{self, Artwork, Cmd, Snapshot, Track};
use crate::ui::render::{Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, BUTTON_FILL, BUTTON_FILL_ON, SECONDARY, WHITE};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub const PAGE_H: f64 = 120.0;
pub const CHIPS_H: f64 = 40.0;
const COMPACT_PADDING: f64 = 12.0;
const PEEK_PADDING: f64 = 18.0;
const PAUSED_PRESENCE: Duration = Duration::from_secs(300);
const TRACK_PEEK: Duration = Duration::from_secs(3);
/// The demo shows this level and never touches the real one (C# `MediaFeature.Volume`).
const DEMO_VOLUME: (f32, bool) = (0.6, false);

const ICON_NOTE: &str = "\u{EC4F}";
/// C# `IslandIcons` vector paths on a 24×24 grid, made absolute for `Draw::path`.
const NOTE: &str = "M 8 18 L 8 6.3 C 8 5.8 8.3 5.4 8.8 5.3 L 18.8 3.2 C 19.4 3.1 20 3.6 20 4.2 L 20 16 L 18 16 L 18 8.1 L 10 9.8 L 10 18 Z M 4 18 C 4 16.343 5.343 15 7 15 C 8.657 15 10 16.343 10 18 C 10 19.657 8.657 21 7 21 C 5.343 21 4 19.657 4 18 Z M 14 16 C 14 14.343 15.343 13 17 13 C 18.657 13 20 14.343 20 16 C 20 17.657 18.657 19 17 19 C 15.343 19 14 17.657 14 16 Z";
const PLAY: &str = "M 7 5.2 C 7 4 8.3 3.3 9.3 3.9 L 20.3 10.7 C 21.3 11.3 21.3 12.7 20.3 13.3 L 9.3 20.1 C 8.3 20.7 7 20 7 18.8 Z";
const PREV: &str = "M 20 5.7 C 20 4.5 18.7 3.8 17.7 4.4 L 7.5 10.7 C 6.5 11.3 6.5 12.7 7.5 13.3 L 17.7 19.6 C 18.7 20.2 20 19.5 20 18.3 Z";
const NEXT: &str = "M 4 5.7 C 4 4.5 5.3 3.8 6.3 4.4 L 16.5 10.7 C 17.5 11.3 17.5 12.7 16.5 13.3 L 6.3 19.6 C 5.3 20.2 4 19.5 4 18.3 Z";
const SPEAKER: &str = "M 3 9 L 3 15 L 7 15 L 12 20 L 12 4 L 7 9 Z M 16.5 12 C 16.5 10.23 15.48 8.71 14 7.97 L 14 16.02 C 15.48 15.29 16.5 13.77 16.5 12 Z M 14 3.23 L 14 5.29 C 16.89 6.15 19 8.83 19 12 C 19 15.17 16.89 17.85 14 18.71 L 14 20.77 C 18.01 19.86 21 16.28 21 12 C 21 7.72 18.01 4.14 14 3.23 Z";
const SPEAKER_MUTED: &str = "M 16.5 12 C 16.5 10.23 15.48 8.71 14 7.97 L 14 10.18 L 16.45 12.63 C 16.48 12.43 16.5 12.22 16.5 12 Z M 19 12 C 19 12.94 18.8 13.82 18.46 14.64 L 19.97 16.15 C 20.63 14.91 21 13.5 21 12 C 21 7.72 18.01 4.14 14 3.23 L 14 5.29 C 16.89 6.15 19 8.83 19 12 Z M 4.27 3 L 3 4.27 L 7.73 9 L 3 9 L 3 15 L 7 15 L 12 20 L 12 13.27 L 16.25 17.52 C 15.58 18.04 14.83 18.45 14 18.7 L 14 20.76 C 15.38 20.45 16.63 19.81 17.69 18.95 L 19.73 21 L 21 19.73 L 12 10.73 L 4.27 3 Z M 12 4 L 9.91 6.09 L 12 8.18 L 12 4 Z";

/// The default output device, shared with the volume HUD; its change notifications go to `VolumeFeature::on_volume`.
pub type SharedAudio = Rc<RefCell<Audio>>;

pub fn shared_audio(ctx: &FeatureCtx) -> SharedAudio {
    ctx.service(|| {
        let poster = ctx.poster();
        let on_change: OnChange = Arc::new(move |level, muted, own| poster.post_feature::<VolumeFeature>(move |f, _| f.on_volume(level, muted, own)));
        RefCell::new(Audio::new(Some(on_change)))
    })
}

/// 4 bars, 3..16 DIP, driven by the real peak level, one step per 30 Hz tick.
struct Equalizer {
    h: [f64; 4],
    opacity: f64,
    started: Instant,
}

impl Equalizer {
    const OMEGA: [f64; 4] = [7.3, 9.1, 5.9, 8.4];
    const PHASE: [f64; 4] = [0.0, 1.7, 3.1, 4.6];
    const GAIN: [f64; 4] = [0.9, 1.2, 1.0, 0.8];
    const ATTACK: [f64; 4] = [0.6, 0.5, 0.55, 0.45];
    const RELEASE: [f64; 4] = [0.22, 0.3, 0.18, 0.26];
    const MIN: f64 = 3.0;
    const MAX: f64 = 16.0;

    fn new() -> Self {
        Self { h: [Self::MIN; 4], opacity: 0.4, started: Instant::now() }
    }

    /// Already playing when shown: bars at 40 %, full opacity (C# `Equalizer` constructor).
    fn playing() -> Self {
        Self { h: [Self::MIN + (Self::MAX - Self::MIN) * 0.4; 4], opacity: 1.0, started: Instant::now() }
    }

    /// True while bars still move.
    fn step(&mut self, playing: bool, peak: f64) -> bool {
        let t = self.started.elapsed().as_secs_f64();
        let level = if playing { peak.clamp(0.0, 1.0).sqrt().max(0.12) } else { 0.0 };
        let mut moving = false;
        for i in 0..4 {
            let target = if playing { Self::MIN + (Self::MAX - Self::MIN) * (level * Self::GAIN[i] * (0.55 + 0.45 * (t * Self::OMEGA[i] + Self::PHASE[i]).sin())).clamp(0.0, 1.0) } else { Self::MIN };
            let k = if target > self.h[i] { Self::ATTACK[i] } else { Self::RELEASE[i] };
            let h = self.h[i] + (target - self.h[i]) * k;
            moving |= (h - self.h[i]).abs() > 0.02;
            self.h[i] = h;
        }
        let to = if playing { 1.0 } else { 0.4 };
        self.opacity += (to - self.opacity) * 0.25;
        moving |= (to - self.opacity).abs() > 0.01;
        if !playing && !moving {
            self.h = [Self::MIN; 4];
            self.opacity = 0.4;
        }
        playing || moving
    }
}

/// Playing → «playing»; paused after playing → «paused» for 5 minutes; no track (session gone) or never played → none.
#[derive(Default)]
pub struct Presence {
    ever_played: bool,
    paused_at: Option<Instant>,
}

impl Presence {
    pub fn update(&mut self, has_track: bool, playing: bool, now: Instant) -> i32 {
        if has_track && playing {
            self.ever_played = true;
            self.paused_at = None;
            priority::MEDIA_PLAYING
        } else if has_track && self.ever_played {
            let since = *self.paused_at.get_or_insert(now);
            if now - since < PAUSED_PRESENCE { priority::MEDIA_PAUSED } else { 0 }
        } else {
            0
        }
    }
}

/// Title and subtitle of the page: the track, or «Ничего не играет» with the last track of this run.
pub fn page_texts(track: Option<&Track>, last: Option<&Track>) -> (String, String) {
    match (track, last) {
        (Some(t), _) => (t.title.clone(), [t.artist.as_str(), t.album.as_str()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")),
        (None, Some(l)) => ("Ничего не играет".into(), format!("{} · {}", l.title, l.artist).trim_end_matches([' ', '·']).to_string()),
        (None, None) => ("Ничего не играет".into(), "Включите музыку в любом плеере".into()),
    }
}

/// Where along `bar` the pointer is, 0..1.
pub fn fraction_at(x: f64, bar: Rect) -> f64 {
    if bar.w <= 0.0 {
        return 0.0;
    }
    ((x - bar.x) / bar.w).clamp(0.0, 1.0)
}

/// Geometry of the expanded media page (local to the page rect), shared by drawing and clicks.
pub struct PageLayout {
    pub art: Rect,
    pub title: Rect,
    pub subtitle: Rect,
    /// The seek bar (4 DIP); clicks hit 14 DIP around it.
    pub bar: Rect,
    pub elapsed: Rect,
    pub prev: Rect,
    pub play: Rect,
    pub next: Rect,
    /// «Без звука» button, 28×28, left of the volume slider.
    pub mute: Rect,
    /// Volume slider, 72 DIP wide, 4 DIP thick.
    pub volume: Rect,
    /// Mute + slider: the wheel works here.
    pub volume_panel: Rect,
    pub chips_y: f64,
    pub left: f64,
}

/// A 14 DIP tall hit area around a thin bar (C# `ProgressBarSlim`).
fn hit(bar: Rect) -> Rect {
    Rect { y: bar.cy() - 7.0, h: 14.0, ..bar }
}

pub fn page_layout(r: Rect) -> PageLayout {
    let (left, top) = (r.x, r.y);
    let col = left + 104.0 + 18.0;
    let col_w = r.w - 104.0 - 18.0;
    let controls_cy = top + 78.0 + 21.0;
    let button = |x: f64, size: f64| Rect { x, y: controls_cy - size / 2.0, w: size, h: size };
    let row = col + (col_w - 162.0) / 2.0;
    let right = col + col_w;
    PageLayout {
        art: Rect { x: left, y: top + 4.0, w: 104.0, h: 104.0 },
        title: Rect { x: col, y: top, w: col_w, h: 24.0 },
        subtitle: Rect { x: col, y: top + 24.0, w: col_w, h: 18.0 },
        bar: Rect { x: col, y: top + 48.0, w: col_w, h: 4.0 },
        elapsed: Rect { x: col, y: top + 59.0, w: col_w, h: 15.0 },
        prev: button(row + 8.0, 36.0),
        play: button(row + 60.0, 42.0),
        next: button(row + 118.0, 36.0),
        mute: button(right - 72.0 - 4.0 - 28.0, 28.0),
        volume: Rect { x: right - 72.0, y: controls_cy - 2.0, w: 72.0, h: 4.0 },
        volume_panel: Rect { x: right - 104.0, y: controls_cy - 14.0, w: 104.0, h: 28.0 },
        chips_y: top + PAGE_H + CHIPS_H - 26.0,
        left,
    }
}

fn time(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A 24-grid path centered in `r` at `size`.
fn glyph(d: &Draw, path: &str, r: Rect, size: f64, c: Rgba) {
    d.path(path, (r.x + r.w / 2.0, r.cy()), size, 0.0, c);
}

/// A rounded bar given on the 24 grid, drawn like `glyph`.
fn glyph_bar(d: &Draw, r: Rect, size: f64, (x, y, w, h, radius): (f64, f64, f64, f64, f64), c: Rgba) {
    let k = size / 24.0;
    let (ox, oy) = (r.x + r.w / 2.0 - 12.0 * k, r.cy() - 12.0 * k);
    d.round(Rect { x: ox + x * k, y: oy + y * k, w: w * k, h: h * k }, radius * k, c);
}

/// The page's press-and-drag: seeking shows the dragged position until release; the volume applies at once.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Seek(f64),
    Volume,
}

pub struct MediaFeature {
    ctx: FeatureCtx,
    tx: Option<mpsc::Sender<Cmd>>,
    shared: Option<Arc<Mutex<Snapshot>>>,
    snap: Snapshot,
    /// Last track seen this run — «Ничего не играет» shows it.
    last_track: Option<Track>,
    audio: Option<SharedAudio>,
    eq: Equalizer,
    eq_live: bool,
    presence: Presence,
    serial: u64,
    page: Rect,
    chips: Vec<Rect>,
    shown_second: Option<u64>,
    drag: Option<Drag>,
    demo: bool,
}

impl MediaFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self {
            ctx: ctx.clone(),
            tx: None,
            shared: None,
            snap: Snapshot::default(),
            last_track: None,
            audio: None,
            eq: Equalizer::new(),
            eq_live: false,
            presence: Presence::default(),
            serial: 0,
            page: Rect::default(),
            chips: Vec::new(),
            shown_second: None,
            drag: None,
            demo: false,
        }
    }

    /// A new snapshot from the session worker.
    fn on_snapshot(&mut self) {
        let Some(shared) = &self.shared else { return };
        self.snap = shared.lock().expect("media lock").clone();
        if self.snap.track.is_some() {
            self.last_track = self.snap.track.clone();
        }
        self.update_presence();
        if self.snap.track_serial != self.serial {
            self.serial = self.snap.track_serial;
            if self.snap.track.is_some() {
                self.peek();
            }
        }
        self.ctx.hub().redraw();
    }

    fn peek(&self) {
        self.ctx.hub().request_peek(PeekRequest { kind: Kind::Media, key: "media".into(), duration: TRACK_PEEK, sticky: false, priority: priority::MEDIA_PLAYING, payload: PeekPayload::none() });
    }

    fn update_presence(&mut self) {
        let p = self.presence.update(self.snap.track.is_some(), self.snap.playing, Instant::now());
        if self.ctx.hub().presence(Kind::Media) != p {
            self.ctx.hub().set_presence(Kind::Media, p);
        }
    }

    fn accent(&self) -> Rgba {
        let (r, g, b) = self.snap.track.as_ref().and(self.snap.accent).unwrap_or(NEUTRAL);
        (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }

    /// System output volume; None without a device. The demo shows a fixed level.
    fn volume(&self) -> Option<(f32, bool)> {
        if self.demo {
            return Some(DEMO_VOLUME);
        }
        self.audio.as_ref()?.borrow().volume()
    }

    fn set_volume(&self, level: f32) {
        if let (false, Some(a)) = (self.demo, &self.audio) {
            a.borrow().set_volume(level);
        }
        self.ctx.hub().redraw();
    }

    /// Center-cropped, rounded; no artwork draws a note on gray.
    fn artwork(&self, d: &Draw, r: Rect, radius: f64) {
        match self.snap.track.as_ref().and(self.snap.artwork.as_ref()) {
            Some(a) => d.image(a.id, &a.bgra, a.w, a.h, r, radius),
            None => {
                d.round(r, radius, BUTTON_FILL);
                glyph(d, NOTE, r, (r.w * 0.46).round(), SECONDARY);
            }
        }
    }

    fn equalizer(&self, d: &mut Draw, right: f64, cy: f64) {
        const W: f64 = 3.0;
        let c = self.accent();
        let alpha = d.alpha;
        d.alpha = alpha * self.eq.opacity as f32;
        for (i, h) in self.eq.h.iter().enumerate() {
            d.round(Rect { x: right - 18.0 + i as f64 * 5.0, y: cy - h / 2.0, w: W, h: *h }, W / 2.0, c);
        }
        d.alpha = alpha;
    }

    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            _ = tx.send(cmd);
        }
    }

    fn seekable(&self) -> bool {
        self.snap.track.is_some() && self.snap.can_seek && self.snap.duration.is_some_and(|d| !d.is_zero())
    }

    /// Press on the page: starts a seek or volume drag.
    fn press_page(&mut self, x: f64, y: f64) -> bool {
        let l = page_layout(self.page);
        if hit(l.bar).contains(x, y) && self.seekable() {
            self.drag = Some(Drag::Seek(fraction_at(x, l.bar)));
        } else if hit(l.volume).contains(x, y) && self.volume().is_some() {
            self.drag = Some(Drag::Volume);
            self.set_volume(fraction_at(x, l.volume) as f32);
        } else {
            return false;
        }
        self.ctx.hub().redraw();
        true
    }

    fn drag_to(&mut self, x: f64) {
        let l = page_layout(self.page);
        match self.drag {
            Some(Drag::Seek(_)) => self.drag = Some(Drag::Seek(fraction_at(x, l.bar))),
            Some(Drag::Volume) => self.set_volume(fraction_at(x, l.volume) as f32),
            None => return,
        }
        self.ctx.hub().redraw();
    }

    fn release_page(&mut self, x: f64, y: f64) {
        if let Some(drag) = self.drag.take() {
            self.drag_to(x);
            if let (Drag::Seek(_), Some(d)) = (drag, self.snap.duration) {
                self.send(Cmd::Seek(d.mul_f64(fraction_at(x, page_layout(self.page).bar))));
            }
            self.ctx.hub().redraw();
            return;
        }
        let m = &self.snap;
        let l = page_layout(self.page);
        let cmd = if l.prev.contains(x, y) && m.track.is_some() && m.can_prev {
            Some(Cmd::Previous)
        } else if l.play.contains(x, y) && m.can_play_pause {
            Some(Cmd::PlayPause)
        } else if l.next.contains(x, y) && m.track.is_some() && m.can_next {
            Some(Cmd::Next)
        } else if l.mute.contains(x, y) && self.volume().is_some() {
            if let (false, Some(a)) = (self.demo, &self.audio) {
                a.borrow().toggle_mute();
            }
            None
        } else {
            let chip = self.chips.iter().position(|r| r.contains(x, y)).and_then(|i| m.sessions.get(i));
            chip.filter(|s| m.current.as_ref() != Some(&s.0)).map(|s| Cmd::Select(s.0.clone()))
        };
        if let Some(cmd) = cmd {
            self.send(cmd);
        }
    }

    /// C# demo player look: three tracks with generated covers; `sessions` 1 or 2 chips.
    fn demo_snapshot(sessions: usize) -> Snapshot {
        let art = demo_artwork((0x2F, 0x70, 0xBB), (0x2F, 0x70, 0xBB)); // flat: the island draws no gradients
        let accent = dominant(&art.bgra, art.w as usize, art.h as usize);
        let all = [("Spotify.exe".to_string(), "Spotify".to_string()), ("Chrome".to_string(), "Chrome".to_string())];
        Snapshot {
            track: Some(Track { title: "Полночный экспресс".into(), artist: "Неоновые сны".into(), album: "Демо-альбом".into(), app: "Spotify".into() }),
            playing: true,
            position: Some(Duration::from_secs(72)),
            duration: Some(Duration::from_secs(208)),
            position_at: Some(Instant::now()),
            can_seek: true,
            can_next: true,
            can_prev: true,
            can_play_pause: true,
            artwork: Some(art),
            accent: Some(accent),
            sessions: all[..sessions].to_vec(),
            current: Some(all[0].0.clone()),
            track_serial: 1,
        }
    }
}

/// A 240 px cover: a 45° gradient `a`→`b`, a light circle top-right and a dark one bottom-left (C# `Demo.Artwork`).
fn demo_artwork(a: (u8, u8, u8), b: (u8, u8, u8)) -> Artwork {
    const SIZE: usize = 240;
    let s = SIZE as f64;
    let mix = |x: u8, y: u8, t: f64| x as f64 + (y as f64 - x as f64) * t;
    let mut px = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            let t = ((fx + fy) / s * std::f64::consts::FRAC_1_SQRT_2).min(1.0);
            let mut c = [mix(a.0, b.0, t), mix(a.1, b.1, t), mix(a.2, b.2, t)];
            for (cx, cy, r, over, alpha) in [(0.68, 0.34, 0.2, 255.0, 0x55 as f64 / 255.0), (0.3, 0.78, 0.32, 0.0, 0x40 as f64 / 255.0)] {
                let edge = (r * s - ((fx - cx * s).powi(2) + (fy - cy * s).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0);
                let k = alpha * edge;
                c = c.map(|v| v + (over - v) * k);
            }
            px.extend_from_slice(&[c[2].round() as u8, c[1].round() as u8, c[0].round() as u8, 255]);
        }
    }
    Artwork { id: 1, bgra: Arc::new(px), w: SIZE as u32, h: SIZE as u32 }
}

/// Music-like level for the demo equalizer: beat pulses on a slow swell, a little jitter.
fn fake_peak(s: f64) -> f64 {
    let beat = (s * std::f64::consts::TAU * 1.9).sin().max(0.0).powi(3);
    let swell = 0.55 + 0.35 * (s * 0.7).sin();
    let jitter = ((s * 12.9898).sin() * 43758.5453).fract().abs();
    (0.15 + 0.6 * beat * swell + 0.15 * jitter).clamp(0.0, 1.0)
}

impl Feature for MediaFeature {
    fn kind(&self) -> Kind {
        Kind::Media
    }

    fn title(&self) -> &'static str {
        "Музыка"
    }

    fn glyph(&self) -> &'static str {
        ICON_NOTE
    }

    fn has_page(&self) -> bool {
        true
    }

    fn compact_width(&self) -> f64 {
        140.0
    }

    fn page_height(&self) -> f64 {
        PAGE_H + if self.snap.sessions.len() > 1 { CHIPS_H } else { 0.0 }
    }

    fn draw_compact(&mut self, d: &mut Draw, left: Rect, right: Rect) {
        let cy = left.cy();
        self.artwork(d, Rect { x: left.x + COMPACT_PADDING, y: cy - 11.0, w: 22.0, h: 22.0 }, 6.0);
        self.equalizer(d, right.right() - COMPACT_PADDING, cy);
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, _payload: &PeekPayload) {
        let cy = r.cy();
        self.artwork(d, Rect { x: r.x + PEEK_PADDING, y: cy - 22.0, w: 44.0, h: 44.0 }, 10.0);
        let x = r.x + PEEK_PADDING + 44.0 + 12.0;
        let w = r.right() - PEEK_PADDING - 18.0 - 10.0 - x;
        if let Some(t) = self.snap.track.as_ref().or(self.last_track.as_ref()) {
            let has_artist = !t.artist.is_empty();
            let y = if has_artist { cy - 19.0 } else { cy - 11.0 };
            d.text(&t.title, Font::PeekTitle, Rect { x, y, w, h: 22.0 }, WHITE);
            if has_artist {
                d.text(&t.artist, Font::PeekSub, Rect { x, y: cy + 1.0, w, h: 20.0 }, SECONDARY);
            }
        }
        self.equalizer(d, r.right() - PEEK_PADDING, cy);
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        self.page = r;
        let l = page_layout(r);
        self.artwork(d, l.art, 18.0);
        let m = &self.snap;
        let (title, subtitle) = page_texts(m.track.as_ref(), self.last_track.as_ref());
        d.text(&title, Font::Title, l.title, WHITE);
        d.text(&subtitle, Font::Body, l.subtitle, SECONDARY);
        if let (true, Some(total)) = (m.track.is_some(), m.duration.filter(|d| !d.is_zero())) {
            let p = match self.drag {
                Some(Drag::Seek(f)) => total.mul_f64(f),
                _ => m.estimated_position(d.now).unwrap_or_default(),
            };
            widgets::progress(d, l.bar, p.as_secs_f64() / total.as_secs_f64(), WHITE);
            d.text(&time(p), Font::Caption, l.elapsed, SECONDARY);
            d.text(&format!("−{}", time(total.saturating_sub(p))), Font::CaptionRight, l.elapsed, SECONDARY);
        }
        let dim = |on: bool| if on { WHITE } else { (WHITE.0, WHITE.1, WHITE.2, 0.35) };
        let (prev_c, next_c) = (dim(m.track.is_some() && m.can_prev), dim(m.track.is_some() && m.can_next));
        glyph(d, PREV, l.prev, 20.0, prev_c);
        glyph_bar(d, l.prev, 20.0, (3.4, 3.3, 2.4, 17.4, 1.2), prev_c);
        d.round(l.play, 21.0, BUTTON_FILL);
        let play_c = dim(m.can_play_pause);
        if m.playing {
            glyph_bar(d, l.play, 22.0, (5.5, 4.0, 5.0, 16.0, 1.0), play_c);
            glyph_bar(d, l.play, 22.0, (13.5, 4.0, 5.0, 16.0, 1.0), play_c);
        } else {
            glyph(d, PLAY, l.play, 22.0, play_c);
        }
        glyph(d, NEXT, l.next, 20.0, next_c);
        glyph_bar(d, l.next, 20.0, (18.2, 3.3, 2.4, 17.4, 1.2), next_c);
        if let Some((level, muted)) = self.volume() {
            glyph(d, if muted || level < 0.005 { SPEAKER_MUTED } else { SPEAKER }, l.mute, 16.0, WHITE);
            let shown = if muted { 0.0 } else { level as f64 };
            widgets::progress(d, l.volume, shown, WHITE);
        }
        self.chips.clear();
        if m.sessions.len() > 1 {
            let mut x = l.left;
            for (id, name) in &m.sessions {
                let selected = m.current.as_ref() == Some(id);
                let w = d.text_width(name, Font::Chip) + 24.0;
                let chip = Rect { x, y: l.chips_y, w, h: 26.0 };
                d.round(chip, 13.0, if selected { BUTTON_FILL_ON } else { BUTTON_FILL });
                d.text(name, Font::Chip, Rect { x: x + 12.0, w: w - 24.0, ..chip }, if selected { WHITE } else { SECONDARY });
                self.chips.push(chip);
                x += w + 6.0;
            }
        }
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        glyph(d, NOTE, r, 16.0, self.accent());
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area != Area::Page {
            return false;
        }
        let (x, y) = (ev.pos.x, ev.pos.y);
        match ev.kind {
            PointerKind::Down => self.press_page(x, y),
            PointerKind::Move => {
                self.drag_to(x);
                self.drag.is_some()
            }
            PointerKind::Up => {
                self.release_page(x, y);
                true
            }
            PointerKind::Wheel(delta) => match self.volume() {
                Some((level, _)) if page_layout(self.page).volume_panel.contains(x, y) => {
                    self.set_volume(audio::wheel_level(level, delta));
                    true
                }
                _ => false,
            },
            PointerKind::Leave => false,
        }
    }

    fn tick(&mut self, now: Instant) -> bool {
        if let Some(audio) = &self.audio {
            audio.borrow_mut().follow_default(now);
        }
        self.update_presence();
        match self.ctx.visible_area(Kind::Media) {
            Some(Area::Compact | Area::Peek) if self.snap.playing || self.eq_live => {
                let peak = match (self.snap.playing, self.demo, &self.audio) {
                    (false, ..) => 0.0,
                    (true, true, _) => fake_peak(self.eq.started.elapsed().as_secs_f64()),
                    (true, false, a) => a.as_ref().map_or(0.0, |a| a.borrow().peak()),
                };
                self.eq_live = self.eq.step(self.snap.playing, peak);
                true
            }
            Some(Area::Page) if self.snap.playing || self.drag.is_some() => {
                let second = self.snap.estimated_position(now).map(|p| p.as_secs());
                std::mem::replace(&mut self.shown_second, second) != second
            }
            _ => false,
        }
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        let poster = ctx.poster();
        let (tx, shared) = session::start(move || poster.post_feature::<MediaFeature>(|f, _| f.on_snapshot()));
        self.tx = Some(tx);
        self.shared = Some(shared);
        self.audio = Some(shared_audio(ctx));
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.send(Cmd::Quit);
        self.tx = None;
        self.shared = None;
        self.audio = None;
        self.snap = Snapshot::default();
        self.presence = Presence::default();
        self.drag = None;
        ctx.hub().dismiss_peek("media");
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !matches!(scenario, "media" | "media-peek" | "media-expanded" | "bubble") {
            return;
        }
        self.demo = true;
        self.snap = Self::demo_snapshot(if scenario == "media-expanded" { 2 } else { 1 });
        self.last_track = self.snap.track.clone();
        self.eq = Equalizer::playing();
        ctx.hub().set_presence(Kind::Media, priority::MEDIA_PLAYING);
        match scenario {
            "media-peek" => self.ctx.hub().request_peek(PeekRequest { kind: Kind::Media, key: "media".into(), duration: Duration::ZERO, sticky: true, priority: priority::MEDIA_PLAYING, payload: PeekPayload::none() }),
            "media-expanded" => ctx.hub().request_page(Kind::Media),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_buttons_sit_in_the_right_column_without_overlap() {
        let l = page_layout(Rect::new(0.0, 0.0, 520.0, PAGE_H));
        assert!(l.prev.x + l.prev.w < l.play.x && l.play.x + l.play.w < l.next.x);
        assert!(l.prev.x > l.art.x + l.art.w);
        assert!(l.next.x + l.next.w <= 520.0);
        assert!(l.play.y + l.play.h <= PAGE_H);
    }

    #[test]
    fn volume_sits_right_of_the_buttons_like_csharp() {
        // C# MediaViews: mute 28×28, 4 DIP gap, slider 72 wide, right-aligned on the buttons' row
        let l = page_layout(Rect::new(0.0, 0.0, 520.0, PAGE_H));
        assert_eq!((l.volume.w, l.volume.right()), (72.0, 520.0));
        assert_eq!((l.mute.w, l.mute.h, l.mute.right()), (28.0, 28.0, 520.0 - 72.0 - 4.0));
        assert_eq!(l.mute.cy(), l.play.cy());
        assert!(l.next.right() < l.mute.x);
        assert!(l.volume_panel.contains(l.mute.x + 1.0, l.mute.cy()) && l.volume_panel.contains(l.volume.right() - 1.0, l.volume.cy()));
    }

    #[test]
    fn slider_fraction_is_clamped() {
        let bar = Rect::new(100.0, 0.0, 72.0, 4.0);
        assert_eq!(fraction_at(136.0, bar), 0.5);
        assert_eq!(fraction_at(50.0, bar), 0.0);
        assert_eq!(fraction_at(400.0, bar), 1.0);
    }

    fn track(title: &str, artist: &str, album: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), album: album.into(), app: "Spotify".into() }
    }

    #[test]
    fn page_texts_show_the_track_or_the_last_one() {
        let t = track("Песня", "Группа", "Альбом");
        assert_eq!(page_texts(Some(&t), None), ("Песня".into(), "Группа · Альбом".into()));
        assert_eq!(page_texts(Some(&track("Песня", "", "Альбом")), None).1, "Альбом");
        assert_eq!(page_texts(None, Some(&t)), ("Ничего не играет".into(), "Песня · Группа".into()));
        assert_eq!(page_texts(None, Some(&track("Песня", "", ""))).1, "Песня");
        assert_eq!(page_texts(None, None), ("Ничего не играет".into(), "Включите музыку в любом плеере".into()));
    }

    #[test]
    fn presence_follows_playing_then_paused_for_five_minutes() {
        let t = Instant::now();
        let mut p = Presence::default();
        assert_eq!(p.update(true, false, t), 0, "paused, never played: no compact");
        assert_eq!(p.update(true, true, t), priority::MEDIA_PLAYING);
        assert_eq!(p.update(true, false, t + Duration::from_secs(1)), priority::MEDIA_PAUSED);
        assert_eq!(p.update(true, false, t + Duration::from_secs(300)), priority::MEDIA_PAUSED);
        assert_eq!(p.update(true, false, t + Duration::from_secs(302)), 0, "5 min after the pause");
        assert_eq!(p.update(true, true, t + Duration::from_secs(400)), priority::MEDIA_PLAYING);
        assert_eq!(p.update(false, false, t + Duration::from_secs(401)), 0, "session gone");
    }

    #[test]
    fn time_format() {
        assert_eq!(time(Duration::from_secs(65)), "1:05");
        assert_eq!(time(Duration::from_secs(3725)), "1:02:05");
    }
}
