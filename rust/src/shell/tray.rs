//! Tray icon and menu: «Настройки», «Скрыть остров / Показать остров», «Перезапустить», «Выход» (task 08).
//! Menu commands call `App::open_settings`, `App::toggle_hidden`, `App::restart`, `App::quit`.

use crate::app::App;

pub struct Tray;

impl Tray {
    /// Shows the icon; None when it could not be added. Stub until task 08.
    pub fn install(_app: &App) -> Option<Tray> {
        None
    }
}
