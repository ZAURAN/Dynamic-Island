//! The chat hotkey choices (D01, C# `HotkeyChoices`) and who holds the hotkey right now (C# `ChatHotkeyState`):
//! written by the chat feature, read by the settings window through `active()`, `is_busy()`, `status()`.

use crate::app::settings::AppSettings;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
const VK_SPACE: u32 = 0x20;
const VK_I: u32 = 0x49;

#[derive(Debug, PartialEq, Eq)]
pub struct HotkeyChoice {
    pub id: &'static str,
    /// `MOD_*` of `RegisterHotKey`.
    pub mods: u32,
    pub vk: u32,
}

/// The offered combos, in fallback order.
pub static ALL: [HotkeyChoice; 4] = [
    HotkeyChoice { id: "Ctrl+Alt+Space", mods: MOD_CONTROL | MOD_ALT, vk: VK_SPACE },
    HotkeyChoice { id: "Ctrl+Shift+Space", mods: MOD_CONTROL | MOD_SHIFT, vk: VK_SPACE },
    HotkeyChoice { id: "Alt+Shift+Space", mods: MOD_ALT | MOD_SHIFT, vk: VK_SPACE },
    HotkeyChoice { id: "Ctrl+Alt+I", mods: MOD_CONTROL | MOD_ALT, vk: VK_I },
];

/// The combo with this id (case-insensitive); unknown or missing → the default, `Ctrl+Alt+Space`.
pub fn find(id: Option<&str>) -> &'static HotkeyChoice {
    id.and_then(|id| ALL.iter().find(|c| c.id.eq_ignore_ascii_case(id))).unwrap_or(&ALL[0])
}

/// The preferred combo first, then the others in `ALL` order.
pub fn order(preferred: Option<&str>) -> Vec<&'static HotkeyChoice> {
    let first = find(preferred);
    std::iter::once(first).chain(ALL.iter().filter(|c| !std::ptr::eq(*c, first))).collect()
}

#[derive(Debug, Default)]
pub struct HotkeyState {
    pub active: Option<&'static HotkeyChoice>,
    /// Ids of combos another program holds.
    pub busy: Vec<&'static str>,
}

/// Tries the candidates in order; the first that registers wins. Taken ones go to `state.busy`.
pub fn claim(candidates: &[&'static HotkeyChoice], mut try_register: impl FnMut(&HotkeyChoice) -> bool, state: &mut HotkeyState) -> Option<&'static HotkeyChoice> {
    for &c in candidates {
        if try_register(c) {
            state.busy.retain(|b| *b != c.id);
            state.active = Some(c);
            return Some(c);
        }
        if !state.busy.contains(&c.id) {
            state.busy.push(c.id);
        }
    }
    state.active = None;
    None
}

static STATE: Mutex<HotkeyState> = Mutex::new(HotkeyState { active: None, busy: Vec::new() });
static VERSION: AtomicU64 = AtomicU64::new(0);

/// The process-wide state; the chat feature changes it through this.
pub fn update<R>(f: impl FnOnce(&mut HotkeyState) -> R) -> R {
    let r = f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()));
    VERSION.fetch_add(1, Ordering::Relaxed);
    r
}

/// The combo the chat holds now (None: off, chat disabled, or every combo taken).
pub fn active() -> Option<&'static HotkeyChoice> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).active
}

/// Another program holds this combo (settings: «— занято» unless it is ours).
pub fn is_busy(id: &str) -> bool {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.busy.contains(&id) && s.active.map(|a| a.id) != Some(id)
}

/// Grows on every change of the state: the settings window redraws its status when it moves.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The status line under the combo picker in the settings (C# `SettingsWindow.HotkeyStatus`).
pub fn status(s: &AppSettings) -> String {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    status_of(&st, s)
}

fn status_of(st: &HotkeyState, s: &AppSettings) -> String {
    if !s.chat_hotkey {
        return "Выключено".into();
    }
    if let Some(a) = st.active {
        let note = if a.id != find(Some(&s.chat_hotkey_combo)).id { " (выбранное занято другой программой)" } else { "" };
        return format!("Сейчас активно: {}{note}", a.id);
    }
    if !s.features.chat {
        return "Чат выключен в «Активностях»".into();
    }
    if st.busy.len() >= ALL.len() { "Все сочетания заняты другими программами" } else { "Пока не назначено" }.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&HotkeyChoice]) -> Vec<&'static str> {
        v.iter().map(|c| c.id).collect()
    }

    #[test]
    fn the_offered_combos_are_the_four_from_d01_in_fallback_order() {
        assert_eq!(ALL.iter().map(|c| c.id).collect::<Vec<_>>(), ["Ctrl+Alt+Space", "Ctrl+Shift+Space", "Alt+Shift+Space", "Ctrl+Alt+I"]);
        assert_eq!((ALL[3].mods, ALL[3].vk), (0x2 | 0x1, 'I' as u32));
    }

    #[test]
    fn unknown_or_missing_id_means_the_default() {
        assert_eq!(find(None).id, "Ctrl+Alt+Space");
        assert_eq!(find(Some("Win+Q")).id, "Ctrl+Alt+Space");
        assert_eq!(find(Some("Alt+Shift+Space")).id, "Alt+Shift+Space");
    }

    #[test]
    fn order_puts_the_preferred_first_then_the_rest_as_listed() {
        assert_eq!(ids(&order(Some("Alt+Shift+Space"))), ["Alt+Shift+Space", "Ctrl+Alt+Space", "Ctrl+Shift+Space", "Ctrl+Alt+I"]);
    }

    #[test]
    fn claim_skips_taken_combos_and_remembers_them() {
        let mut state = HotkeyState::default();
        let mut tried = Vec::new();
        let won = claim(
            &order(None),
            |c| {
                tried.push(c.id);
                c.id == "Alt+Shift+Space"
            },
            &mut state,
        );
        assert_eq!(won.map(|c| c.id), Some("Alt+Shift+Space"));
        assert_eq!(tried, ["Ctrl+Alt+Space", "Ctrl+Shift+Space", "Alt+Shift+Space"], "stops at the first free one");
        let mut busy = state.busy.clone();
        busy.sort();
        assert_eq!(busy, ["Ctrl+Alt+Space", "Ctrl+Shift+Space"]);
        assert!(std::ptr::eq(state.active.unwrap(), won.unwrap()));
        let mut s = AppSettings::default();
        assert_eq!(status_of(&state, &s), "Сейчас активно: Alt+Shift+Space (выбранное занято другой программой)");
        s.chat_hotkey = false;
        assert_eq!(status_of(&state, &s), "Выключено");
    }

    #[test]
    fn claim_with_everything_taken_gives_null_and_no_active_combo() {
        let mut state = HotkeyState::default();
        let all: Vec<_> = ALL.iter().collect();
        assert_eq!(claim(&all, |_| false, &mut state), None);
        assert_eq!(state.active, None);
        assert_eq!(state.busy.len(), 4);
        assert_eq!(status_of(&state, &AppSettings::default()), "Все сочетания заняты другими программами");
    }
}
