<!-- autopilot:start -->
# Dynamic Island для Windows

Живой «остров» в стиле Apple наверху экрана Windows: музыка, ИИ-агенты (Claude Code / Codex CLI), уведомления; стартует вместе с Windows.

## Команды

Продукт — Rust (`rust/`, exe `DynamicIsland.exe`). C# (`src/`, `tests/`, `DynamicIsland.sln`) — образец поведения, в релиз не входит; не правь и не удаляй без решения.

| Команда | Что делает |
|---------|------------|
| `cargo build --manifest-path rust/Cargo.toml` | debug-сборка → `rust\target\debug\DynamicIsland.exe` |
| `cargo build --release --manifest-path rust/Cargo.toml` | release-сборка → `rust\target\release\DynamicIsland.exe` |
| `cargo test --manifest-path rust/Cargo.toml` | все тесты (331 passed, 1 ignored); единая проверка «готово» вместе с release-сборкой |
| `cargo test --manifest-path rust/Cargo.toml agents::hub` | тесты одного модуля (путь модуля вместо `agents::hub`) |
| `rust\target\debug\DynamicIsland.exe --shot <абсолютный-путь>.png <сцена>` | снимок сцены вне экрана (2×, фон #5B6B8C); `<сцена>@1.2` — масштаб, `notch:<сцена>` — форма «Монобровь», `<сцена>~0,100,250` — серия кадров перехода; сцены — `rust/src/demo.rs` (`ALL`, `SHELL`) и `settings` / `settings-dark` (раздел настроек: `settings-3`, `settings-dark-2`, 1–4) |
| `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario media-expanded -OffScreen` | то же через скрипт; без `-OffScreen` — снимок настоящего экрана (`--demo`), `-Out`, `-Count`, `-IntervalMs`, `-Exe` |
| `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario tour -OffScreen -Out shots\tour.png` | весь демо-тур одной картинкой (`shots/` в `.gitignore`) |
| `rust\target\debug\DynamicIsland.exe --data-dir <tmp>\data --claude-settings <tmp>\claude\settings.json --codex-home <tmp>\codex --port <свободный> --connect-claude` | песочница с настоящим Claude Code; затем `claude -p "<промпт>" --settings <tmp>\claude\settings.json` в отдельной папке — в `<tmp>\data\local\logs\island.log` события `hook Claude SessionStart` / `PromptSubmitted` / `Stopped` |
| `rust\target\debug\DynamicIsland.exe --demo <сцена>` | демо-сцена в окне, без настоящих данных |
| `powershell -ExecutionPolicy Bypass -File install.ps1 -Destination <tmp>\app -DataDir <tmp>\data -NoAutostart -NoShortcut -NoLaunch` | проверка установки (exit 0; собирает release в свою папку); без `-DataDir` `-NoAutostart` пишет в настоящий `%APPDATA%\DynamicIsland\settings.json` |
| `powershell -ExecutionPolicy Bypass -File uninstall.ps1 -Destination <tmp>\app -RunKeyPath HKCU:\Software\<тестовый>\Run -ShortcutPath <tmp>\x.lnk -ClaudeSettings <tmp>\claude\settings.json -CodexHome <tmp>\codex -DataDir <tmp>\data` | проверка удаления (exit 0) |
| `powershell -ExecutionPolicy Bypass -File tools\release.ps1 -Version 2.0.0` | `release\DynamicIsland-win-x64.zip` с одним exe; ничего не публикует |
| `GIT_CONFIG_COUNT=2 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' GIT_CONFIG_KEY_1=core.autocrlf GIT_CONFIG_VALUE_1=false git …` | git на диске `E:` — префикс к каждой команде |

Обычный `install.ps1` без параметров ставит в `%LOCALAPPDATA%\Programs` и пишет `Run` — не запускай.

## Где что

- Архитектура, поток данных, соглашения, замер нагрузки: `docs/architecture.md`; почему так — `docs/adr/` (переход на Rust — 0016); словарь — `CONTEXT.md`.
- Вход и разбор аргументов: `rust/src/main.rs`, `rust/src/app/args.rs`; состояние UI-потока и композиция — `rust/src/app/mod.rs`.
- Что показывает остров (чистые функции, без окна): `rust/src/island/` (`presenter::compute`, `layout`, `motion` — пружины, `priority` в `mod.rs`); окно, ввод, кадры — `rust/src/ui/window.rs`, `stage.rs`, `render.rs`.
- Новая вишка: `rust/src/features/<имя>.rs` (трейт `Feature` в `features/mod.rs`) + строка в `Registry::new` + `Kind` + флаг в `FeatureToggles` (`app/settings.rs`).
- Агенты (больше всего правок): `rust/src/agents/` (`hub`, `mapper`, `hooks`, `codex`, `connections`, `server`), `rust/src/features/agents.rs`.
- Настройки: `rust/src/app/settings.rs` (формат `settings.json` совместим с C#), окно — `rust/src/settings_ui/`; пути и лог `island.log` — `rust/src/app/paths.rs`, `app/log.rs`.
- Демо-сцены и тур: `rust/src/demo.rs`; снимок `--shot` — `rust/src/ui/shot.rs`; установка — `install.ps1`, `uninstall.ps1`, `tools/release.ps1`.
- Тесты — `#[cfg(test)]` в тех же файлах `rust/src/**`; данные для тестов агентов — `rust/src/agents/testdata/`.

## Подводные камни

- Запуск exe без `--data-dir`/`--demo`/`--shot` — настоящий: реальные `%APPDATA%\DynamicIsland`, ключ `Run`, порт 47823, мьютекс `Local\DynamicIsland.Singleton`; на машине работает установленный остров пользователя — не трогать и не убивать. Для проверок только песочница и `--claude-settings`, `--codex-home`, `--port`.
- Тесты и код проверок не должны трогать настоящие `~/.claude`, `~/.codex`, `Run` и `%APPDATA%`: пути — только из `AppPaths`/аргументов, временное — в `std::env::temp_dir()`.
- Общий `rust/target` держат запущенные exe (остров, тестовый exe) → `LNK1104` при линковке; ставь свою `CARGO_TARGET_DIR` на ASCII-папке на `E:` (например `E:\di-tmp-f1\tgt-<имя>`).
- COM-интерфейсы (`ui/droptarget.rs`, `platform/dragout.rs`) пишутся вручную через vtable; крейты кроме `windows`, `windows-numerics`, `serde`, `serde_json`, `sha1_smol`, `embed-resource` не добавлять без решения (ADR 0021). Недостающую фичу `windows` — строкой в `rust/Cargo.toml`.
- `--shot` рисует вне экрана и сам делает путь абсолютным, но пиши абсолютный; `tools\shot.ps1` без `-OffScreen` снимает настоящий экран: врёт, пока запущен установленный остров, а в полноэкранной игре остров прячется.
- `Ctrl+Alt+Space` на этой машине занят Claude Desktop; чат берёт запасное сочетание из `rust/src/chat/hotkey.rs` (`ALL`).
- Команда хука Codex на Windows — `cmd.exe /d /c "… & exit /b 0"`, не `; exit 0` (`rust/src/agents/codex.rs`); у Claude как раз `; exit 0` (`agents/hooks.rs`). Хуки пишутся байт-в-байт как C#.
- `TMP`/`TEMP` с кириллицей в пути роняют сборку и тесты чата; при нехватке места на `C:` ставь `TMP`/`TEMP` на ASCII-папку на `E:`.
- `GetPlaybackInfo` и `GetTimelineProperties` — только внутри событий сессии (`media/session.rs`, `Live`): вызов из другого потока в момент смены роняет процесс, `0xc0000374`, в логе ничего; снимок памяти — `%LOCALAPPDATA%\CrashDumps`.
- Паника вишки ловится `features::guard` и пишется в лог; в release `panic = "unwind"` — не меняй на `abort`.
- Кадры идут только пока что-то движется (поток `DwmFlush`); размер острова — `islandScale` в `settings.json`, размеры — только `island/layout.rs`.

## Окружение

- Rust stable (edition 2021), `cargo` в PATH; Windows 10/11, dotnet для Rust-проверок не нужен.
- Переменные: `CODEX_HOME`, `APPDATA`, `LOCALAPPDATA`, `USERPROFILE`, `TMP`/`TEMP` (читает `app/paths.rs`).
- Пути агентов: `%USERPROFILE%\.claude\settings.json`, `%CODEX_HOME%` или `%USERPROFILE%\.codex` — реальные не трогать, подменять `--claude-settings` / `--codex-home`.
- Токен хука (`HookToken` в `settings.json` данных) генерируется сам; в файлы и вывод не копировать.

## Как здесь работает Autopilot

Сборка ведётся навыком `/autopilot`. Требования, спецификация и таски — в `.autopilot/`.
Прогресс — `.autopilot/dashboard.html`. Требование из `manifest.md` может снять
только пользователь. Прерванную сборку продолжает «продолжи автопилот».

### Git на этом диске

Диск `E:` не хранит владельцев файлов, git отказывается работать («dubious ownership»).
Каждую команду git запускай с переменными окружения:
`GIT_CONFIG_COUNT=2 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' GIT_CONFIG_KEY_1=core.autocrlf GIT_CONFIG_VALUE_1=false git …`
(`core.autocrlf=false` — иначе индекс расходится с файлами только концами строк, и cherry-pick падает)
(или один раз: `git config --global --add safe.directory 'E:/Мои софты/dynamic-island'`).

### Правка без автопилота

Мелкий баг или доводка после сборки — обычная сессия, без прогона.

Сначала прочитай:
1. `.autopilot/PROGRESS.md` — что не доделано, известные баги, о чём договорились с пользователем.
2. Что правили после последней сборки — первая строка таблицы в «История git».
3. Только если правка их касается: почему сделано так — `docs/adr/`; что значат слова — `CONTEXT.md`;
   что именно просили — `manifest.md` в папке сборки (указана в начале `PROGRESS.md`).

После правки:
- коммит — по правилам из «История git»;
- строка в «Правки без автопилота» в `PROGRESS.md`: дата — что — почему;
- починенный пункт из «Не доделано» или «Известные баги» — удали;
- договорились с пользователем о том, что следующая сборка не должна пересматривать, —
  строка в «Договорились», его словами.

### История git

Целиком не читай — бери срез под вопрос:

| Вопрос | Команда |
|---|---|
| что правили после последней сборки | `git log --oneline "$(git log -1 --format=%h --grep='^Autopilot: сборка сдана')"..HEAD -- . ':(exclude).autopilot'` |
| всё, что делали ради требования | `git log --oneline --grep="R02"` |
| история файла | `git log --oneline -10 -- <файл>` |
| когда появился или исчез код | `git log --oneline -S "<фрагмент>"` |
| почему строка такая | `git blame -L <с>,<по> <файл>`, затем `git show <sha>` |
| что внутри коммита | `git show --stat <sha>` |

Срез длиннее ~30 коммитов — отдай его субагенту и возьми выжимку в десять строк.

Коммит: заголовок — что (`fix: даты в одном формате`), тело — почему, трейлер
`--trailer "Requirements: R02"`, если правка касается требования из `manifest.md`.
Заголовок `Autopilot: сборка сдана` пишет только автопилот — по нему находят последнюю сборку.
<!-- autopilot:end -->
