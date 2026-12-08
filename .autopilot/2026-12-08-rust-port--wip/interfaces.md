# Границы и правила проекта

## Правила проекта
- Рабочая папка репозитория `E:\Мои софты\dynamic-island`. Rust-крейт — `rust/` (`rust/Cargo.toml`). C#-код (`src/`, `tests/`) — **образец, не трогать** (читать можно и нужно: поведение, числа, тексты, эталоны тестов).
- Rust 1.99 stable, edition 2021. Крейты: `windows 0.62.2`, `windows-numerics 0.3.1`, `serde`, `serde_json` (`preserve_order`), build-dep `embed-resource`, `sha1_smol`. **Другие крейты не добавлять** — нужен ещё один → вернуть `BLOCKED` с именем.
- Фичи `windows`-крейта включает таск 01 все сразу; таск, которому не хватило фичи, может добавить её строкой в `Cargo.toml` (единственная разрешённая правка чужого файла, одна строка в списке `features`).
- **TMP/TEMP — ASCII-папка на E:** (`E:\di-tmp-f1`): путь с кириллицей и нехватка места на C: ломают сборку/тесты. Все команды:
  - сборка: `cargo build --manifest-path rust/Cargo.toml` (и `--release` для проверки exe)
  - проверка «готово»: `cargo test --manifest-path rust/Cargo.toml` + `cargo build --release --manifest-path rust/Cargo.toml` — оба без ошибок; предупреждения не плодить
  - один модуль: `cargo test --manifest-path rust/Cargo.toml <путь::модуля>`
  - `CARGO_TARGET_DIR` не менять (общий `rust/target`); параллельные исполнители ждут блокировку cargo — это нормально.
- Запуск exe: **только** с `--data-dir <tmp>` и/или `--demo` / `--shot`, плюс `--claude-settings <tmp>`, `--codex-home <tmp>`, `--port <свободный>`. Без них — настоящие `%APPDATA%`, Run, порт 47823 и мьютекс пользователя. На компьютере запущен установленный остров пользователя — **не трогать, не убивать**.
- Снимки: `rust\target\debug\DynamicIsland.exe --shot <png> <сцена>` (вне экрана, через D2D в битмап) в `shots/rust/` (папка `shots/` в .gitignore). Смотреть PNG инструментом Read.
- Git не трогать (коммиты делает оркестратор). Не трогать `.autopilot/`, `AGENTS.md`, `CLAUDE.md`, C#-код.
- Тексты интерфейса — по-русски, дословно как в C# (брать строки из C#-кода).
- Договорились (прошлые сборки): остров — капсула под краем экрана, не «вырез»; полоска над вкладками браузера прижимается к самой кромке (зазор 0), обычные состояния — с зазором 8 DIP; компакт с музыкой 140 DIP.

## Границы, решённые в спецификации

### Раскладка модулей `rust/src/`
```
main.rs                 вход: разбор аргументов, ранние выходы (--disconnect-all, второй экземпляр), запуск App
app/    args.rs paths.rs settings.rs log.rs instance.rs ui_thread.rs
island/ layout.rs shape.rs presenter.rs motion.rs (Spring, HoverDwell) peek.rs (PeekQueue) hub.rs (ActivityHub)
ui/     window.rs (окно острова, ввод, хит-тест, DnD-приём) render.rs (D3D/DComp/D2D, текст, значки) widgets.rs (общие рисовалки: текст, значок, кнопка-пилюля, прогресс, переключатель, сегменты, прокрутка) shot.rs (--shot)
platform/ foreground.rs monitors.rs registry.rs (+ остальные — по таскам вишек)
features/ mod.rs (трейт, реестр, FeatureCtx) media.rs volume.rs agents.rs chat.rs timer.rs shelf.rs battery.rs keyboard.rs privacy.rs downloads.rs onboarding.rs
agents/ hub.rs mapper.rs server.rs hooks.rs codex.rs   (из нынешних agents.rs / agent_io.rs)
media/  session.rs audio.rs color.rs                    (из нынешнего media.rs)
chat/   (таск чата)
shell/  tray.rs autostart.rs restart.rs firstrun.rs
settings_ui/ (таск окна настроек)
demo.rs  сцены --demo / --shot / tour
```
Таск 01 создаёт **все** файлы `features/*.rs` заглушками (вишка с пустой отрисовкой, `start/stop` пустые), регистрирует их в `features/mod.rs` и больше никто не правит список регистрации. Вишка-таск заполняет только свой файл (+ свои папки).

