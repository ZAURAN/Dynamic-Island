# Архитектура

Почему так — `docs/adr/` (переход на Rust — ADR 0016). Слова — `CONTEXT.md`. Здесь: как устроено сейчас.

Остров — один `DynamicIsland.exe`, крейт `rust/` (Rust stable, `windows` 0.62, `serde`, `serde_json`, `sha1_smol`; иконка и манифест вшиты `build.rs`). C#-версия в `src/` и `tests/` — образец поведения, в сборку не входит.

## Модули (`rust/src/`)

- `main.rs` — разбор `AppArgs`, ранние выходы: `--media-dump`, `--shot`; остальное — `app::run`.
- `app/` — старт и состояние UI-потока `App`; `args`, `paths` (`AppPaths`), `settings` (`AppSettings`, `SettingsStore`), `log` (`island.log`, ротация 1 МБ × 3), `instance` (мьютекс, второй запуск), `ui_thread` (`Poster`: задания из других потоков → `PostMessageW`).
- `island/` — чистая логика без окна: `presenter::compute` решает, что показывает остров; `layout` — все размеры; `hub` (`ActivityHub`: присутствие, всплытия, страницы, закрепления); `peek` (очередь всплытий); `motion` (пружины); `shape`, `dots`.
- `ui/` — окно острова (`window`: прозрачное topmost, сквозные клики, фокус только для чата), `render` (D3D11 + DirectComposition + Direct2D + DirectWrite), `stage` (раскладка и анимации кадра), `widgets`, `droptarget` (OLE drag&drop), `shot` (`--shot`).
- `features/` — 13 вишек за трейтом `Feature` (`mod.rs`: трейт, `FeatureCtx`, `Registry`, `guard`): media, agents, chat, timer, volume, battery, keyboard, privacy, downloads, network, headphones, brightness, onboarding.
- `agents/` — `server` (HTTP 127.0.0.1, `POST /di-hook/{claude|codex}/<token>`), `mapper`, `hub`, `hooks`/`codex` (запись хуков байт-в-байт как C#), `connections`.
- `media/`, `chat/`, `platform/` — сервисы ОС: сессии SMTC и звук, процессы CLI и разбор потока, реестр, питание, горячая клавиша, значки, буфер обмена.
- `shell/` — трей, автозапуск (`Run\DynamicIsland`), перезапуск, первый запуск; `settings_ui/` — окно настроек (своя отрисовка, светлая/тёмная тема).
- `demo.rs` — сцены `--demo` / `--shot`, тур, shell-сцены. `--shot <png> "<сцена>@<масштаб>~<мс>,<мс>"` — масштаб и серия кадров перехода; `settings` / `settings-dark` рисует `settings_ui::shot`.

## Поток данных

1. `main` → `app::run`: пути, лог, настройки; `--disconnect-all` — только `handle_command_line` вишек и выход 0; второй экземпляр — запрос «открыть настройки» первому и выход.
2. `Registry::new` создаёт все вишки, `sync` запускает включённые в `AppSettings.features`; окно острова; сервер хуков; трей, первый запуск, автозапуск.
3. Один UI-поток с циклом сообщений. Сервисы (сервер хуков, наблюдатели, процессы чата, звук) живут в своих потоках и передают данные в UI-поток через `Poster::post` (канал + `PostMessageW`).
4. Вишка публикует присутствие `hub.set_presence(kind, priority)` и всплытия `hub.request_peek(...)`; приоритеты — `island::priority`.
5. После каждого события `App::after_event`: применить изменённые настройки, затем `Island::sync` → `presenter::compute` → пружины → кадр. Кадры идут только пока что-то движется (поток `DwmFlush` → `WM_APP+10`), в покое их нет.

## Границы и контракты

- Добавить вишку = файл `features/<имя>.rs` + строка в `Registry::new` + значение `Kind` + флаг в `FeatureToggles`. Окно не меняется.
- Размеры и радиусы острова — только `island::layout`.
- Совместимость с C# байт-в-байт: `settings.json` (неизвестные поля сохраняются), порт 47823 и токен в пути, команды хуков Claude (`; exit 0`) и Codex (`cmd.exe /d /c "… & exit /b 0"`), копии `.bak`, значение Run, мьютекс `Local\DynamicIsland.Singleton`, папка установки и ярлык.
- Флаги вишек (`--connect-*`, `--disconnect-all`) обрабатывает `Feature::handle_command_line`.

## Соглашения

- Паника вишки ловится `features::guard` (профиль release — `panic = "unwind"`), пишется в лог, остров живёт; паника потока — в лог через хук паники.
- Текст интерфейса — русский, дословно как в C#; идентификаторы и логи — английский.
- Тесты — `#[cfg(test)]` в том же файле, на чистых функциях и моделях; временные файлы в `%TEMP%` (путь латиницей).
- Правка UI закрывается снимком `--shot` (или `tools\shot.ps1 -OffScreen`) и просмотром PNG.
- Установка — `install.ps1` (cargo build --release в свою папку латиницей, `+crt-static`), удаление — `uninstall.ps1`, релиз — `tools\release.ps1 -Version X`.

## Нагрузка (замер 2026-12-08)

Release-exe (`opt-level = "s"`, LTO), песочница `--data-dir`, 16 ядер, 30 с после 6 с прогрева; CPU — доля одного ядра.

| Состояние | Рабочий набор | Личная память | CPU |
|---|---|---|---|
| `--demo idle` (покой) | 49 МБ | 56 МБ | 0,00 % |
| `--demo media` (эквалайзер) | 50 МБ | 57 МБ | 0,05 % |
| `--demo agents-compact` | 51 МБ | 58 МБ | 0,00 % |
| настоящий запуск в песочнице, покой (все вишки, сервер хуков) | 66 МБ | 67 МБ | 0,00–0,08 % |
| то же, работает сессия Claude (хуки через сервер) | 67 МБ | 67 МБ | 0,10 % |

Цель < 150 МБ выполнена с запасом; у C#-версии было ~190 МБ и до 51 % ядра при работе агента.
