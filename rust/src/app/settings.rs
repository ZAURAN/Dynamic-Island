//! `settings.json`, the same file the C# version reads and writes: camelCase, string enums, 2-space indent,
//! atomic writes. Missing → defaults; corrupt → `settings.json.broken-<yyyyMMdd-HHmmss>` and defaults;
//! unknown fields survive a rewrite. UI thread only.

use crate::island::Kind;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

pub const DEFAULT_PORT: i32 = 47823;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum IdleStyle {
    #[default]
    Pill,
    Sliver,
    Hidden,
}

/// «Форма острова»: a capsule floating below the screen edge, or «монобровь» grown out of the edge like a MacBook's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum IslandShape {
    #[default]
    Island,
    Notch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum ChatProvider {
    #[default]
    Claude,
    Codex,
}

/// System.Text.Json's string-enum converter: names in any case, or the numeric value.
fn enum_value<'de, D: Deserializer<'de>, T: Copy>(d: D, all: &[(&str, T)]) -> Result<T, D::Error> {
    let v = Value::deserialize(d)?;
    let found = match &v {
        Value::String(s) => all.iter().find(|(name, _)| name.eq_ignore_ascii_case(s.trim())),
        Value::Number(n) => n.as_u64().and_then(|i| all.get(i as usize)),
        _ => None,
    };
    found.map(|(_, t)| *t).ok_or_else(|| serde::de::Error::custom(format!("unknown value {v}")))
}

impl<'de> Deserialize<'de> for IdleStyle {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        enum_value(d, &[("Pill", Self::Pill), ("Sliver", Self::Sliver), ("Hidden", Self::Hidden)])
    }
}

impl<'de> Deserialize<'de> for IslandShape {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        enum_value(d, &[("Island", Self::Island), ("Notch", Self::Notch)])
    }
}

impl<'de> Deserialize<'de> for ChatProvider {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        enum_value(d, &[("Claude", Self::Claude), ("Codex", Self::Codex)])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureToggles {
    pub media: bool,
    pub agents: bool,
    pub chat: bool,
    pub timer: bool,
    pub volume_hud: bool,
    pub battery: bool,
    pub keyboard: bool,
    pub privacy: bool,
    pub downloads: bool,
    // not C# fields: written only when switched from the default, so a C# file rewrites unchanged
    #[serde(skip_serializing_if = "is_true")]
    pub network: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub headphones: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub brightness: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for FeatureToggles {
    fn default() -> Self {
        Self {
            media: true,
            agents: true,
            chat: true,
            timer: true,
            volume_hud: true,
            battery: true,
            keyboard: true,
            privacy: true,
            downloads: true,
            network: true,
            headphones: true,
            brightness: true,
            extra: Map::new(),
        }
    }
}

impl FeatureToggles {
    /// Kinds without a toggle (Onboarding) are always on.
    pub fn is_enabled(&self, kind: Kind) -> bool {
        match kind {
            Kind::Media => self.media,
            Kind::Agents => self.agents,
            Kind::Chat => self.chat,
            Kind::Timer => self.timer,
            Kind::Volume => self.volume_hud,
            Kind::Battery => self.battery,
            Kind::Keyboard => self.keyboard,
            Kind::Privacy => self.privacy,
            Kind::Downloads => self.downloads,
            Kind::Network => self.network,
            Kind::Headphones => self.headphones,
            Kind::Brightness => self.brightness,
            Kind::Onboarding => true,
        }
    }