### `features::Feature` — трейт вишки (UI-поток)
```rust
pub enum Kind { Media, Agents, Timer, Shelf, Chat, Volume, Battery, Keyboard, Privacy, Onboarding, Downloads }

pub trait Feature {
    fn kind(&self) -> Kind;
    fn title(&self) -> &'static str;          // «Музыка», «Агенты», «Спросить», «Таймер», «Полка» …
    fn glyph(&self) -> &'static str;          // код Segoe Fluent Icons, как в C#
    fn has_page(&self) -> bool;
    fn compact_width(&self) -> f32;           // DIP, вся ширина острова, клэмп 140..420 в layout
    fn page_height(&self) -> f32;             // DIP области страницы, хром добавляет окно
    fn draw_compact(&mut self, d: &mut Draw, left: Rect, right: Rect);
    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload);
    fn draw_page(&mut self, d: &mut Draw, r: Rect);
    fn draw_bubble(&mut self, d: &mut Draw, r: Rect);
    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool;   // Area::{Compact, Peek, Page}; true = обработано
    fn on_key(&mut self, _ev: &Key) -> bool { false }             // только в режиме фокуса (чат)
    fn wants_focus(&self) -> bool { false }
    fn on_drop(&mut self, _paths: &[PathBuf]) -> bool { false }   // полка
    fn tick(&mut self, now: Instant) -> bool;  // true = нужен кадр (анимации/таймеры)
    fn start(&mut self, ctx: &FeatureCtx);
    fn stop(&mut self, ctx: &FeatureCtx);
    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str);
}
```
`Draw` — обёртка над D2D-контекстом из `ui::render` с рисовалками `ui::widgets` (текст с многоточием/переносом, значок по коду, SVG-путь, скруглённый прямоугольник, картинка BGRA). `Pointer` — `{kind: Move|Down|Up|Wheel(delta)|Leave, pos: Point}` в DIP относительно `r`. Точные сигнатуры таск 01 фиксирует и дописывает сюда в «Что построили таски».

### `features::FeatureCtx` — что вишка может делать
- `hub()` — `set_presence(kind, priority)`, `set_secondary_hint`, `request_peek(PeekRequest{kind, key, duration, sticky, priority, payload})`, `dismiss_peek(key)`, `request_page(kind)` (открыть свою страницу), `pulse()` (пульс таймера), `redraw()`.
- `settings()` → `&AppSettings` (снимок), `update_settings(|s| …)` — сохранить и разослать.
- `paths()` → `&AppPaths`; `args()` → `&AppArgs`; `is_demo()`.
- `post(Box<dyn FnOnce(&mut App) + Send>)` — из любого потока в UI-поток (канал + `PostMessageW(WM_APP)`).
- `log()` — `log::info/warn/error`.

### `app::settings`
`AppSettings` — все поля notes.md §D, serde camelCase, перечисления строками (`IdleStyle::{Pill,Sliver,Hidden}`, `ChatProvider::{Claude,Codex}`), `features: FeatureToggles` (10 полей), неизвестные поля сохраняются. `SettingsStore::load(paths) -> AppSettings` (битый → `.broken-<stamp>`, умолчания), `save(&AppSettings)` атомарно, `changed` — подписка UI-потока. `ensure_token()`.

### `app::paths::AppPaths`
`data_dir` (`%APPDATA%\DynamicIsland` | `--data-dir`), `local_dir` (`%LOCALAPPDATA%\DynamicIsland` | `<data-dir>\local`), `logs_dir`, `settings_file`, `shelf_file`, `chat_workspace`, `claude_settings`, `codex_home` — правила как в C# `Platform/AppPaths.cs`.

### `app::args::AppArgs` — все флаги C# `AppArgs.cs` + отладочные `--shot <png> <сцена>`, `--media-dump`. `is_sandboxed()` = demo || data_dir.

### `app::instance` — `mutex_name(data_dir: Option<&Path>) -> String`, `acquire() -> Option<Guard>`, `notify_first(port, token) -> bool` (POST show-settings).

### `agents::server` — маршруты `claude`, `codex`, **`app/<token>/show-settings`** (вызывает открытие настроек в UI-потоке).

