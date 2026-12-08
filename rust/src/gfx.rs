//! Direct2D drawing shown through a DirectComposition swap chain, plus an offscreen path that needs no window.

use crate::agents::{Decision, Hub, PeekPayload, Provider, Session, State};
use crate::island::*;
use crate::media::{Artwork, Snapshot, NEUTRAL};
use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_numerics::{Matrix3x2, Vector2};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const CLEAR: Rgba = (0.0, 0.0, 0.0, 0.0);
const SHOT_BACKDROP: Rgba = (0.75, 0.78, 0.82, 1.0);
const WHITE: Rgba = (1.0, 1.0, 1.0, 1.0);
const SECONDARY: Rgba = (0.92, 0.92, 0.96, 0.6);
const TERTIARY: Rgba = (0.92, 0.92, 0.96, 0.3);
const BUTTON_FILL: Rgba = (0.46, 0.46, 0.5, 0.24);
const BUTTON_FILL_ON: Rgba = (0.46, 0.46, 0.5, 0.36);
const ORANGE: Rgba = (1.0, 0.624, 0.039, 1.0);
const GREEN: Rgba = (0.188, 0.82, 0.345, 1.0);
const RED: Rgba = (1.0, 0.271, 0.227, 1.0);
const CLAUDE: Rgba = (0.851, 0.467, 0.341, 1.0);
const CODEX: Rgba = (0.961, 0.961, 0.969, 1.0);
const SEPARATOR: Rgba = (0.329, 0.329, 0.345, 0.65);
const GRAY_TINT: Rgba = (0.463, 0.463, 0.502, 1.0);
const PATH_NOTE: &str = "M 8 18 L 8 6.3 C 8 5.8 8.3 5.4 8.8 5.3 L 18.8 3.2 C 19.4 3.1 20 3.6 20 4.2 L 20 16 L 18 16 L 18 8.1 L 10 9.8 L 10 18 Z M 4 18 C 4 16.343 5.343 15 7 15 C 8.657 15 10 16.343 10 18 C 10 19.657 8.657 21 7 21 C 5.343 21 4 19.657 4 18 Z M 14 16 C 14 14.343 15.343 13 17 13 C 18.657 13 20 14.343 20 16 C 20 17.657 18.657 19 17 19 C 15.343 19 14 17.657 14 16 Z";
const PATH_AGENT: &str = "M 12 2.5 C 13 8.1 15.9 11 21.5 12 C 15.9 13 13 15.9 12 21.5 C 11 15.9 8.1 13 2.5 12 C 8.1 11 11 8.1 12 2.5 Z";
const PATH_FOLDER: &str = "M 3 7 C 3 5.895 3.895 5 5 5 L 9 5 C 9.6 5 10.1 5.2 10.5 5.6 L 12 7 L 19 7 C 20.105 7 21 7.895 21 9 L 3 9 Z M 3 10.5 L 21 10.5 L 21 17 C 21 18.105 20.105 19 19 19 L 5 19 C 3.895 19 3 18.105 3 17 Z";
// Claude and OpenAI marks, paths from simple-icons.
const PATH_CLAUDE: &str = "M 4.714 15.956 L 9.432 13.308 L 9.511 13.078 L 9.432 12.95 L 9.201 12.95 L 8.412 12.902 L 5.716 12.829 L 3.379 12.732 L 1.114 12.61 L 0.543 12.489 L 0.009 11.785 L 0.064 11.432 L 0.543 11.111 L 1.229 11.171 L 2.747 11.275 L 5.024 11.432 L 6.675 11.53 L 9.122 11.785 L 9.511 11.785 L 9.565 11.627 L 9.432 11.53 L 9.329 11.432 L 6.973 9.836 L 4.423 8.148 L 3.087 7.176 L 2.365 6.684 L 2.001 6.223 L 1.843 5.215 L 2.498 4.493 L 3.379 4.553 L 3.603 4.614 L 4.496 5.3 L 6.402 6.776 L 8.892 8.609 L 9.256 8.913 L 9.402 8.809 L 9.42 8.737 L 9.256 8.463 L 7.902 6.017 L 6.457 3.527 L 5.813 2.495 L 5.643 1.876 C 5.583 1.621 5.54 1.409 5.54 1.147 L 6.287 0.134 L 6.7 0 L 7.695 0.134 L 8.114 0.498 L 8.734 1.913 L 9.735 4.141 L 11.29 7.17 L 11.745 8.069 L 11.988 8.901 L 12.079 9.156 L 12.237 9.156 L 12.237 9.01 L 12.364 7.304 L 12.601 5.209 L 12.832 2.514 L 12.911 1.755 L 13.287 0.844 L 14.034 0.352 L 14.617 0.631 L 15.096 1.317 L 15.03 1.761 L 14.744 3.612 L 14.186 6.515 L 13.821 8.457 L 14.034 8.457 L 14.277 8.215 L 15.26 6.909 L 16.912 4.845 L 17.64 4.025 L 18.49 3.121 L 19.037 2.69 L 20.069 2.69 L 20.828 3.819 L 20.488 4.985 L 19.425 6.332 L 18.545 7.474 L 17.282 9.174 L 16.493 10.534 L 16.566 10.643 L 16.754 10.625 L 19.607 10.018 L 21.149 9.738 L 22.989 9.423 L 23.821 9.811 L 23.912 10.206 L 23.584 11.013 L 21.617 11.499 L 19.31 11.961 L 15.874 12.774 L 15.831 12.805 L 15.88 12.865 L 17.428 13.011 L 18.09 13.047 L 19.711 13.047 L 22.728 13.272 L 23.517 13.794 L 23.991 14.432 L 23.912 14.917 L 22.698 15.537 L 21.058 15.148 L 17.233 14.237 L 15.922 13.909 L 15.74 13.909 L 15.74 14.019 L 16.833 15.087 L 18.836 16.897 L 21.344 19.228 L 21.471 19.805 L 21.15 20.26 L 20.81 20.212 L 18.606 18.554 L 17.756 17.807 L 15.831 16.186 L 15.704 16.186 L 15.704 16.356 L 16.147 17.006 L 18.49 20.527 L 18.612 21.608 L 18.442 21.96 L 17.835 22.173 L 17.167 22.051 L 15.795 20.127 L 14.38 17.959 L 13.239 16.016 L 13.099 16.095 L 12.425 23.35 L 12.109 23.721 L 11.381 24 L 10.774 23.539 L 10.452 22.792 L 10.774 21.316 L 11.162 19.392 L 11.478 17.862 L 11.763 15.961 L 11.933 15.33 L 11.921 15.288 L 11.781 15.306 L 10.349 17.273 L 8.169 20.218 L 6.445 22.063 L 6.032 22.227 L 5.316 21.857 L 5.382 21.195 L 5.783 20.606 L 8.169 17.57 L 9.608 15.688 L 10.537 14.602 L 10.531 14.444 L 10.476 14.444 L 4.138 18.56 L 3.008 18.706 L 2.523 18.25 L 2.583 17.504 L 2.814 17.261 L 4.721 15.949 Z";
const PATH_CODEX: &str = "M 22.282 9.821 C 22.825 8.186 22.637 6.397 21.766 4.91 C 20.457 2.632 17.826 1.46 15.256 2.01 C 13.808 0.4 11.611 -0.317 9.492 0.131 C 7.373 0.579 5.653 2.123 4.981 4.182 C 3.293 4.528 1.836 5.585 0.983 7.082 C -0.34 9.357 -0.04 12.227 1.726 14.178 C 1.181 15.812 1.367 17.602 2.237 19.089 C 3.547 21.369 6.18 22.541 8.751 21.989 C 9.895 23.277 11.538 24.01 13.26 24 C 15.894 24.002 18.227 22.302 19.032 19.794 C 20.719 19.447 22.176 18.391 23.029 16.894 C 24.337 14.623 24.035 11.769 22.282 9.821 Z M 13.26 22.429 C 12.209 22.431 11.19 22.062 10.384 21.388 L 10.525 21.308 L 15.304 18.55 C 15.546 18.408 15.695 18.149 15.696 17.869 L 15.696 11.132 L 17.716 12.3 C 17.737 12.31 17.751 12.33 17.754 12.352 L 17.754 17.935 C 17.749 20.415 15.74 22.424 13.26 22.429 Z M 3.599 18.304 C 3.072 17.393 2.883 16.326 3.065 15.29 L 3.207 15.375 L 7.99 18.134 C 8.231 18.275 8.529 18.275 8.77 18.134 L 14.613 14.765 L 14.613 17.097 C 14.612 17.122 14.6 17.145 14.58 17.159 L 9.74 19.95 C 7.589 21.189 4.842 20.452 3.599 18.304 Z M 2.341 7.896 C 2.872 6.979 3.71 6.281 4.706 5.923 L 4.706 11.6 C 4.703 11.879 4.851 12.139 5.094 12.277 L 10.909 15.631 L 8.889 16.799 C 8.866 16.811 8.84 16.811 8.818 16.799 L 3.987 14.013 C 1.841 12.769 1.105 10.023 2.341 7.872 Z M 18.937 11.751 L 13.104 8.364 L 15.119 7.2 C 15.141 7.188 15.168 7.188 15.19 7.2 L 20.02 9.991 C 21.528 10.861 22.398 12.523 22.253 14.258 C 22.108 15.993 20.975 17.488 19.344 18.096 L 19.344 12.418 C 19.335 12.14 19.181 11.886 18.937 11.751 Z M 20.948 8.728 L 20.806 8.643 L 16.032 5.861 C 15.79 5.719 15.489 5.719 15.247 5.861 L 9.409 9.23 L 9.409 6.897 C 9.406 6.873 9.417 6.85 9.437 6.836 L 14.268 4.049 C 15.779 3.179 17.657 3.26 19.088 4.258 C 20.518 5.256 21.243 6.99 20.948 8.709 Z M 8.306 12.863 L 6.287 11.699 C 6.266 11.687 6.252 11.666 6.248 11.643 L 6.248 6.074 C 6.251 4.33 7.26 2.745 8.84 2.005 C 10.419 1.266 12.283 1.506 13.624 2.621 L 13.482 2.701 L 8.704 5.459 C 8.462 5.601 8.313 5.86 8.311 6.14 Z M 9.404 10.498 L 12.006 8.998 L 14.613 10.498 L 14.613 13.497 L 12.016 14.997 L 9.409 13.497 Z";