    pub fn set(&mut self, kind: Kind, on: bool) {
        let field = match kind {
            Kind::Media => &mut self.media,
            Kind::Agents => &mut self.agents,
            Kind::Chat => &mut self.chat,
            Kind::Timer => &mut self.timer,
            Kind::Volume => &mut self.volume_hud,
            Kind::Battery => &mut self.battery,
            Kind::Keyboard => &mut self.keyboard,
            Kind::Privacy => &mut self.privacy,
            Kind::Downloads => &mut self.downloads,
            Kind::Network => &mut self.network,
            Kind::Headphones => &mut self.headphones,
            Kind::Brightness => &mut self.brightness,
            Kind::Onboarding => return,
        };
        *field = on;
    }
}

/// Field order = the C# declaration order, so a rewrite of a C#-written file is byte-identical.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub schema_version: i32,
    pub first_run_done: bool,
    pub autostart: bool,
    /// `None` = primary monitor.
    pub monitor_device_name: Option<String>,
    pub hide_in_fullscreen: bool,
    pub tuck_over_windows: bool,
    pub idle_style: IdleStyle,
    pub features: FeatureToggles,
    pub default_chat_provider: ChatProvider,
    pub chat_hotkey: bool,
    pub chat_hotkey_combo: String,
    pub claude_connected: bool,
    pub codex_approvals_connected: bool,
    pub approvals_in_island: bool,
    /// Clamped to 15..300 on load and save.
    pub approval_timeout_sec: i32,
    /// 1024..65535, else 47823.
    pub hook_port: i32,
    /// 32 lowercase hex chars, generated on first load if empty.
    pub hook_token: String,
    /// «Размер острова»: 0.85 / 1.0 / 1.2, clamped to 0.75..1.4. Not a C# field (C# ignores it): written only when
    /// not 1, so a C# file rewrites unchanged.
    #[serde(skip_serializing_if = "is_one")]
    pub island_scale: f64,
    /// «Форма острова». Not a C# field either: written only when not the default.
    #[serde(skip_serializing_if = "is_island")]
    pub island_shape: IslandShape,
    /// The timer's «Своё время», 1..600 minutes. Not a C# field either: written only when not the default.
    #[serde(skip_serializing_if = "is_default_timer")]
    pub timer_minutes: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            first_run_done: false,
            autostart: true,
            monitor_device_name: None,
            hide_in_fullscreen: true,
            tuck_over_windows: true,
            idle_style: IdleStyle::Pill,
            features: FeatureToggles::default(),
            default_chat_provider: ChatProvider::Claude,
            chat_hotkey: true,
            chat_hotkey_combo: "Ctrl+Alt+Space".into(),
            claude_connected: false,
            codex_approvals_connected: false,
            approvals_in_island: true,
            approval_timeout_sec: 60,
            hook_port: DEFAULT_PORT,
            hook_token: String::new(),
            island_scale: 1.0,
            island_shape: IslandShape::Island,
            timer_minutes: DEFAULT_TIMER_MINUTES,
            extra: Map::new(),
        }
    }
}

impl AppSettings {
    pub fn port(&self) -> u16 {
        u16::try_from(self.hook_port).unwrap_or(DEFAULT_PORT as u16)
    }

    pub fn normalize(&mut self) {
        self.island_scale = crate::island::layout::clamp_scale(self.island_scale);
        self.approval_timeout_sec = self.approval_timeout_sec.clamp(15, 300);
        self.timer_minutes = self.timer_minutes.clamp(1, MAX_TIMER_MINUTES);
        if !(1024..=65535).contains(&self.hook_port) {
            self.hook_port = DEFAULT_PORT;
        }
    }

    /// A fresh token when the current one is not 32 hex chars; true if it changed.
    pub fn ensure_token(&mut self) -> bool {
        if self.hook_token.len() == 32 && self.hook_token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        let mut bytes = [0u8; 16];
        unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().expect("system RNG");
        self.hook_token = bytes.iter().map(|b| format!("{b:02x}")).collect();
        true
    }
}

fn is_true(on: &bool) -> bool {
    *on
}

const DEFAULT_TIMER_MINUTES: u32 = 15;
pub const MAX_TIMER_MINUTES: u32 = 600;

fn is_default_timer(m: &u32) -> bool {
    *m == DEFAULT_TIMER_MINUTES
}

fn is_one(k: &f64) -> bool {
    *k == 1.0
}

fn is_island(s: &IslandShape) -> bool {
    *s == IslandShape::Island
}

/// Renames keys that match `defaults`' keys ignoring case to their camelCase spelling (the last one wins, as in
/// System.Text.Json with `PropertyNameCaseInsensitive`) and drops known keys set to `null` (→ the default).
fn canonical(map: Map<String, Value>, defaults: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (key, value) in map {
        match defaults.keys().find(|k| k.eq_ignore_ascii_case(&key)) {
            Some(known) if value.is_null() => {
                out.shift_remove(known);
            }
            Some(known) => {
                out.shift_remove(known);
                out.insert(known.clone(), value);
            }
            None => {
                out.insert(key, value);
            }
        }
    }
    out
}

