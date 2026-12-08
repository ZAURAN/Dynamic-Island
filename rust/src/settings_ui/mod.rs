//! The settings window (task 09): a second window with the same drawing, in the Windows theme.

use crate::app::{log, App};

/// The open window; lives in `App::settings_window`.
pub struct SettingsWindow;

/// Opens the window, or focuses it when already open. Stub until task 09.
pub fn open_or_focus(app: &mut App) {
    if app.settings_window.is_none() {
        log::info("settings window requested (not implemented yet)");
    }
}
