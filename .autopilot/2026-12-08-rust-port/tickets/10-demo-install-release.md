# 10 — Демо и тур, установка, удаление, релиз, замер, документы

**Требования:** R01, R12i, R13i, R14i
**Зависит от:** 03, 04, 05, 06, 07, 09
**Зона:** `rust/src/demo.rs`, `install.ps1`, `uninstall.ps1`, `tools/release.ps1`, `tools/shot.ps1`, `README.md`, `docs/architecture.md`, `docs/adr/` (новый ADR о переходе на Rust)
**Волна:** 5
**Ревью:** да — установка пишет в реестр и профиль пользователя
**Модель:** сильная

## Что должно заработать

`DynamicIsland.exe --demo <сцена>` показывает каждую сцену C# и тур; `install.ps1` собирает и ставит Rust-версию поверх C#; `uninstall.ps1` удаляет её; `tools/release.ps1 -Version X` собирает zip релиза; README и архитектура описывают Rust-версию; замер памяти и процессора записан.

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Разделы спецификации

Истории 45–49, 51; «Решения по реализации» — установка, нагрузка; `notes.md` «Установка, удаление, релиз», «Демо».

## Критерии приёмки

- [ ] Все сцены C# (`DemoScenarios.cs`, включая служебные и `tour` по 3 с) в `--demo` и `--shot`; снимки всех сцен в `shots/rust/` посмотрены и сверены с C#
- [ ] `install.ps1`: проверка `cargo` (нет — ошибка со ссылкой https://rustup.rs), `cargo build --release` с `--target-dir` во временной ASCII-папке, остановка острова из папки назначения (C# или Rust), копирование `DynamicIsland.exe`, ярлык, автозапуск, запуск — параметры прежние; `install.ps1 -Destination <tmp>\app -NoAutostart -NoShortcut -NoLaunch` → exit 0; лишние файлы C# (dll, pdb) из папки назначения убираются
- [ ] `uninstall.ps1` с Rust-exe — проверка из AGENTS.md → exit 0, хуки в тестовых файлах убраны
- [ ] `tools/release.ps1 -Version X` → `release/DynamicIsland-win-x64.zip` с одним exe, версия вшита; публикацию не делает
- [ ] Замер: рабочий набор и CPU в покое, с музыкой, с агентом — в `docs/architecture.md` и контракте; цель < 150 МБ
- [ ] README (как собрать и поставить Rust-версию), `docs/architecture.md` (Rust), ADR «переход на Rust», `tools/shot.ps1` по умолчанию на Rust-exe