const ICON_NOTE: &str = "\u{E8D6}";
const ICON_PREV: &str = "\u{E892}";
const ICON_NEXT: &str = "\u{E893}";
const ICON_PLAY: &str = "\u{E768}";
const ICON_PAUSE: &str = "\u{E769}";
const ICON_MUTE: &str = "\u{E74F}";
const ICON_VOL_1: &str = "\u{E993}";
const ICON_VOL_2: &str = "\u{E994}";
const ICON_VOL_3: &str = "\u{E995}";

pub const COMPACT_PADDING: f64 = 12.0;
pub const PAGE_PADDING: f64 = 20.0;
pub const PAGE_H: f64 = 120.0;
pub const CHIPS_H: f64 = 40.0;
const TAB_Y: f64 = 12.0;
const TAB_H: f64 = 30.0;
/// Top of the page content, below the tab strip.
const CONTENT_TOP: f64 = 52.0;
/// Everything around the page content: tab strip above, padding below.
pub const PAGE_CHROME: f64 = CONTENT_TOP + PAGE_PADDING;
const AGENTS_MIN_H: f64 = 128.0;
const AGENTS_MAX_H: f64 = 328.0;
const ROW_BASE: f64 = 56.0;
const ROW_EXTRA: f64 = 36.0;
pub const PILLS: [(&str, Decision); 3] = [("Разрешить", Decision::Allow), ("Отклонить", Decision::Deny), ("В терминале", Decision::Terminal)];
const TABS: [(ActivityKind, &str, &str); 2] = [(ActivityKind::Media, PATH_NOTE, "Музыка"), (ActivityKind::Agents, PATH_AGENT, "Агенты")];