### `island::presenter::compute(input: &PresenterInput) -> IslandVisual` — чистая функция, правила C# `IslandPresenter.Compute` (+ Tucked, HiddenByUser, RequestedPage, Secondary). `island::layout` — константы C# `IslandLayout` (TopGap 8, капсула). `island::shape::build(size, center_x) -> Vec<PathCmd>`/D2D-геометрия — скруглённый прямоугольник, все углы `min(r, w/2, h/2)`.

### Точки подключения оболочки (таск 01 оставляет, таски 08/09 заполняют)
- `shell::tray::Tray::install(&App)`, события меню → `App::open_settings()`, `App::toggle_hidden()`, `App::restart()`, `App::quit()`.
- `settings_ui::open_or_focus(&mut App)` — заглушка в 01, окно в таске 09.
- `shell::autostart::{set(enabled), is_set(), command_line(exe)}`; `shell::firstrun::run(&mut App)`.

### Тестовые швы
Чистые функции и структуры без окна: `island::*`, `app::{args, settings, paths, instance::mutex_name}`, `agents::*` (без сокета — кроме тестов сервера на эфемерном порту), `chat::{parsers, session}`, модели вишек (`TimerModel`, `ShelfStore`, `BatteryAlerts`, `DownloadNames`, `HotkeyChoices`, `KeyboardLayout`/`Privacy::find_active`), `shell::autostart::command_line`. Тесты — в том же файле `#[cfg(test)] mod tests`. Временные файлы — в `std::env::temp_dir()` (TMP на E:).

## Что построили таски
<!-- дописывает оркестратор по INTERFACES из контрактов -->

### Таск 01 (основа)
- `rust/src/lib.rs` + `main.rs` (lib + bin `DynamicIsland`); `build.rs` + `app.rc` + `app.manifest`.
- `trait Feature: Any` — kind, title, glyph, has_page, compact_width/page_height → f64, draw_compact(&mut Draw, left, right), draw_peek(d, r, &PeekPayload), draw_page(d, r), draw_bubble, on_pointer(&Pointer, Area) → bool, on_key(&Key), wants_focus, on_drop(&[PathBuf]), tick(Instant) → bool (каждые 50 мс и каждый кадр), handle_command_line(ctx), start/stop(ctx), demo(ctx, &str); у всех, кроме kind/title/glyph, есть умолчание. Начало координат Draw — левый верхний угол области; Pointer.pos в тех же координатах.
- `Area{Compact,Peek,Page}`; `Pointer{kind: PointerKind{Move,Down,Up,Wheel(f64),Leave}, pos: Point}`; `Key{Down{vk,ctrl,shift,alt}, Char(char)}`.
- `FeatureCtx` (Clone, UI-поток): hub() → RefMut<ActivityHub>, settings() → AppSettings (копия), update_settings(|s|), paths(), args(), is_demo(), poster() → Poster (Send: post(Job), post_feature::<T>(|f, ctx|)), post, visual(), visible_area(kind), service::<T>(make) → Rc<T>. `Job = Box<dyn FnOnce(&mut App) + Send>`.
- `ActivityHub`: set_presence, presence, primary, secondary, request_peek(PeekRequest), dismiss_peek, current_peek, tick, changes, request_page, pulse, redraw. `PeekRequest{kind, key, duration, sticky, priority, payload}`, `PeekPayload::new(T)/none()/get::<T>()`.
- `Draw`: text(s, Font, Rect, Rgba), text_width, icon(glyph, size, r, c), round, stroke_round, line, path(svg), image(id, bgra, w, h, r, radius), clip, alpha/clock/now/now_ms; `ui::widgets`: pill, pill_width, progress, check, circle, peek_texts + палитра.
- `App`: open_settings, toggle_hidden, is_hidden_by_user, restart, quit, with_feature::<T>, drop_files, поля tray/settings_window; `app::with_app(f)`.
- `shell`: `Tray::install(&App) → Option<Tray>`, `autostart::{set, is_set, command_line, apply(ctx)}`, `restart::{spawn, wait_for}`, `firstrun::run(&mut App)`; `settings_ui::open_or_focus(&mut App)`.
- `app::settings`: `SettingsStore::new(path).load()/save(&mut)`, `AppSettings::ensure_token/normalize/port`; `app::instance::{mutex_name, acquire, notify_first}`; `agents::server::{start, serve_on, Link, Inbound::ShowSettings}` — сервер запускает App, не вишка.
- `Kind` включает `Downloads`. HUD громкости — в `features/volume.rs`.
- Ещё нет (таск 02): приём OLE drag&drop, отрисовка пульса и пузырька; правый клик пока выключает остров (до трея, таск 08).
- Окно настроек (таск 09) после `update_settings` вызывает `app.after_event()` — иначе изменение не применится.
- `start_server` и ветка `Inbound::ShowSettings` живут в `features/agents.rs` — таск 04 их сохраняет; результат `server::start` (порт занят) отдаётся таску 09 для статуса.