/// `settings.json` text → settings, read the way the C# store reads it; None = broken.
fn parse(text: &str) -> Option<AppSettings> {
    let Value::Object(root) = serde_json::from_str(text).ok()? else { return None };
    let Value::Object(defaults) = serde_json::to_value(AppSettings::default()).ok()? else { return None };
    let mut root = canonical(root, &defaults);
    if let (Some(Value::Object(features)), Some(Value::Object(known))) = (root.get_mut("features"), defaults.get("features")) {
        *features = canonical(std::mem::take(features), known);
    }
    serde_json::from_value(Value::Object(root)).ok()
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Never fails: a broken file is moved aside, an unreadable one is left alone and not overwritten.
    pub fn load(&self) -> AppSettings {
        let (mut s, persist) = match fs::read(&self.path) {
            Ok(bytes) => match std::str::from_utf8(&bytes).ok().and_then(|t| parse(t.trim_start_matches('\u{feff}'))) {
                Some(s) => (s, true),
                None => {
                    self.move_aside();
                    (AppSettings::default(), true)
                }
            },
            Err(e) if e.kind() == ErrorKind::NotFound => (AppSettings::default(), true),
            // locked or unreadable: don't overwrite what we couldn't read
            Err(_) => (AppSettings::default(), false),
        };
        let generated = s.ensure_token();
        s.normalize();
        if generated && persist {
            _ = self.write(&s);
        }
        s
    }

    fn write(&self, s: &AppSettings) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
        let tmp = PathBuf::from(format!("{}.tmp", self.path.display()));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &self.path).inspect_err(|_| {
            _ = fs::remove_file(&tmp);
        })
    }

    fn move_aside(&self) {
        let mut target = PathBuf::from(format!("{}.broken-{}", self.path.display(), crate::app::log::stamp()));
        if target.exists() {
            target = PathBuf::from(format!("{}-{:06x}", target.display(), std::process::id() ^ crate::agents::server::now_ms() as u32 & 0xFF_FFFF));
        }
        _ = fs::rename(&self.path, target); // best effort: defaults load anyway
    }

    /// Normalizes, then writes atomically (temp file in the same folder, then rename over).
    pub fn save(&self, s: &mut AppSettings) -> std::io::Result<()> {
        s.normalize();
        self.write(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("di-settings-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// Our own output for a full set of fields (camelCase, string enums, 2-space indent).
    const OURS: &str = r#"{
  "schemaVersion": 1,
  "firstRunDone": true,
  "autostart": false,
  "monitorDeviceName": "\\\\.\\DISPLAY2",
  "hideInFullscreen": true,
  "tuckOverWindows": false,
  "idleStyle": "Sliver",
  "features": {
    "media": true,
    "agents": true,
    "chat": false,
    "timer": true,
    "volumeHud": false,
    "battery": true,
    "keyboard": true,
    "privacy": true,
    "downloads": true
  },
  "defaultChatProvider": "Codex",
  "chatHotkey": true,
  "chatHotkeyCombo": "Ctrl+Shift+Space",
  "claudeConnected": true,
  "codexApprovalsConnected": false,
  "approvalsInIsland": true,
  "approvalTimeoutSec": 90,
  "hookPort": 47823,
  "hookToken": "0123456789abcdef0123456789abcdef"
}"#;

    #[test]
    fn our_file_reads_and_rewrites_byte_for_byte() {
        let d = temp("csharp");
        let f = d.join("settings.json");
        fs::write(&f, OURS).unwrap();
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!((s.idle_style, s.default_chat_provider, s.approval_timeout_sec), (IdleStyle::Sliver, ChatProvider::Codex, 90));
        assert_eq!(s.monitor_device_name.as_deref(), Some("\\\\.\\DISPLAY2"));
        assert!(!s.features.chat && !s.features.volume_hud && s.claude_connected && !s.autostart);
        assert_eq!(fs::read_to_string(&f).unwrap(), OURS, "a valid token is not rewritten on load");
        store.save(&mut s).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), OURS);
        assert_eq!(files(&d), ["settings.json"], "no temp file left behind");
    }

    #[test]
    fn missing_file_gives_defaults_and_a_token_generated_once() {
        let d = temp("missing");
        let store = SettingsStore::new(d.join("settings.json"));
        let s = store.load();
        assert!(s.autostart && s.hide_in_fullscreen && s.features.media && s.features.privacy && s.features.volume_hud);
        assert_eq!((s.idle_style, s.approval_timeout_sec, s.port()), (IdleStyle::Pill, 60, 47823));
        assert!(s.hook_token.len() == 32 && s.hook_token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert_eq!(SettingsStore::new(d.join("settings.json")).load().hook_token, s.hook_token);
    }

    #[test]
    fn corrupt_file_is_moved_aside_and_defaults_load() {
        let d = temp("corrupt");
        let f = d.join("settings.json");
        fs::write(&f, "{ \"idleStyle\": \"Sliver\", oops").unwrap();
        assert_eq!(SettingsStore::new(&f).load().idle_style, IdleStyle::Pill);
        let broken: Vec<String> = files(&d).into_iter().filter(|n| n.starts_with("settings.json.broken-")).collect();
        assert_eq!(broken.len(), 1);
        let stamp = &broken[0]["settings.json.broken-".len()..];
        assert!(stamp.len() == 15 && stamp.as_bytes()[8] == b'-' && stamp.bytes().enumerate().all(|(i, b)| i == 8 || b.is_ascii_digit()), "{stamp}");
        assert_eq!(fs::read_to_string(d.join(&broken[0])).unwrap(), "{ \"idleStyle\": \"Sliver\", oops");
    }

    #[test]
    fn unknown_fields_survive_enums_ignore_case_and_numbers_are_clamped() {
        let d = temp("unknown");
        let f = d.join("settings.json");
        fs::write(&f, "{ \"futureThing\": {\"a\":1}, \"idleStyle\": \"hidden\", \"approvalTimeoutSec\": 5, \"hookPort\": 70000, \"features\": {\"timer\": false, \"later\": 2}, \"hookToken\": \"0123456789abcdef0123456789abcdef\" }").unwrap();
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!((s.idle_style, s.approval_timeout_sec, s.hook_port), (IdleStyle::Hidden, 15, 47823));
        assert!(!s.features.timer && s.features.media);
        store.save(&mut s).unwrap();
        let back: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(back["futureThing"]["a"], 1);
        assert_eq!(back["features"]["later"], 2);
        assert_eq!(back["idleStyle"], "Hidden");
        fs::write(&f, "{ \"approvalTimeoutSec\": 1000 }").unwrap();
        assert_eq!(store.load().approval_timeout_sec, 300);
    }

    /// What the C# `SettingsStore` really writes: CRLF line ends, `+` escaped as `\u002B` (System.Text.Json default encoder).
    const CSHARP: &str = "{\r\n  \"schemaVersion\": 1,\r\n  \"firstRunDone\": true,\r\n  \"autostart\": true,\r\n  \"monitorDeviceName\": null,\r\n  \"hideInFullscreen\": false,\r\n  \"tuckOverWindows\": true,\r\n  \"idleStyle\": \"Hidden\",\r\n  \"features\": {\r\n    \"media\": false,\r\n    \"agents\": true,\r\n    \"chat\": true,\r\n    \"timer\": true,\r\n    \"shelf\": false,\r\n    \"volumeHud\": true,\r\n    \"battery\": true,\r\n    \"keyboard\": false,\r\n    \"privacy\": true,\r\n    \"downloads\": true\r\n  },\r\n  \"defaultChatProvider\": \"Claude\",\r\n  \"chatHotkey\": false,\r\n  \"chatHotkeyCombo\": \"Ctrl\\u002BAlt\\u002BSpace\",\r\n  \"claudeConnected\": false,\r\n  \"codexApprovalsConnected\": true,\r\n  \"approvalsInIsland\": false,\r\n  \"approvalTimeoutSec\": 120,\r\n  \"hookPort\": 48000,\r\n  \"hookToken\": \"abcdefabcdefabcdefabcdefabcdef12\"\r\n}";

    #[test]
    fn a_csharp_file_reads_and_writes_back_without_losing_fields_or_values() {
        let d = temp("csharp-crlf");
        let f = d.join("settings.json");
        fs::write(&f, CSHARP).unwrap();
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!((s.idle_style, s.chat_hotkey_combo.as_str(), s.hook_port, s.approval_timeout_sec), (IdleStyle::Hidden, "Ctrl+Alt+Space", 48000, 120));
        assert!(!s.features.media && s.features.extra["shelf"] == false && !s.features.keyboard && s.codex_approvals_connected && !s.approvals_in_island);
        store.save(&mut s).unwrap();
        let back: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(CSHARP).unwrap());
        assert_eq!(files(&d), ["settings.json"]);
    }

    #[test]
    fn keys_ignore_case_and_nulls_mean_defaults_like_csharp() {
        let d = temp("case");
        let f = d.join("settings.json");
        let token = "0123456789abcdef0123456789abcdef";
        fs::write(&f, format!("{{ \"IDLESTYLE\": \"sliver\", \"HookToken\": \"{token}\", \"features\": null, \"approvalTimeoutSec\": null, \"Features\": {{ \"Timer\": false, \"chat\": null }}, \"monitorDeviceName\": null }}")).unwrap();
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!(files(&d), ["settings.json"], "not moved aside as broken");
        assert_eq!((s.idle_style, s.hook_token.as_str(), s.approval_timeout_sec), (IdleStyle::Sliver, token, 60));
        assert!(!s.features.timer && s.features.chat && s.features.media);
        store.save(&mut s).unwrap();
        let text = fs::read_to_string(&f).unwrap();
        assert_eq!(text.to_lowercase().matches("\"hooktoken\"").count(), 1, "one token key: {text}");
        assert!(!text.contains("HookToken") && !text.contains("IDLESTYLE") && !text.contains("\"Features\""));
    }

    #[test]
    fn new_features_are_on_by_default_and_stay_out_of_the_file_until_switched_off() {
        let d = temp("new-features");
        let f = d.join("settings.json");
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        for kind in [Kind::Network, Kind::Headphones, Kind::Brightness] {
            assert!(s.features.is_enabled(kind), "{kind:?}");
        }
        assert!(!fs::read_to_string(&f).unwrap().contains("network"));
        s.features.set(Kind::Network, false);
        store.save(&mut s).unwrap();
        assert!(fs::read_to_string(&f).unwrap().contains("\"network\": false"));
        let back = store.load().features;
        assert!(!back.network && back.headphones && back.brightness);
    }

    #[test]
    fn timer_minutes_are_clamped_and_written_only_when_set() {
        let f = temp("timer").join("settings.json");
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert!(!fs::read_to_string(&f).unwrap().contains("timerMinutes"), "the default stays out of the C# file");
        s.timer_minutes = 90;
        store.save(&mut s).unwrap();
        assert_eq!(store.load().timer_minutes, 90);
        fs::write(&f, "{ \"timerMinutes\": 0 }").unwrap();
        assert_eq!(store.load().timer_minutes, 1);
    }

    #[test]
    fn island_scale_defaults_to_one_is_clamped_and_written_only_when_set() {
        let d = temp("scale");
        let f = d.join("settings.json");
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!(s.island_scale, 1.0);
        assert!(!fs::read_to_string(&f).unwrap().contains("islandScale"), "the default stays out of the C# file");
        s.island_scale = 1.2;
        store.save(&mut s).unwrap();
        assert!(fs::read_to_string(&f).unwrap().contains("\"islandScale\": 1.2"));
        assert_eq!(store.load().island_scale, 1.2);
        fs::write(&f, "{ \"islandScale\": 3 }").unwrap();
        assert_eq!(store.load().island_scale, 1.4);
        fs::write(&f, "{ \"islandScale\": 0.1 }").unwrap();
        assert_eq!(store.load().island_scale, 0.75);
    }

    #[test]
    fn island_shape_defaults_to_the_island_and_is_written_only_when_set() {
        let d = temp("shape");
        let f = d.join("settings.json");
        let store = SettingsStore::new(&f);
        let mut s = store.load();
        assert_eq!(s.island_shape, IslandShape::Island);
        assert!(!fs::read_to_string(&f).unwrap().contains("islandShape"), "the default stays out of the C# file");
        s.island_shape = IslandShape::Notch;
        store.save(&mut s).unwrap();
        assert!(fs::read_to_string(&f).unwrap().contains("\"islandShape\": \"Notch\""));
        assert_eq!(store.load().island_shape, IslandShape::Notch);
    }
}