type Rgba = (f32, f32, f32, f32);

fn color(c: Rgba, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 * alpha }
}

fn pt(p: (f64, f64)) -> Vector2 {
    Vector2 { X: p.0 as f32, Y: p.1 as f32 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x as f32, top: self.y as f32, right: (self.x + self.w) as f32, bottom: (self.y + self.h) as f32 }
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// Geometry of the expanded media page, shared by drawing and click handling.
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

pub fn page_layout(shape_w: f64) -> PageLayout {
    let left = WINDOW_W / 2.0 - shape_w / 2.0 + PAGE_PADDING;
    let top = CONTENT_TOP;
    let col = left + 104.0 + 18.0;
    let col_w = shape_w - 2.0 * PAGE_PADDING - 104.0 - 18.0;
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

pub struct Scene<'a> {
    pub shape: IslandSize,
    pub mode: IslandMode,
    pub content: Option<ActivityKind>,
    pub alpha: f32,
    pub media: &'a Snapshot,
    pub bars: [f64; 4],
    pub bars_opacity: f32,
    pub volume: (f32, bool),
    pub now: Instant,
    pub hub: &'a Hub,
    pub agent_peek: Option<&'a PeekPayload>,
    pub clock: f64,
    pub now_ms: i64,
    pub scroll: f64,
}

/// Star turn (6 s), breath (0.9 to 1.0, 1.2 s period) and cursor blink (1 s) at `t` seconds.
fn glyph_motion(t: f64) -> (f64, f64, bool) {
    (t * 60.0 % 360.0, 0.9 + 0.05 * (1.0 - (std::f64::consts::PI * t / 0.6).cos()), t % 1.0 < 0.5)
}

fn elapsed(now_ms: i64, started: i64) -> String {
    time(Duration::from_millis((now_ms - started).max(0) as u64))
}

fn one_line(s: &str) -> String {
    s.split(['\n', '\r', '\t']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

fn status(s: &Session) -> (String, Rgba) {
    match s.state {
        State::Thinking => (s.action.clone().unwrap_or_else(|| "Думает…".into()), SECONDARY),
        State::RunningTool => (s.action.clone().unwrap_or_else(|| "Работает".into()), SECONDARY),
        State::WaitingPermission => match &s.pending {
            Some(p) => (format!("Просит: {}", p.action), ORANGE),
            None => ("Ждёт ответа в терминале".into(), ORANGE),
        },
        State::WaitingInput => (if s.action.as_deref() == Some("Прервано") { "Прервано · ждёт тебя" } else { "Ждёт тебя" }.into(), SECONDARY),
        State::Done => ("Готово".into(), GREEN),
        State::Error => ("Ошибка".into(), RED),
        State::Starting => ("Запущен".into(), SECONDARY),
    }
}

fn row_height(s: &Session) -> f64 {
    ROW_BASE + if s.has_message() { ROW_EXTRA } else { 0.0 } + if s.pending.is_some() { ROW_EXTRA } else { 0.0 }
}

pub fn agents_total(hub: &Hub) -> f64 {
    hub.sessions().iter().map(|s| row_height(s)).sum()
}

/// Height of the agents list; what does not fit scrolls.
pub fn agents_height(hub: &Hub) -> f64 {
    agents_total(hub).clamp(AGENTS_MIN_H, AGENTS_MAX_H)
}

/// Geometry of one session row, shared by drawing and clicks.
pub struct RowLayout {
    pub folder: Rect,
    pub pills: Option<[Rect; 3]>,
}

fn pill_rects(fonts: &Fonts, x: f64, y: f64) -> [Rect; 3] {
    let mut x = x;
    PILLS.map(|(label, _)| {
        let w = fonts.width(label, &fonts.body) + 28.0;
        let r = Rect { x, y, w, h: 28.0 };
        x += w + 8.0;
        r
    })
}

pub fn agent_rows(fonts: &FontsHandle, hub: &Hub, shape_w: f64, scroll: f64) -> Vec<RowLayout> {
    let left = WINDOW_W / 2.0 - shape_w / 2.0 + PAGE_PADDING;
    let right = WINDOW_W / 2.0 + shape_w / 2.0 - PAGE_PADDING;
    let mut y = CONTENT_TOP - scroll;
    hub.sessions()
        .iter()
        .map(|s| {
            let h = row_height(s);
            let row = RowLayout {
                folder: Rect { x: right - 28.0, y: y + 14.0, w: 28.0, h: 28.0 },
                pills: s.pending.as_ref().map(|_| pill_rects(&fonts.0, left + 30.0, y + h - 8.0 - 28.0)),
            };
            y += h;
            row
        })
        .collect()
}

pub fn tab_rects(fonts: &FontsHandle, shape_w: f64) -> Vec<(ActivityKind, Rect)> {
    let mut x = WINDOW_W / 2.0 - shape_w / 2.0 + PAGE_PADDING;
    TABS.iter()
        .map(|(kind, _, title)| {
            let w = 11.0 + 13.0 + 6.0 + fonts.0.width(title, &fonts.0.body) + 13.0;
            let r = Rect { x, y: TAB_Y, w, h: TAB_H };
            x += w + 4.0;
            (*kind, r)
        })
        .collect()
}

fn time(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn accent(media: &Snapshot) -> Rgba {
    let (r, g, b) = media.track.as_ref().and(media.accent).unwrap_or(NEUTRAL);
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

struct Fonts {
    dwrite: IDWriteFactory,
    peek_title: IDWriteTextFormat,
    peek_sub: IDWriteTextFormat,
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    chip: IDWriteTextFormat,
    caption: IDWriteTextFormat,
    caption_right: IDWriteTextFormat,
    icon: [IDWriteTextFormat; 5],
    project: IDWriteTextFormat,
    small: IDWriteTextFormat,
    wrapped: IDWriteTextFormat,
    mono: IDWriteTextFormat,
}

impl Fonts {
    fn new() -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text = |family: PCWSTR, weight, size: f32, right: bool| -> Result<IDWriteTextFormat> {
                let f = dwrite.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ru-ru"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                if right {
                    f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                }
                let sign = dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
                Ok(f)
            };
            let icon = |size: f32| -> Result<IDWriteTextFormat> {
                let f = dwrite.CreateTextFormat(w!("Segoe Fluent Icons"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ru-ru"))?;
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Ok(f)
            };
            let (display, body) = (w!("Segoe UI Variable Display"), w!("Segoe UI Variable Text"));
            Ok(Self {
                peek_title: text(display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0, false)?,
                peek_sub: text(body, DWRITE_FONT_WEIGHT_NORMAL, 13.0, false)?,
                title: text(display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 17.0, false)?,
                body: text(body, DWRITE_FONT_WEIGHT_NORMAL, 13.0, false)?,
                chip: text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?,
                caption: text(body, DWRITE_FONT_WEIGHT_NORMAL, 11.0, false)?,
                caption_right: text(body, DWRITE_FONT_WEIGHT_NORMAL, 11.0, true)?,
                icon: [icon(9.0)?, icon(16.0)?, icon(18.0)?, icon(20.0)?, icon(13.0)?],
                project: text(body, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0, false)?,
                small: text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?,
                wrapped: {
                    let f = text(body, DWRITE_FONT_WEIGHT_NORMAL, 12.0, false)?;
                    f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                    f
                },
                mono: text(w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_BOLD, 13.0, false)?,
                dwrite,
            })
        }
    }

    fn width(&self, s: &str, format: &IDWriteTextFormat) -> f64 {
        let text: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, format, 1000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            _ = layout.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace as f64
        }
    }
}

/// Chip rectangles of the player switcher.
pub fn chip_rects(fonts: &FontsHandle, media: &Snapshot, left: f64, y: f64) -> Vec<Rect> {
    let mut x = left;
    media
        .sessions
        .iter()
        .map(|(_, name)| {
            let w = fonts.0.width(name, &fonts.0.chip) + 24.0;
            let r = Rect { x, y, w, h: 26.0 };
            x += w + 6.0;
            r
        })
        .collect()
}

pub struct FontsHandle(Fonts);

impl FontsHandle {
    pub fn new() -> Result<Self> {
        Ok(Self(Fonts::new()?))
    }
}

struct Painter {
    factory: ID2D1Factory1,
    dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    fonts: Fonts,
    art: RefCell<Option<(u64, ID2D1Bitmap1)>>,
    round_caps: ID2D1StrokeStyle,
}

impl Painter {
    fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc = factory.CreateDevice(&device.cast::<IDXGIDevice>()?)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&color(WHITE, 1.0), None)?;
            let round_caps = factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            Ok(Self { factory, dc, brush, fonts: Fonts::new()?, art: RefCell::new(None), round_caps })
        }
    }

    fn bind(&self, surface: &IDXGISurface, scale: f64) -> Result<()> {
        let dpi = (96.0 * scale) as f32;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        unsafe {
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(surface, Some(&props))?;
            self.dc.SetTarget(&bitmap);
            self.dc.SetDpi(dpi, dpi);
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Ok(())
    }

    fn paint_brush(&self, c: Rgba, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(c, alpha)) };
        &self.brush
    }

    fn text(&self, s: &str, format: &IDWriteTextFormat, r: Rect, c: Rgba, alpha: f32) {
        let utf16: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.dc.DrawText(&utf16, format, &r.d2d(), self.paint_brush(c, alpha), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn round(&self, r: Rect, radius: f64, c: Rgba, alpha: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe { self.dc.FillRoundedRectangle(&rr, self.paint_brush(c, alpha)) };
    }

    fn art_bitmap(&self, art: &Artwork) -> Result<ID2D1Bitmap1> {
        if let Some((id, bitmap)) = self.art.borrow().as_ref() {
            if *id == art.id {
                return Ok(bitmap.clone());
            }
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        let bitmap = unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: art.w, height: art.h }, Some(art.bgra.as_ptr() as _), art.w * 4, &props)? };
        *self.art.borrow_mut() = Some((art.id, bitmap.clone()));
        Ok(bitmap)
    }

    /// Center-cropped, rounded; no artwork draws a note on gray.
    fn artwork(&self, media: &Snapshot, r: Rect, radius: f64, alpha: f32) -> Result<()> {
        let Some(art) = media.track.as_ref().and(media.artwork.as_ref()) else {
            self.round(r, radius, BUTTON_FILL, alpha);
            let icon = if r.w > 60.0 { &self.fonts.icon[3] } else { &self.fonts.icon[0] };
            self.text(ICON_NOTE, icon, r, SECONDARY, alpha);
            return Ok(());
        };
        let bitmap = self.art_bitmap(art)?;
        let side = art.w.min(art.h) as f64;
        let k = r.w / side;
        let (crop_x, crop_y) = ((art.w as f64 - side) / 2.0, (art.h as f64 - side) / 2.0);
        unsafe {
            let brush = self.dc.CreateBitmapBrush(&bitmap, None, None)?;
            brush.SetOpacity(alpha);
            brush.SetTransform(&Matrix3x2 {
                M11: k as f32,
                M12: 0.0,
                M21: 0.0,
                M22: k as f32,
                M31: (r.x - crop_x * k) as f32,
                M32: (r.y - crop_y * k) as f32,
            });
            let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius as f32, radiusY: radius as f32 };
            self.dc.FillRoundedRectangle(&rr, &brush);
        }
        Ok(())
    }

    fn equalizer(&self, s: &Scene, right: f64, cy: f64) {
        const W: f64 = 3.0;
        let c = accent(s.media);
        for (i, h) in s.bars.iter().enumerate() {
            let x = right - 18.0 + i as f64 * 5.0;
            self.round(Rect { x, y: cy - h / 2.0, w: W, h: *h }, W / 2.0, c, s.alpha * s.bars_opacity);
        }
    }

    fn line(&self, a: (f64, f64), b: (f64, f64), width: f64, c: Rgba, alpha: f32) {
        unsafe { self.dc.DrawLine(pt(a), pt(b), self.paint_brush(c, alpha), width as f32, &self.round_caps) };
    }

    fn check(&self, x: f64, y: f64, size: f64, alpha: f32) {
        let p = |a: f64, b: f64| (x + a * size / 24.0, y + b * size / 24.0);
        let w = 2.6 * size / 24.0;
        self.line(p(6.5, 12.5), p(10.2, 16.2), w, GREEN, alpha);
        self.line(p(10.2, 16.2), p(17.5, 8.5), w, GREEN, alpha);
    }

    /// Claude starburst (coral) or Codex «>_» (white); working, the star turns and breathes and the cursor blinks.
    fn glyph(&self, s: &Scene, provider: Provider, working: bool, x: f64, cy: f64, size: f64) {
        let (angle, scale, _) = if working { glyph_motion(s.clock) } else { (0.0, 1.0, true) };
        let (mark, c) = if provider == Provider::Codex { (PATH_CODEX, CODEX) } else { (PATH_CLAUDE, CLAUDE) };
        self.vector(mark, (x + size / 2.0, cy), size * scale, angle, c, s.alpha);
    }

    /// Fills an absolute `M L C Z` path from a 24x24 grid, centered on `at`.
    fn vector(&self, d: &str, at: (f64, f64), size: f64, angle: f64, c: Rgba, alpha: f32) {
        let (sin, cos) = angle.to_radians().sin_cos();
        let k = size / 24.0;
        let map = |x: f64, y: f64| {
            let (dx, dy) = ((x - 12.0) * k, (y - 12.0) * k);
            pt((at.0 + dx * cos - dy * sin, at.1 + dx * sin + dy * cos))
        };
        let build = || -> Result<ID2D1PathGeometry1> {
            unsafe {
                let g = self.factory.CreatePathGeometry()?;
                let sink = g.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_WINDING);
                let mut it = d.split_whitespace();
                while let Some(cmd) = it.next() {
                    let mut p = || {
                        let x = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        let y = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        map(x, y)
                    };
                    match cmd {
                        "M" => sink.BeginFigure(p(), D2D1_FIGURE_BEGIN_FILLED),
                        "L" => sink.AddLine(p()),
                        "C" => {
                            let (point1, point2, point3) = (p(), p(), p());
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1, point2, point3 });
                        }
                        _ => sink.EndFigure(D2D1_FIGURE_END_CLOSED),
                    }
                }
                sink.Close()?;
                Ok(g)
            }
        };
        if let Ok(g) = build() {
            unsafe { self.dc.FillGeometry(&g, self.paint_brush(c, alpha), None) };
        }
    }

    /// Orange rim along the sides and bottom, inside the shape.
    fn rim(&self, s: &Scene, left: f64, right: f64, inset: f64, width: f64, alpha: f32) -> Result<()> {
        let (l, r, b, radius) = (left + inset, right - inset, s.shape.h - inset, (s.shape.r - inset).max(1.0));
        unsafe {
            let g = self.factory.CreatePathGeometry()?;
            let sink = g.Open()?;
            sink.BeginFigure(pt((l, 0.0)), D2D1_FIGURE_BEGIN_HOLLOW);
            let arc = |to: (f64, f64)| D2D1_ARC_SEGMENT {
                point: pt(to),
                size: D2D_SIZE_F { width: radius as f32, height: radius as f32 },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            sink.AddLine(pt((l, b - radius)));
            sink.AddArc(&arc((l + radius, b)));
            sink.AddLine(pt((r - radius, b)));
            sink.AddArc(&arc((r, b - radius)));
            sink.AddLine(pt((r, 0.0)));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.dc.DrawGeometry(&g, self.paint_brush(ORANGE, alpha), width as f32, None);
        }
        Ok(())
    }

    fn pills(&self, rects: &[Rect; 3], a: f32) {
        for (i, r) in rects.iter().enumerate() {
            let (fill, fg) = if i == 0 { (ORANGE, (0.0, 0.0, 0.0, 1.0)) } else { (BUTTON_FILL, WHITE) };
            self.round(*r, 14.0, fill, a);
            self.text(PILLS[i].0, &self.fonts.body, Rect { x: r.x + 14.0, w: r.w - 28.0, ..*r }, fg, a);
        }
    }

    fn circle(&self, x: f64, cy: f64, size: f64, c: Rgba, a: f32) {
        self.round(Rect { x, y: cy - size / 2.0, w: size, h: size }, size / 2.0, (c.0, c.1, c.2, 0.2), a);
    }

    fn peek_texts(&self, x: f64, right: f64, cy: f64, title: &str, subtitle: &str, sub: Rgba, a: f32) {
        let w = right - 18.0 - x;
        self.text(title, &self.fonts.peek_title, Rect { x, y: cy - 21.0, w, h: 22.0 }, WHITE, a);
        self.text(subtitle, &self.fonts.peek_sub, Rect { x, y: cy + 1.0, w, h: 20.0 }, sub, a);
    }

    fn agents_peek(&self, s: &Scene, left: f64, right: f64) -> Result<()> {
        let (cy, a) = (s.shape.h / 2.0, s.alpha);
        match s.agent_peek {
            Some(PeekPayload::Permission(p)) => {
                let pulse = (0.675 + 0.325 * (std::f64::consts::PI * s.clock).cos()) as f32;
                self.rim(s, left, right, 3.5, 7.0, a * pulse * 0.22)?;
                self.rim(s, left, right, 1.0, 2.0, a * pulse)?;
                self.glyph(s, p.provider, false, left + 18.0, 20.0, 16.0);
                let project = s.hub.sessions().iter().find(|x| x.provider == p.provider && x.id == p.session).map_or(p.provider.name().to_string(), |x| x.project());
                let project_w = self.fonts.width(&project, &self.fonts.peek_sub).min(130.0) + 2.0;
                let title = if p.action.is_empty() { "Нужно разрешение" } else { &p.action };
                self.text(title, &self.fonts.peek_title, Rect { x: left + 42.0, y: 9.0, w: right - 18.0 - project_w - 8.0 - left - 42.0, h: 22.0 }, WHITE, a);
                self.text(&project, &self.fonts.peek_sub, Rect { x: right - 18.0 - project_w, y: 9.0, w: project_w, h: 22.0 }, SECONDARY, a);
                self.pills(&pill_rects(&self.fonts, left + 18.0, s.shape.h - 9.0 - 28.0), a);
            }
            Some(PeekPayload::Done { project, subtitle }) => {
                self.circle(left + 18.0, cy, 44.0, GREEN, a);
                self.check(left + 28.0, cy - 12.0, 24.0, a);
                self.peek_texts(left + 74.0, right, cy, &format!("Готово · {project}"), subtitle, SECONDARY, a);
            }
            Some(PeekPayload::Notice { provider, title, subtitle, warning }) => {
                self.circle(left + 18.0, cy, 44.0, if *warning { ORANGE } else { GRAY_TINT }, a);
                self.glyph(s, *provider, false, left + 30.0, cy, 20.0);
                self.peek_texts(left + 74.0, right, cy, title, subtitle, if *warning { ORANGE } else { SECONDARY }, a);
            }
            None => {}
        }
        Ok(())
    }

    fn agents_compact(&self, s: &Scene, left: f64, right: f64) {
        let Some(p) = s.hub.primary() else { return };
        let (cy, a) = (s.shape.h / 2.0, s.alpha);
        self.glyph(s, p.provider, p.state.working(), left + 14.0, cy, 16.0);
        let mut x = right - 14.0;
        if p.state == State::Done {
            x -= 17.0;
            self.check(x, cy - 8.5, 17.0, a);
        }
        let (label, c) = match p.state {
            State::Thinking | State::RunningTool => (elapsed(s.now_ms, p.turn_started), SECONDARY),
            State::WaitingPermission => (if p.pending.is_some() { "Разрешение" } else { "В терминале" }.to_string(), ORANGE),
            State::WaitingInput => ("Ждёт тебя".to_string(), SECONDARY),
            State::Error => ("Ошибка".to_string(), RED),
            _ => (String::new(), SECONDARY),
        };
        if !label.is_empty() {
            let w = self.fonts.width(&label, &self.fonts.body) + 2.0;
            x -= w;
            self.text(&label, &self.fonts.body, Rect { x, y: cy - 10.0, w, h: 20.0 }, c, a);
        }
        let n = s.hub.sessions().len();
        if n > 1 {
            let text = n.to_string();
            let text_w = self.fonts.width(&text, &self.fonts.caption) + 1.0;
            let w = (text_w + 10.0).max(18.0);
            x -= w + 8.0;
            let r = Rect { x, y: cy - 9.0, w, h: 18.0 };
            self.round(r, 9.0, BUTTON_FILL, a);
            self.text(&text, &self.fonts.caption, Rect { x: x + (w - text_w) / 2.0, w: text_w, ..r }, WHITE, a);
        }
        let name_x = left + 38.0;
        self.text(&p.project(), &self.fonts.body, Rect { x: name_x, y: cy - 10.0, w: (x - 8.0 - name_x).clamp(0.0, 170.0), h: 20.0 }, WHITE, a);
    }

    fn agents_page(&self, s: &Scene, left: f64, right: f64) -> Result<()> {
        let a = s.alpha;
        let (x, r) = (left + PAGE_PADDING, right - PAGE_PADDING);
        let sessions = s.hub.sessions();
        if sessions.is_empty() {
            let cy = CONTENT_TOP + (s.shape.h - PAGE_CHROME) / 2.0;
            self.glyph(s, Provider::Claude, false, WINDOW_W / 2.0 - 14.0, cy - 30.0, 28.0);
            let centered = |t: &str, f: &IDWriteTextFormat, y: f64, c: Rgba| {
                let w = self.fonts.width(t, f) + 2.0;
                self.text(t, f, Rect { x: WINDOW_W / 2.0 - w / 2.0, y, w, h: 20.0 }, c, a);
            };
            centered("Сессий нет", &self.fonts.project, cy - 8.0, WHITE);
            centered("Запустите Claude Code или Codex — сессии появятся здесь", &self.fonts.caption, cy + 14.0, SECONDARY);
            return Ok(());
        }
        let viewport = Rect { x: left, y: CONTENT_TOP, w: right - left, h: (s.shape.h - PAGE_CHROME).max(0.0) };
        unsafe { self.dc.PushAxisAlignedClip(&viewport.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        let mut y = CONTENT_TOP - s.scroll;
        for (i, p) in sessions.iter().enumerate() {
            let h = row_height(p);
            if i > 0 {
                self.round(Rect { x, y, w: r - x, h: 1.0 }, 0.0, SEPARATOR, a);
            }
            let cy = y + 8.0 + 20.0;
            self.glyph(s, p.provider, p.state.working(), x, cy, 18.0);
            let mut text_right = r - 36.0;
            self.vector(PATH_FOLDER, (r - 14.0, y + 28.0), 15.0, 0.0, SECONDARY, if p.cwd.is_some() { a } else { a * 0.35 });
            if p.state == State::Done {
                text_right -= 22.0;
                self.check(text_right, cy - 8.0, 16.0, a);
            }
            if p.state.working() {
                let t = elapsed(s.now_ms, p.turn_started);
                let w = self.fonts.width(&t, &self.fonts.small) + 2.0;
                text_right -= w + 6.0;
                self.text(&t, &self.fonts.small, Rect { x: text_right, y: cy - 9.0, w, h: 18.0 }, SECONDARY, a);
            }
            let tx = x + 30.0;
            let tw = (text_right - 8.0 - tx).max(0.0);
            self.text(&p.project(), &self.fonts.project, Rect { x: tx, y: y + 10.0, w: tw, h: 20.0 }, WHITE, a);
            let (text, c) = status(p);
            self.text(&text, &self.fonts.small, Rect { x: tx, y: y + 30.0, w: tw, h: 16.0 }, c, a);
            if p.has_message() {
                self.text(&one_line(p.last_message.as_deref().unwrap_or("")), &self.fonts.wrapped, Rect { x: tx, y: y + 50.0, w: r - tx, h: 32.0 }, SECONDARY, a);
            }
            if p.pending.is_some() {
                self.pills(&pill_rects(&self.fonts, tx, y + h - 8.0 - 28.0), a);
            }
            y += h;
        }
        unsafe { self.dc.PopAxisAlignedClip() };
        Ok(())
    }

    fn tabs(&self, s: &Scene, left: f64) {
        let mut x = left + PAGE_PADDING;
        for (kind, icon, title) in TABS {
            let on = s.content == Some(kind);
            let w = 11.0 + 13.0 + 6.0 + self.fonts.width(title, &self.fonts.body) + 13.0;
            let r = Rect { x, y: TAB_Y, w, h: TAB_H };
            if on {
                self.round(r, TAB_H / 2.0, BUTTON_FILL, s.alpha);
            }
            let c = if on { WHITE } else { SECONDARY };
            self.vector(icon, (x + 17.5, TAB_Y + TAB_H / 2.0), 15.0, 0.0, c, s.alpha);
            self.text(title, &self.fonts.body, Rect { x: x + 30.0, w: w - 30.0 - 13.0 + 2.0, ..r }, c, s.alpha);
            x += w + 4.0;
        }
    }

    fn compact(&self, s: &Scene, left: f64, right: f64) -> Result<()> {
        if s.content == Some(ActivityKind::Agents) {
            self.agents_compact(s, left, right);
            return Ok(());
        }
        let cy = s.shape.h / 2.0;
        if s.content == Some(ActivityKind::Media) {
            self.artwork(s.media, Rect { x: left + COMPACT_PADDING, y: cy - 11.0, w: 22.0, h: 22.0 }, 6.0, s.alpha)?;
            self.equalizer(s, right - COMPACT_PADDING, cy);
        }
        Ok(())
    }

    fn peek(&self, s: &Scene, left: f64, right: f64) -> Result<()> {
        let cy = s.shape.h / 2.0;
        match s.content {
            Some(ActivityKind::Agents) => self.agents_peek(s, left, right)?,
            Some(ActivityKind::Media) => {
                self.artwork(s.media, Rect { x: left + 16.0, y: cy - 22.0, w: 44.0, h: 44.0 }, 10.0, s.alpha)?;
                let x = left + 16.0 + 44.0 + 12.0;
                let w = right - 16.0 - 18.0 - 10.0 - x;
                if let Some(t) = &s.media.track {
                    let has_artist = !t.artist.is_empty();
                    let y = if has_artist { cy - 21.0 } else { cy - 11.0 };
                    self.text(&t.title, &self.fonts.peek_title, Rect { x, y, w, h: 22.0 }, WHITE, s.alpha);
                    if has_artist {
                        self.text(&t.artist, &self.fonts.peek_sub, Rect { x, y: cy + 1.0, w, h: 20.0 }, SECONDARY, s.alpha);
                    }
                }
                self.equalizer(s, right - 16.0, cy);
            }
            Some(ActivityKind::Volume) => {
                let (level, muted) = s.volume;
                let off = muted || level < 0.005;
                let icon = if off {
                    ICON_MUTE
                } else if level < 0.34 {
                    ICON_VOL_1
                } else if level < 0.67 {
                    ICON_VOL_2
                } else {
                    ICON_VOL_3
                };
                self.text(icon, &self.fonts.icon[3], Rect { x: left + 20.0, y: cy - 14.0, w: 28.0, h: 28.0 }, WHITE, s.alpha);
                let track = Rect { x: left + 60.0, y: cy - 2.0, w: right - left - 84.0, h: 4.0 };
                self.round(track, 2.0, BUTTON_FILL_ON, s.alpha);
                let fill = Rect { w: track.w * level.clamp(0.0, 1.0) as f64, ..track };
                self.round(fill, 2.0, if muted { TERTIARY } else { WHITE }, s.alpha);
            }
            _ => {}
        }
        Ok(())
    }

    fn page(&self, s: &Scene) -> Result<()> {
        let m = s.media;
        let chips = m.sessions.len() > 1;
        let l = page_layout(s.shape.w);
        let a = s.alpha;
        self.artwork(m, l.art, 18.0, a)?;
        let (title, subtitle) = match &m.track {
            Some(t) => {
                let parts: Vec<&str> = [t.artist.as_str(), t.album.as_str()].into_iter().filter(|p| !p.is_empty()).collect();
                (t.title.clone(), parts.join(" · "))
            }
            None => ("Ничего не играет".to_string(), "Включите музыку в любом плеере".to_string()),
        };
        self.text(&title, &self.fonts.title, l.title, WHITE, a);
        self.text(&subtitle, &self.fonts.body, l.subtitle, SECONDARY, a);

        if let (true, Some(d)) = (m.track.is_some(), m.duration.filter(|d| !d.is_zero())) {
            let p = m.estimated_position(s.now).unwrap_or_default();
            self.round(l.bar, 2.0, BUTTON_FILL_ON, a);
            self.round(Rect { w: l.bar.w * (p.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0), ..l.bar }, 2.0, WHITE, a);
            self.text(&time(p), &self.fonts.caption, l.elapsed, SECONDARY, a);
            self.text(&format!("−{}", time(d.saturating_sub(p))), &self.fonts.caption_right, l.elapsed, SECONDARY, a);
        }

        let enabled = |on: bool| if on { a } else { a * 0.35 };
        self.text(ICON_PREV, &self.fonts.icon[1], l.prev, WHITE, enabled(m.track.is_some() && m.can_prev));
        self.round(l.play, 21.0, BUTTON_FILL, a);
        self.text(if m.playing { ICON_PAUSE } else { ICON_PLAY }, &self.fonts.icon[2], l.play, WHITE, enabled(m.can_play_pause));
        self.text(ICON_NEXT, &self.fonts.icon[1], l.next, WHITE, enabled(m.track.is_some() && m.can_next));

        if chips {
            let mut x = l.left;
            for (id, name) in &m.sessions {
                let selected = m.current.as_ref() == Some(id);
                let w = self.fonts.width(name, &self.fonts.chip) + 24.0;
                let r = Rect { x, y: l.chips_y, w, h: 26.0 };
                self.round(r, 13.0, if selected { BUTTON_FILL_ON } else { BUTTON_FILL }, a);
                self.text(name, &self.fonts.chip, Rect { x: x + 12.0, w: w - 24.0, ..r }, if selected { WHITE } else { SECONDARY }, a);
                x += w + 6.0;
            }
        }
        Ok(())
    }

    fn scene(&self, s: &Scene, clear: Rgba) -> Result<()> {
        unsafe {
            let dc = &self.dc;
            dc.BeginDraw();
            dc.Clear(Some(&color(clear, 1.0)));
            if let Some(o) = outline(s.shape, WINDOW_W / 2.0, SHOULDER_RADIUS) {
                let geometry = self.factory.CreatePathGeometry()?;
                let sink = geometry.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_WINDING);
                sink.BeginFigure(pt(o.start), D2D1_FIGURE_BEGIN_FILLED);
                for seg in &o.segs {
                    match *seg {
                        Seg::Line(to) => sink.AddLine(pt(to)),
                        Seg::Arc { to, rx, ry, clockwise } => sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: pt(to),
                            size: D2D_SIZE_F { width: rx as f32, height: ry as f32 },
                            rotationAngle: 0.0,
                            sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        }),
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&geometry, self.paint_brush((0.0, 0.0, 0.0, 1.0), 1.0), None);

                if s.alpha > 0.01 {
                    let (left, right) = (WINDOW_W / 2.0 - s.shape.w / 2.0, WINDOW_W / 2.0 + s.shape.w / 2.0);
                    dc.PushAxisAlignedClip(&Rect { x: left, y: 0.0, w: s.shape.w, h: s.shape.h }.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
                    let drawn = match s.mode {
                        IslandMode::Compact => self.compact(s, left, right),
                        IslandMode::Peek => self.peek(s, left, right),
                        IslandMode::Expanded => {
                            self.tabs(s, left);
                            if s.content == Some(ActivityKind::Agents) {
                                self.agents_page(s, left, right)
                            } else {
                                self.page(s)
                            }
                        }
                        _ => Ok(()),
                    };
                    dc.PopAxisAlignedClip();
                    drawn?;
                }
            }
            dc.EndDraw(None, None)
        }
    }
}

fn d3d_device(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
    }
    Ok(device.expect("D3D11CreateDevice returned no device"))
}

