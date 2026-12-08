# 01 — Основа: крейт DynamicIsland.exe, настройки, аргументы, лог, один экземпляр, каркас вишек

**Требования:** R01, R11i, R14i
**Зависит от:** —
**Зона:** `rust/` целиком (`Cargo.toml`, `build.rs`, `src/**`), `.gitignore` — строка `rust/target/`
**Волна:** 1
**Ревью:** да — фундамент
**Модель:** сильная

## Что должно заработать

Из `rust/` собирается `DynamicIsland.exe` с иконкой и манифестом. Он читает и пишет тот же `settings.json`, что C#-версия, понимает все её аргументы, пишет `island.log`, не запускается дважды (второй открывает настройки первого), `--disconnect-all` выходит с 0 без окна. Код разложен по модулям из `interfaces.md`; все вишки зарегистрированы заглушками; нынешние музыка и агенты работают как до таска (старая форма пока допустима — её меняет таск 02).

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Разделы спецификации

Истории 1, 2, 40–44, 50; «Решения по реализации» (крейты, поток, модель вишки, настройки, совместимость); `interfaces.md` целиком; `notes.md` §D.

## Критерии приёмки

- [ ] `Cargo.toml`: `[[bin]] name = "DynamicIsland"`; все нужные фичи `windows` включены разом (Registry, Shell, Accessibility, Dwm, Power, Ole, DataExchange, Threading, Memory, Controls, Input_KeyboardAndMouse, Media_Audio …); build-dep `embed-resource`, dep `sha1_smol`; профиль release `panic = "unwind"`; `rust/target/` в `.gitignore`
- [ ] `build.rs` вшивает `src/DynamicIsland/Assets/app.ico` и манифест (PerMonitorV2, longPathAware, asInvoker); release-exe — подсистема windows
- [ ] Модули разложены по `interfaces.md`; нынешние тесты (32) перенесены и зелёные
- [ ] `app::settings`: все поля §D с умолчаниями, camelCase, перечисления строками, неизвестные поля сохраняются; эталонный тест — JSON, записанный C# (взять из `tests/DynamicIsland.Tests/SettingsStoreTests.cs` или собрать по `AppSettings.cs`), читается и пишется обратно без потери полей; битый файл → `settings.json.broken-<yyyyMMdd-HHmmss>`; `hookToken` 32 hex создаётся, если пуст
- [ ] `app::args`: все флаги C# `AppArgs.cs` (без учёта регистра, неизвестные игнорируются, порт 1..65535) + `--shot`, `--media-dump`; тесты перенесены
- [ ] `app::paths` по правилам C# `AppPaths.cs`; `app::log` — `island.log`, ротация 1 МБ × 3, хук паники пишет в лог; тест ротации
- [ ] `app::instance`: имя мьютекса как в C# (`SingleInstance.NameFor`, SHA-1, 8 hex) — тест на том же входе, что в C#; второй экземпляр шлёт show-settings и выходит 0; маршрут `app/<token>/show-settings` в сервере хуков — тест на эфемерном порту
- [ ] `--disconnect-all` (и с `--claude-settings`, `--codex-home`, `--data-dir`) убирает хуки и выходит 0, окно не создаётся
- [ ] `features/mod.rs`: трейт `Feature`, `FeatureCtx`, реестр со всеми 11 вишками (`media`, `agents` — перенос нынешнего кода; остальные — заглушки); включение/выключение по `settings.features` без перезапуска; `island::hub` с приоритетами как в C# `ActivityHub`/`Priorities` (тесты перенесены)
- [ ] Точки подключения `shell::*` и `settings_ui::open_or_focus` — заглушки, вызываемые из `App`
- [ ] `cargo test` и `cargo build --release` зелёные; запуск `--data-dir <tmp> --port <свободный>` показывает остров с музыкой, в `<tmp>\local\logs\island.log` есть запись старта
