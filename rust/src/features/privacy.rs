//! Микрофон и камера: the orange (mic) / green (camera) dots while one is in use, and a 3 s peek with the app name
//! when one switches on (C# `PrivacyFeature`, `PrivacyService`). Polls HKCU ConsentStore every 2 s only while started.
//! In use = `LastUsedTimeStart` > 0 and `LastUsedTimeStop` == 0. Read-only.

use super::battery::{draw_hud, show_hud, Hud};
use super::{Feature, FeatureCtx, Kind, PeekPayload};
use crate::platform::registry::HKCU;
use crate::platform::registry_watch::{read_qword, subkeys};
use crate::ui::render::{Draw, Rect};
use crate::ui::widgets::{GREEN, ORANGE};
use std::path::Path;
use std::time::{Duration, Instant};

const PEEK_KEY: &str = "privacy";
const POLL: Duration = Duration::from_secs(2);
const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\";
const ICON_MIC: &str = "\u{E720}";
const ICON_CAM: &str = "\u{E722}";

/// The first record in use (started, not stopped) → its app name. Records are (key, start, stop).
pub fn find_active(entries: impl IntoIterator<Item = (String, i64, i64)>) -> (bool, Option<String>) {
    entries.into_iter().find(|&(_, start, stop)| start > 0 && stop == 0).map_or((false, None), |(key, ..)| (true, Some(app_name_from_key(&key))))
}

/// «C:#Program Files#…#chrome.exe» → «Chrome»; «Microsoft.WindowsCamera_8wekyb3d8bbwe» → «WindowsCamera».
pub fn app_name_from_key(key: &str) -> String {
    let name = if key.contains('#') {
        let path = key.replace('#', "\\");
        Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        key.split('_').next().unwrap_or_default().rsplit('.').next().unwrap_or_default().to_string()
    };
    let mut c = name.chars();
    match c.next() {
        Some(f) if f.is_lowercase() => f.to_uppercase().chain(c).collect(),
        _ => name,
    }
}

/// ConsentStore records of `capability` (`microphone`, `webcam`), packaged and NonPackaged.
fn entries(capability: &str) -> Vec<(String, i64, i64)> {
    let root = format!("{STORE}{capability}");
    let record = |parent: &str, name: String| {
        let key = format!(r"{parent}\{name}");
        let read = |v| read_qword(HKCU, &key, v).unwrap_or(0) as i64;
        let (start, stop) = (read("LastUsedTimeStart"), read("LastUsedTimeStop"));
        (name, start, stop)
    };
    let mut out = Vec::new();
    for name in subkeys(HKCU, &root) {
        if name == "NonPackaged" {
            let np = format!(r"{root}\NonPackaged");
            out.extend(subkeys(HKCU, &np).into_iter().map(|sub| record(&np, sub)));
        } else {
            out.push(record(&root, name));
        }
    }
    out
}

/// One read of the registry: (mic in use, camera in use, the app).
fn read() -> (bool, bool, Option<String>) {
    let (mic, mic_app) = find_active(entries("microphone"));
    let (cam, cam_app) = find_active(entries("webcam"));
    (mic, cam, mic_app.or(cam_app))
}

/// «Микрофон включён» + app name; both → «Микрофон и камера включены».
fn describe(mic: bool, cam: bool, app: Option<String>) -> Hud {
    let (glyph, accent, title) = match (mic, cam) {
        (true, true) => (ICON_MIC, ORANGE, "Микрофон и камера включены"),
        (false, true) => (ICON_CAM, GREEN, "Камера включена"),
        _ => (ICON_MIC, ORANGE, "Микрофон включён"),
    };
    Hud { glyph, accent, title: title.into(), subtitle: app }
}

pub struct PrivacyFeature {
    ctx: FeatureCtx,
    running: bool,
    /// The last reading reported (None = the next one is the silent baseline).
    last: Option<(bool, bool, Option<String>)>,
    next_poll: Instant,
}

impl PrivacyFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), running: false, last: None, next_poll: Instant::now() }
    }

    fn poll(&mut self) {
        let now = read();
        if self.last.as_ref() == Some(&now) {
            return;
        }
        let (mic, cam, app) = now.clone();
        let switched_on = self.last.as_ref().is_some_and(|&(was_mic, was_cam, _)| (mic && !was_mic) || (cam && !was_cam));
        self.last = Some(now);
        self.ctx.hub().set_privacy(mic, cam);
        if switched_on {
            show_hud(&self.ctx, Kind::Privacy, PEEK_KEY, Duration::from_secs(3), false, 55, describe(mic, cam, app));
        }
    }
}

impl Feature for PrivacyFeature {
    fn kind(&self) -> Kind {
        Kind::Privacy
    }

    fn title(&self) -> &'static str {
        "Приватность"
    }

    fn glyph(&self) -> &'static str {
        ICON_MIC
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        draw_hud(d, r, payload);
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(ICON_MIC, 15.0, r, ORANGE);
    }

    fn tick(&mut self, now: Instant) -> bool {
        if self.running && now >= self.next_poll {
            self.next_poll = now + POLL;
            self.poll();
        }
        false
    }

    fn start(&mut self, _ctx: &FeatureCtx) {
        (self.running, self.last) = (true, None);
        self.poll(); // baseline: dots, no peek
        self.next_poll = Instant::now() + POLL;
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        (self.running, self.last) = (false, None);
        let mut hub = ctx.hub();
        hub.set_privacy(false, false);
        hub.dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if scenario == "privacy" {
            ctx.hub().set_privacy(true, true);
            show_hud(ctx, Kind::Privacy, PEEK_KEY, Duration::ZERO, true, 55, describe(true, false, Some("Zoom".into())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_app_from_its_consent_store_key() {
        assert_eq!(app_name_from_key("C:#Program Files#Google#Chrome#Application#chrome.exe"), "Chrome");
        assert_eq!(app_name_from_key("C:#Users#me#AppData#Local#Zoom#bin#Zoom.exe"), "Zoom");
        assert_eq!(app_name_from_key("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        assert_eq!(app_name_from_key("Microsoft.Windows.Cortana_cw5n1h2txyewy"), "Cortana");
    }

    #[test]
    fn in_use_means_started_and_not_stopped() {
        let (in_use, app) = find_active([
            ("Old.App_x".to_string(), 100, 200), // used and released
            ("Never.App_x".to_string(), 0, 0),   // never used
            ("C:#Tools#rec.exe".to_string(), 300, 0), // running now
        ]);
        assert!(in_use);
        assert_eq!(app.as_deref(), Some("Rec"));
    }

    #[test]
    fn nothing_in_use_gives_no_app() {
        assert_eq!(find_active([("A.B_x".to_string(), 5, 6)]), (false, None));
    }
}