fn pixel_size(scale: f64) -> (u32, u32) {
    ((WINDOW_W * scale).ceil() as u32, (WINDOW_H * scale).ceil() as u32)
}

pub struct Gfx {
    painter: Painter,
    swap: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

impl Gfx {
    pub fn new(hwnd: HWND, scale: f64) -> Result<Self> {
        let device = d3d_device(D3D_DRIVER_TYPE_HARDWARE)?;
        let painter = Painter::new(&device)?;
        let (w, h) = pixel_size(scale);
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            painter.bind(&swap.GetBuffer::<IDXGISurface>(0)?, scale)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&device.cast::<IDXGIDevice>()?)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;
            Ok(Self { painter, swap, dcomp, _target: target, _visual: visual })
        }
    }

    pub fn render(&self, scene: &Scene) -> Result<()> {
        self.painter.scene(scene, CLEAR)?;
        unsafe {
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
            self.dcomp.Commit()
        }
    }
}

/// Renders to a 32-bit BMP on the software rasterizer: no window, no GPU, nothing on screen.
pub fn shot(path: &str, scene: &Scene, scale: f64) -> Result<()> {
    let device = d3d_device(D3D_DRIVER_TYPE_WARP)?;
    let painter = Painter::new(&device)?;
    let (w, h) = pixel_size(scale);
    let mut desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    unsafe {
        let mut target = None;
        device.CreateTexture2D(&desc, None, Some(&mut target))?;
        let target = target.expect("no render texture");
        painter.bind(&target.cast::<IDXGISurface>()?, scale)?;
        painter.scene(scene, SHOT_BACKDROP)?;

        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.expect("no staging texture");
        let ctx = device.GetImmediateContext()?;
        ctx.CopyResource(&staging, &target);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
        }
        ctx.Unmap(&staging, 0);
        std::fs::write(path, bmp(w, h, &pixels)).map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))
    }
}

fn bmp(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(54 + bgra.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + bgra.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes()); // top-down
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    out.extend_from_slice(bgra);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_buttons_sit_in_the_right_column_without_overlap() {
        let l = page_layout(560.0);
        assert!(l.prev.x + l.prev.w < l.play.x && l.play.x + l.play.w < l.next.x);
        assert!(l.prev.x > l.art.x + l.art.w);
        assert!(l.next.x + l.next.w <= WINDOW_W / 2.0 + 280.0 - PAGE_PADDING);
        assert!(l.play.y + l.play.h <= 200.0);
    }

    #[test]
    fn time_format() {
        assert_eq!(time(Duration::from_secs(65)), "1:05");
        assert_eq!(time(Duration::from_secs(3725)), "1:02:05");
    }
}
