//! Музыка: the playing track from Windows media sessions — artwork and equalizer in compact, the new track in a peek,
//! the player in the expanded page (C# `MediaModule`, `MediaViews`).

use super::{priority, Area, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::media::audio::Audio;
use crate::media::color::NEUTRAL;
use crate::media::session::{self, Artwork, Cmd, Snapshot, Track};
use crate::ui::render::{Draw, Font, Rect, Rgba};
use crate::ui::widgets::{BUTTON_FILL, BUTTON_FILL_ON, SECONDARY, WHITE};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub const PAGE_H: f64 = 120.0;
pub const CHIPS_H: f64 = 40.0;
const COMPACT_PADDING: f64 = 12.0;
const PAUSED_PRESENCE: Duration = Duration::from_secs(300);
const TRACK_PEEK: Duration = Duration::from_secs(3);
const REBIND_EVERY: Duration = Duration::from_secs(5);

const ICON_NOTE: &str = "\u{E8D6}";
const ICON_PREV: &str = "\u{E892}";
const ICON_NEXT: &str = "\u{E893}";
const ICON_PLAY: &str = "\u{E768}";
const ICON_PAUSE: &str = "\u{E769}";

/// The default output device, shared with the volume HUD.
pub type SharedAudio = Rc<RefCell<Audio>>;

pub fn shared_audio(ctx: &FeatureCtx) -> SharedAudio {
    ctx.service(|| RefCell::new(Audio::new()))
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

/// Geometry of the expanded media page (local to the page rect), shared by drawing and clicks.
pub struct PageLayout {
    pub art: Rect,
    pub title: Rect,
    pub subtitle: Rect,
    pub bar: Rect,
    pub elapsed: Rect,
    pub prev: Rect,
    pub play: Rect,
    pub next: Rect,
    pub chips_y: f64,
    pub left: f64,
}

pub fn page_layout(r: Rect) -> PageLayout {
    let (left, top) = (r.x, r.y);
    let col = left + 104.0 + 18.0;
    let col_w = r.w - 104.0 - 18.0;
    let button = |x: f64, size: f64| Rect { x, y: top + 78.0 + (42.0 - size) / 2.0, w: size, h: size };
    let row = col + (col_w - 162.0) / 2.0;
    PageLayout {
        art: Rect { x: left, y: top + 4.0, w: 104.0, h: 104.0 },
        title: Rect { x: col, y: top, w: col_w, h: 24.0 },
        subtitle: Rect { x: col, y: top + 25.0, w: col_w, h: 18.0 },
        bar: Rect { x: col, y: top + 54.0, w: col_w, h: 4.0 },
        elapsed: Rect { x: col, y: top + 59.0, w: col_w, h: 15.0 },
        prev: button(row + 8.0, 36.0),
        play: button(row + 60.0, 42.0),
        next: button(row + 118.0, 36.0),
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

pub struct MediaFeature {
    ctx: FeatureCtx,
    tx: Option<mpsc::Sender<Cmd>>,
    shared: Option<Arc<Mutex<Snapshot>>>,
    snap: Snapshot,
    audio: Option<SharedAudio>,
    eq: Equalizer,
    eq_live: bool,
    ever_played: bool,
    paused_at: Option<Instant>,
    serial: u64,
    rebound_at: Instant,
    page: Rect,
    chips: Vec<Rect>,
    shown_second: Option<u64>,
}

impl MediaFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self {
            ctx: ctx.clone(),
            tx: None,
            shared: None,
            snap: Snapshot::default(),
            audio: None,
            eq: Equalizer::new(),
            eq_live: false,
            ever_played: false,
            paused_at: None,
            serial: 0,
            rebound_at: Instant::now(),
            page: Rect::default(),
            chips: Vec::new(),
            shown_second: None,
        }
    }

    /// A new snapshot from the session worker.
    fn on_snapshot(&mut self) {
        let Some(shared) = &self.shared else { return };
        self.snap = shared.lock().expect("media lock").clone();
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

    /// Playing → 60; paused after playing → 20 for 5 minutes; else gone.
    fn update_presence(&mut self) {
        let now = Instant::now();
        let m = &self.snap;
        let p = if m.track.is_some() && m.playing {
            self.ever_played = true;
            self.paused_at = None;
            priority::MEDIA_PLAYING
        } else if m.track.is_some() && self.ever_played {
            let since = *self.paused_at.get_or_insert(now);
            if now - since < PAUSED_PRESENCE { priority::MEDIA_PAUSED } else { 0 }
        } else {
            0
        };
        if self.ctx.hub().presence(Kind::Media) != p {
            self.ctx.hub().set_presence(Kind::Media, p);
        }
    }

    fn accent(&self) -> Rgba {
        let (r, g, b) = self.snap.track.as_ref().and(self.snap.accent).unwrap_or(NEUTRAL);
        (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }

    /// Center-cropped, rounded; no artwork draws a note on gray.
    fn artwork(&self, d: &Draw, r: Rect, radius: f64) {
        match self.snap.track.as_ref().and(self.snap.artwork.as_ref()) {
            Some(a) => d.image(a.id, &a.bgra, a.w, a.h, r, radius),
            None => {
                d.round(r, radius, BUTTON_FILL);
                d.icon(ICON_NOTE, if r.w > 60.0 { 20.0 } else { 9.0 }, r, SECONDARY);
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

    fn click_page(&self, x: f64, y: f64) {
        let m = &self.snap;
        let l = page_layout(self.page);
        let cmd = if l.prev.contains(x, y) && m.can_prev {
            Some(Cmd::Previous)
        } else if l.play.contains(x, y) && m.can_play_pause {
            Some(Cmd::PlayPause)
        } else if l.next.contains(x, y) && m.can_next {
            Some(Cmd::Next)
        } else if (Rect { y: l.bar.y - 6.0, h: l.bar.h + 12.0, ..l.bar }).contains(x, y) && m.can_seek {
            m.duration.map(|d| Cmd::Seek(d.mul_f64(((x - l.bar.x) / l.bar.w).clamp(0.0, 1.0))))
        } else {
            self.chips.iter().position(|r| r.contains(x, y)).and_then(|i| m.sessions.get(i)).map(|s| Cmd::Select(s.0.clone()))
        };
        if let Some(cmd) = cmd {
            self.send(cmd);
        }
    }

    fn demo_snapshot() -> Snapshot {
        let (w, h) = (64u32, 64u32);
        let bgra: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 3) as u8, 40, (200 - y * 2) as u8, 255])).collect();
        Snapshot {
            track: Some(Track { title: "Длинное название трека для проверки обрезки текста в острове".into(), artist: "Исполнитель".into(), album: "Альбом".into(), app: "Spotify".into() }),
            playing: true,
            position: Some(Duration::from_secs(83)),
            duration: Some(Duration::from_secs(214)),
            position_at: Some(Instant::now()),
            can_seek: true,
            can_next: true,
            can_prev: true,
            can_play_pause: true,
            artwork: Some(Artwork { id: 1, bgra: Arc::new(bgra), w, h }),
            accent: Some((230, 90, 60)),
            sessions: vec![("a".into(), "Spotify".into()), ("b".into(), "Chrome".into())],
            current: Some("a".into()),
            track_serial: 1,
        }
    }
}

impl Feature for MediaFeature {
    fn kind(&self) -> Kind {
        Kind::Media
    }

    fn title(&self) -> &'static str {
        "Музыка"
    }

    fn glyph(&self) -> &'static str {
        "\u{EC4F}"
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
        self.artwork(d, Rect { x: r.x + 16.0, y: cy - 22.0, w: 44.0, h: 44.0 }, 10.0);
        let x = r.x + 16.0 + 44.0 + 12.0;
        let w = r.right() - 16.0 - 18.0 - 10.0 - x;
        if let Some(t) = &self.snap.track {
            let has_artist = !t.artist.is_empty();
            let y = if has_artist { cy - 21.0 } else { cy - 11.0 };
            d.text(&t.title, Font::PeekTitle, Rect { x, y, w, h: 22.0 }, WHITE);
            if has_artist {
                d.text(&t.artist, Font::PeekSub, Rect { x, y: cy + 1.0, w, h: 20.0 }, SECONDARY);
            }
        }
        self.equalizer(d, r.right() - 16.0, cy);
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        self.page = r;
        let m = &self.snap;
        let l = page_layout(r);
        self.artwork(d, l.art, 18.0);
        let (title, subtitle) = match &m.track {
            Some(t) => (t.title.clone(), [t.artist.as_str(), t.album.as_str()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")),
            None => ("Ничего не играет".to_string(), "Включите музыку в любом плеере".to_string()),
        };
        d.text(&title, Font::Title, l.title, WHITE);
        d.text(&subtitle, Font::Body, l.subtitle, SECONDARY);
        if let (true, Some(total)) = (m.track.is_some(), m.duration.filter(|d| !d.is_zero())) {
            let p = m.estimated_position(d.now).unwrap_or_default();
            d.round(l.bar, 2.0, BUTTON_FILL_ON);
            d.round(Rect { w: l.bar.w * (p.as_secs_f64() / total.as_secs_f64()).clamp(0.0, 1.0), ..l.bar }, 2.0, WHITE);
            d.text(&time(p), Font::Caption, l.elapsed, SECONDARY);
            d.text(&format!("−{}", time(total.saturating_sub(p))), Font::CaptionRight, l.elapsed, SECONDARY);
        }
        let dim = |on: bool| if on { WHITE } else { (WHITE.0, WHITE.1, WHITE.2, 0.35) };
        d.icon(ICON_PREV, 16.0, l.prev, dim(m.track.is_some() && m.can_prev));
        d.round(l.play, 21.0, BUTTON_FILL);
        d.icon(if m.playing { ICON_PAUSE } else { ICON_PLAY }, 18.0, l.play, dim(m.can_play_pause));
        d.icon(ICON_NEXT, 16.0, l.next, dim(m.track.is_some() && m.can_next));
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

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area == Area::Page && ev.kind == PointerKind::Up {
            self.click_page(ev.pos.x, ev.pos.y);
            return true;
        }
        false
    }

    fn tick(&mut self, now: Instant) -> bool {
        if self.ctx.is_demo() {
            return false;
        }
        if let Some(audio) = self.audio.as_ref().filter(|_| now - self.rebound_at >= REBIND_EVERY) {
            self.rebound_at = now;
            audio.borrow_mut().rebind();
        }
        self.update_presence();
        match self.ctx.visible_area(Kind::Media) {
            Some(Area::Compact | Area::Peek) if self.snap.playing || self.eq_live => {
                let peak = if self.snap.playing { self.audio.as_ref().map_or(0.0, |a| a.borrow().peak()) } else { 0.0 };
                self.eq_live = self.eq.step(self.snap.playing, peak);
                true
            }
            Some(Area::Page) if self.snap.playing => {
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

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.send(Cmd::Quit);
        self.tx = None;
        self.shared = None;
        self.snap = Snapshot::default();
        self.ever_played = false;
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !matches!(scenario, "media" | "media-peek" | "media-expanded" | "bubble") {
            return;
        }
        self.snap = Self::demo_snapshot();
        self.eq.h = [8.0, 14.0, 5.0, 11.0];
        self.eq.opacity = 1.0;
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
    fn time_format() {
        assert_eq!(time(Duration::from_secs(65)), "1:05");
        assert_eq!(time(Duration::from_secs(3725)), "1:02:05");
    }
}