### Таск 02 (окно острова)
- Новые файлы: `island/dots.rs`, `ui/stage.rs`, `ui/droptarget.rs` (IDropTarget вручную через vtable).
- `ActivityHub`: `set_pinned(kind, pinned)` / `pinned()` (OR по вишкам), `collapse()`, `intro()`, `set_privacy(mic, cam)` / `privacy()`, `pulse()` (оранжевая тревога таймера), `request_page(kind)` (раскрыть с force), `peek_serial()`.
- `Feature` (умолчания): `on_blur()` — окно потеряло клавиатуру (клик мимо или Esc, который `on_key` не взял; Esc ещё сворачивает остров); `on_drag(over: bool) -> bool` — true при входе = берёт файлы (окно раскрывает её страницу и держит, потом `on_drop`); `wants_focus` → окно снимает NOACTIVATE, активируется, потом возвращает фокус прежнему окну.
- Клавиши: управляющие символы (< 0x20) приходят только как `Key::Down{vk…}`, не как `Key::Char`. WM_CLOSE окна острова игнорируется.
- `Registry::focus_wanted() -> Option<Kind>`, `drag_enter() -> Option<Kind>`; `App::drag_enter() -> bool`, `App::drag_end(&[PathBuf]) -> bool`.
- `Draw`: `text_wrap(s, Font, Rect, Rgba)` (многоточие при обрезке), `measure_wrap(s, Font, w) -> f64`, `caret_at(s, Font, w, char_idx) -> (x, y, h)`, `index_at(s, Font, w, x, y) -> usize`, `range_rects(...)`, `offset(dx, dy, |d|)`, `clip_round(r, radius, opacity, |d|)`, `glow(r, radius, spread, c)`, `set_base/base`, `Font::Compact`; `render::scale_about(k, cx, cy)`.
- `FeatureCtx::measure() -> Rc<ui::render::Measure>` — измерение вне отрисовки: `text_width, measure_wrap, caret_at, index_at, range_rects(s, font, w, from, to) -> Vec<Rect>` (для чата в on_pointer/on_key).
- `widgets::Scroll{offset, content, view}`: `set_sizes(content, view)`, `wheel(delta) -> bool`, `to_end()`, `max()`, `bar(d, view)`, `STEP = 48`.
- `ui::stage::{reduced_motion() -> bool, PAGE_PADDING = 20, TAB_STRIP_H = 30, chrome(pages) -> f64, page_top(pages) -> f64}`; ширина страницы 520 DIP.
- `platform::monitors::{MonitorInfo{device_name, friendly_name, bounds, scale, primary}, all(), pick(&[..], Option<&str>), resolve(Option<&str>)}` — список для окна настроек. `platform::foreground::{is_fullscreen, is_under_island, covers_monitor, reaches_under_island, reassert_topmost, Watcher}`.
- `island::shape::{build(size, cx) -> Option<Capsule>, Capsule::contains}`; `island::dots::{reserve, widen, content, dots}`; `Spring::feel() -> (response, ζ)`; настройка пружин меняется только при смене режима или `intro()`.
- `demo::feed(reg, ctx, scene)` — вишка добавляет свои сцены в своём `demo()`; `--shot`: 2×, фон #5B6B8C, 640 DIP — кадр как у C# DemoTourTests.
- Окно: `WS_EX_LAYERED` + `WS_EX_TRANSPARENT` в режиме сквозных кликов — клики в прозрачной части проходят в окно под островом (проверено в песочнице). Кадры анимации — таймер 15 мс (синхронизацию с композитором делает таск 11); в покое кадров нет.
- Правый клик по острову закрывает его — до трея (таск 08 заменяет).
