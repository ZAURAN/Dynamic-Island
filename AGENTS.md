<!-- autopilot:start -->
# Dynamic Island для Windows

Живой «остров» в стиле Apple наверху экрана Windows: музыка, ИИ-агенты (Claude Code / Codex CLI), уведомления; стартует вместе с Windows.

## Команды

| Команда | Что делает |
|---------|------------|
| `dotnet --list-sdks` | нужен 8.0.x |
| `dotnet build DynamicIsland.sln -c Debug` | сборка; 0 ошибок, 2 предупреждения CS8603 в `TrayIcon.cs` — норма |
| `dotnet test DynamicIsland.sln` | все тесты (380, ~80 с, последовательно); единая проверка «готово» |
| `dotnet test DynamicIsland.sln --filter FullyQualifiedName~AgentHubTests` | один класс тестов |
| `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario tour -Out shots\tour.png -DelayMs 1600 -Count 19 -IntervalMs 2950` | снимки демо-тура на реальном экране, без ввода |
| `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario <имя> -DelayMs 2500` | одна сцена; `-Exe <путь>` — другой exe; имена сцен — `Demo/DemoScenarios.cs` |
| `DynamicIsland.exe --data-dir <tmp>\data --claude-settings <tmp>\claude\settings.json --port <свободный> --connect-claude` | песочница с настоящим Claude Code; затем `claude -p "<промпт>" --settings <tmp>\claude\settings.json` в отдельной папке — в `<tmp>\data\local\logs\island.log` события SessionStart / PromptSubmitted / Stopped / SessionEnd |
| `powershell -ExecutionPolicy Bypass -File install.ps1 -Destination <tmp>\app -DataDir <tmp>\data -NoAutostart -NoShortcut -NoLaunch` | проверка установки (exit 0); без `-DataDir` `-NoAutostart` пишет в настоящий `%APPDATA%\DynamicIsland\settings.json` |
| `powershell -ExecutionPolicy Bypass -File uninstall.ps1 -Destination <tmp>\app -RunKeyPath HKCU:\Software\<тестовый>\Run -ShortcutPath <tmp>\x.lnk -ClaudeSettings <tmp>\claude\settings.json -CodexHome <tmp>\codex -DataDir <tmp>\data` | проверка удаления (exit 0) |
| `GIT_CONFIG_COUNT=2 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' GIT_CONFIG_KEY_1=core.autocrlf GIT_CONFIG_VALUE_1=false git …` | git на диске `E:` — префикс к каждой команде |

Exe после сборки: `src\DynamicIsland\bin\Debug\net8.0-windows10.0.19041.0\DynamicIsland.exe`. Обычный `install.ps1` без параметров ставит в `%LOCALAPPDATA%\Programs` и пишет `Run` — не запускай.

## Где что

- Архитектура, поток данных, соглашения: `docs/architecture.md`; почему так — `docs/adr/`; словарь — `CONTEXT.md`.
- Вход, разбор аргументов, композиция: `src/DynamicIsland/App.xaml.cs`, `src/DynamicIsland/AppArgs.cs`.
- Что показывает остров (чистая функция): `src/DynamicIsland/Core/Island/` (`IslandPresenter`, `IslandLayout`, `Priorities`); окно и анимации — `src/DynamicIsland/UI/IslandWindow.cs`.
- Новая вишка: `src/DynamicIsland/Features/<Имя>/<Имя>Module.cs` (`IFeatureModule`, находится рефлексией); интерфейс — `src/DynamicIsland/UI/IIslandFeature.cs`.
- Агенты (больше всего правок): `src/DynamicIsland/Core/Agents/` (`AgentHub`, `HookPayloadMapper`, `AgentHooks`, `CodexHooks`), `src/DynamicIsland/Platform/HookServer.cs`, `src/DynamicIsland/Features/Agents/AgentsFeature.cs`.
- Настройки: `src/DynamicIsland/Core/Settings/AppSettings.cs`, окно — `src/DynamicIsland/UI/Settings/`; пути данных и логов — `src/DynamicIsland/Platform/AppPaths.cs` (лог `island.log` в `LogsDir`).
- Демо-сцены и тур: `src/DynamicIsland/Demo/DemoScenarios.cs`; установка — `install.ps1`, `uninstall.ps1`.
- Тесты: `tests/DynamicIsland.Tests/` (по папкам Agents, Chat, Media, Extras, Shell).

## Подводные камни

- Запуск exe без `--data-dir`/`--demo` — настоящий: реальные `%APPDATA%\DynamicIsland`, ключ `Run`, порт 47823, мьютекс `Local\DynamicIsland.Singleton`. Для проверок только песочница и подмены `--claude-settings`, `--codex-home`.
- `new App()` в тестах ставит `OnStartup` в очередь диспетчера; страж в `App.OnStartup` (выход вне `DynamicIsland.exe`) не даёт тесту писать реальные `Run` и `%APPDATA%`. Не убирай (ADR 0014).
- Пространство имён нельзя называть как тип WPF/BCL (`Keyboard`, `Timer`): отсюда `Core.Countdown`, `Features.TimerHud`, `Features.KeyboardHud` при папках `Core/Timer`, `Features/Timer`, `Features/Keyboard`.
- `Ctrl+Alt+Space` на этой машине занят Claude Desktop; чат берёт запасное сочетание из `UI/Settings/HotkeyChoices.cs`.
- Команда хука Codex на Windows — `cmd.exe /d /c "… & exit /b 0"`, не `; exit 0` (`Core/Agents/CodexHooks.cs`); у Claude как раз `; exit 0`.
- `RenderMode.SoftwareOnly` ради памяти < 150 МБ; не переключать без замера.
- `tools/shot.ps1` снимает настоящий экран: в полноэкранной игре остров прячется. Снимок вне экрана — `RenderTargetBitmap` окна (см. `tests/DynamicIsland.Tests/Demo/DemoTourTests.cs`).
- `TMP`/`TEMP` с кириллицей в пути роняют `ChatRunnerTests` (3 теста); при нехватке места на `C:` ставь `TMP`/`TEMP` на ASCII-папку на `E:`.
- Снимки состояний без экрана: `DI_SHOT_DIR=<папка> dotnet test … --filter FullyQualifiedName~DemoTourTests` — PNG пишут `DemoTourTests`/`BlindFixShotTests`; `tools/shot.ps1` врёт, пока запущен установленный остров.
- Тесты идут последовательно (`Extras/SequentialTests.cs`): весь прогон ~80 с, не включай параллельность.

## Окружение

- Переменные: `CODEX_HOME`, `APPDATA`, `LOCALAPPDATA`, `USERPROFILE` (читает `AppPaths`).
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
