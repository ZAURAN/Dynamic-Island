//! Раскладка и Caps Lock: a 1.2 s HUD when the input language of the foreground window or Caps Lock changes
//! (C# `KeyboardFeature`, `KeyboardService`). Polls at 4 Hz only while started; the first poll is a silent baseline.
//! Read-only: never changes the layout or the key state.

use super::battery::{draw_hud, show_hud, Hud, BLUE};
use super::{Feature, FeatureCtx, Kind, PeekPayload};
use crate::ui::render::{Draw, Rect};
use crate::ui::widgets::ORANGE;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SISO639LANGNAME, LOCALE_SNATIVELANGUAGENAME};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, VK_CAPITAL};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const PEEK_KEY: &str = "keyboard";
const SHOW_FOR: Duration = Duration::from_millis(1200);
const POLL: Duration = Duration::from_millis(250);
const ICON: &str = "\u{E765}";

/// «RU» + «Русская», «EN» + «English»; other languages: ISO code + native language name; unknown → hex id + «Раскладка».
pub fn describe_layout(lang_id: u16) -> (String, String) {
    let info = |locale: &[u16], what: u32| {
        let mut buf = [0u16; 128];
        let n = unsafe { GetLocaleInfoEx(PCWSTR(locale.as_ptr()), what, Some(&mut buf)) };
        String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
    };
    let mut locale = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(lang_id as u32, Some(&mut locale), 0) };
    let code = if n > 0 { info(&locale, LOCALE_SISO639LANGNAME).to_uppercase() } else { String::new() };
    if code.is_empty() {
        return (format!("{lang_id:04X}"), "Раскладка".into());
    }
    let name = match code.as_str() {
        "RU" => "Русская".into(),
        "EN" => "English".into(),
        _ => capitalize(info(&locale, LOCALE_SNATIVELANGUAGENAME).split(' ').next().unwrap_or_default()),
    };
    (code, name)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn layout(code: &str, name: &str) -> Hud {
    Hud { glyph: ICON, accent: BLUE, title: format!("{code} · {name}"), subtitle: None }
}

fn caps(on: bool) -> Hud {
    Hud { glyph: ICON, accent: if on { ORANGE } else { BLUE }, title: (if on { "Caps Lock включён" } else { "Caps Lock выключен" }).into(), subtitle: None }
}

/// Language id of the foreground window's keyboard layout; 0 without a foreground window.
fn foreground_lang() -> u16 {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return 0;
        }
        let tid = GetWindowThreadProcessId(hwnd, None);
        (GetKeyboardLayout(tid).0 as usize & 0xFFFF) as u16
    }
}

pub struct KeyboardFeature {
    ctx: FeatureCtx,
    running: bool,
    lang: Option<u16>,
    caps: Option<bool>,
    next_poll: Instant,
}

impl KeyboardFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), running: false, lang: None, caps: None, next_poll: Instant::now() }
    }

    fn show(&self, hud: Hud, duration: Duration, sticky: bool) {
        show_hud(&self.ctx, Kind::Keyboard, PEEK_KEY, duration, sticky, 30, hud);
    }

    fn poll(&mut self) {
        let on = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
        if self.caps.is_some_and(|was| was != on) {
            self.show(caps(on), SHOW_FOR, false);
        }
        self.caps = Some(on);
        let lang = foreground_lang();
        if lang == 0 {
            return; // no foreground window: keep the last known layout
        }
        let changed = self.lang.is_some_and(|l| l != lang);
        self.lang = Some(lang);
        if changed {
            let (code, name) = describe_layout(lang);
            self.show(layout(&code, &name), SHOW_FOR, false);
        }
    }
}

impl Feature for KeyboardFeature {
    fn kind(&self) -> Kind {
        Kind::Keyboard
    }

    fn title(&self) -> &'static str {
        "Раскладка"
    }

    fn glyph(&self) -> &'static str {
        ICON
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        draw_hud(d, r, payload);
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(ICON, 15.0, r, BLUE);
    }

    fn tick(&mut self, now: Instant) -> bool {
        if self.running && now >= self.next_poll {
            self.next_poll = now + POLL;
            self.poll();
        }
        false
    }

    fn start(&mut self, _ctx: &FeatureCtx) {
        (self.running, self.lang, self.caps) = (true, None, None);
        self.poll();
        self.next_poll = Instant::now() + POLL;
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.running = false;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, _ctx: &FeatureCtx, scenario: &str) {
        match scenario {
            "layout" => self.show(layout("RU", "Русская"), Duration::ZERO, true),
            "layout-caps" => self.show(caps(true), Duration::ZERO, true),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::describe_layout;

    #[test]
    fn describes_a_layout_by_language_id() {
        assert_eq!(describe_layout(0x0419), ("RU".into(), "Русская".into()));
        assert_eq!(describe_layout(0x0409), ("EN".into(), "English".into()));
        assert_eq!(describe_layout(0x0407), ("DE".into(), "Deutsch".into()));
    }
}
