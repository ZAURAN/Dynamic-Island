# Карта паритета: C# WPF → Rust (исследование 2026-12-08)

Только чтение. `cargo test --manifest-path rust/Cargo.toml` (TMP/TEMP = `E:\di-tmp-f1`): собирается, **32/32** тестов, ~5 мин с компиляцией; 5 предупреждений dead-code.
Rust-тесты: agent_io 6, agents 12, gfx 2, island 8, media 4; `main.rs` — нет.
Rust-порт — вертикальный срез «музыка + агенты» со **старой формой «выреза»**, без капсулы. Нет: трей, окно настроек, мьютекс, автозапуск, лог, все вишки кроме музыки и агентов. Есть: сервер хуков, установщик хуков, наблюдатель rollout Codex.
C#: ~10,9 тыс. строк в `src/DynamicIsland`, 303 метода `[Fact]/[Theory]` (419 случаев).

## A+B. Возможности C# и статус в Rust (DONE / PARTIAL / ABSENT)

### Окно и форма (`UI/IslandWindow.cs` 810 строк, одно прозрачное topmost-окно 760×(460+8) DIP, `WS_EX_NOACTIVATE`; константы — `Core/Island/IslandLayout.cs`)
| Возможность | C# | Rust |
|---|---|---|
| Капсула, все углы скруглены, `TopGap` 8 DIP под кромкой; полоска под `_tucked` — у кромки (пружина `_gap`) | `IslandLayout.cs:12` | ABSENT: `island.rs` — контур выреза `SHOULDER_RADIUS` 8 (`island.rs:21`, `outline`), `WINDOW_H` 460 (`:24`), окно на `rcMonitor.top` (`main.rs:646`) |
| Простой 180×30 r15; полоска 120×5 r2.5; скрытый 120×0 | `IslandLayout.cs:6-9` | PARTIAL: r13 (`island.rs:17`); Hidden из `present` не возвращается |
| Компакт клэмп 140..420, h36, r18; музыка 140 (`MediaModule.cs:61`) | `IslandLayout.cs:19` | DRIFT: 300..420, r16 (`island.rs:26-28`) |
| Всплытие 400×76 r28; пузырёк 36×36; раскрытый 560 × 200..400, r36 | | всплытие/раскрытый DONE, пузырёк ABSENT |
| Presenter: hidden → hover/pin/force → peek → compact → idle | `IslandPresenter.cs` | PARTIAL: нет `Tucked`, `HiddenByUser`, `RequestedPage`, Secondary-пузырька |
| Tucked: окно под островом → капсула становится полоской, компакт подавлен; всплытие и наведение работают | `IslandPresenter.cs:25-33`, `ForegroundWatcher.IsUnderIsland` (высота `TopGap+36`) | ABSENT |
| Hover dwell 120/350 мс, поле 24, `Enter()`, `Reset(requireExit)`; зона наведения от y=0 окна во всех состояниях | `HoverDwell.cs`, `IslandWindow.HoverZone` | DONE (`island.rs:168`), проверить `Reset(requireExit)` |
| Пружины, PeekQueue | `Spring.cs`, `PeekQueue.cs` | DONE (`island.rs:113`, `220`) |
| Скрытие в полноэкранном | `ForegroundWatcher.IsFullscreenOn`: `SHQueryUserNotificationState`, DWM-границы, фильтр классов оболочки, исключение zoomed+caption, `SetWinEventHook` | PARTIAL: `main.rs:485` — `GetWindowRect`+класс+zoomed, таймер 1 с |
| Повторный topmost при смене переднего окна | `ForegroundWatcher` | ABSENT |
| Монитор по `MonitorDeviceName`, несколько мониторов, DPI | `MonitorService.cs` (`QueryDisplayConfig`) | PARTIAL: только основной |
| Точки приватности: расширение формы, резерв, точка 6, шаг 10, отступ 6 | `PrivacyDotsLayout.cs` | ABSENT |
| Полоса вкладок 30 DIP, отступ страницы 20, смена содержимого на 40 % пути | `IslandWindow.cs:23-28` | PARTIAL: две вкладки (`gfx.rs:68`) |
| Пульс по таймеру (1→1.04 ×3 со свечением), «прыжок» при первом запуске | `IslandWindow.cs:243-267` | ABSENT |
| Перетаскивание файлов на остров, закрепление во время drag | `IslandWindow.cs:106,325` | ABSENT (окно `WS_EX_TRANSPARENT`, нет `RegisterDragDrop`) |
| Режим фокуса для ввода чата (снимает NOACTIVATE) | `IslandWindow.cs:186` | ABSENT |
| Клик → раскрытый (`ForceGrace` 1,5 с) | `IslandWindow.cs:29` | PARTIAL (`on_click`, `prefer_peek_page`) |

### Музыка (`MediaModule`, `MediaViews`, `MediaService`, `AudioService`, `ColorExtractor`, `AppNames`)
- SMTC: сессии, трек, обложка, цвет из обложки — DONE (`media.rs`).
- Play/pause/prev/next/seek, экстраполяция позиции — DONE.
- Чипы сессий (`ChipsHeight` 40), имена приложений — DONE.
- Эквалайзер по пиковому уровню; ползунок громкости, колесо 0.02, «без звука» — PARTIAL: чтение есть (`media.rs:490-517`), **установки громкости и mute нет**.
- Пауза держится 5 мин, всплытие смены трека 3 с, «Ничего не играет» — DONE.
- HUD громкости (`VolumeModule`, 300 шириной, приоритет 80) — PARTIAL (в пути музыки, отдельной вишки нет).

### Агенты (`AgentHub`, `HookPayloadMapper`, `AgentsFeature` 544 строки, `AgentViews`, `HookServer`)
- Хаб, сессии, состояния, приоритеты 100/70/40, уведомления — DONE (`agents.rs`, 12 тестов).
- Маппер хуков Claude/Codex, ответ на разрешение — DONE.
- HTTP `127.0.0.1:47823`: маршруты, сравнение токена за постоянное время, 100-continue, лимиты — DONE (`agent_io.rs:194-360`). Маршрута `show-settings` — **нет**.
- Очередь разрешений, кнопки Разрешить/Отклонить/В терминале, таймаут 15..300 с → терминал — DONE.
- Наблюдатель rollout Codex — DONE (опрос 2 с, тишина 15 мин, хвост 64 КБ).
- `--connect-claude`, `--connect-codex`, `--disconnect-all` — DONE, но `--disconnect-all` **не выходит**, открывает окно; подсказка о доверии Codex — в stderr (у WinExe не видна).

### Вишки, которых нет в Rust (ABSENT)
- **Чат**: `ChatModule`, `ChatPage`, `ChatViewModel`, `ChatSession`, `StreamParsers`, `ChatRunner`, `CliLocator`. Клавиша `Ctrl+Alt+Space`, запасные `Ctrl+Shift+Space`, `Alt+Shift+Space`, `Ctrl+Alt+I` (`HotkeyChoices.cs:28-33`); message-only окно, `RegisterHotKey` + `MOD_NOREPEAT`. Запуск `claude -p --output-format stream-json --verbose --include-partial-messages --tools ""` и `codex exec --json … --disable hooks -C <workspace> -`; вопрос через stdin UTF-8 без BOM; таймаут простоя 5 мин; копировать; «Новый чат»; стоп. CLI ищутся в PATH и `%APPDATA%\npm`, `.exe` затем `.cmd` (через cmd).
- **Таймер**: `TimerFeature` (311), `TimerModel`; компакт 220, раскрытый 112; по окончании пульс и звонок каждые 3 с до 30 с.
- **Полка**: `ShelfFeature` (377), `ShelfStore`; файлы перетаскиванием, до 24, `shelf.json` (массив путей), 4 видимых ряда, клик — открыть, × — убрать, «Очистить», перетаскивание обратно, чистка исчезнувших.
- **HUD громкости**: изменения общей громкости.
- **Батарея**: `BatteryAlerts` — подключено, 20 %, 10 %; опрос 30 с + `PowerModeChanged`.
- **Раскладка**: `GetKeyboardLayout` потока переднего окна; Caps Lock через `GetKeyState`.
- **Приватность**: опрос `CapabilityAccessManager\ConsentStore\{microphone,webcam}` раз в 2 с (LastUsedTimeStart > 0 и Stop == 0, включая NonPackaged); имя приложения в HUD.
- **Загрузки**: наблюдатель папки «Загрузки» (GUID `{374DE290-123F-4565-9164-39C4925E467B}` из User Shell Folders), фильтр `DownloadNames.IsFinished`, всплытие 4 с.
- **Первый запуск / онбординг**: `FirstRun.Run` включает автозапуск, ставит `firstRunDone`; страница предлагает Подключить / Позже для найденных CLI; приветственное всплытие.

### Окно настроек (`SettingsWindow.cs` 380 строк; светлая/тёмная тема Windows; `SettingsLauncher` открыть-или-сфокусировать) — ABSENT
- **Основные**: Запускать вместе с Windows; Монитор (выбор); Прятать в полноэкранных приложениях; Не закрывать вкладки браузера; Вид в простое (Капсула / Полоска / Скрыт).
- **Активности (10)**: Музыка, ИИ-агенты, Чат, Таймер, Полка, Громкость, Батарея, Раскладка и Caps Lock, Микрофон и камера, Загрузки.
- **ИИ-агенты**: Claude Code и Codex — подключить/отключить и статус (Подключено / Найден, не подключён / Не найден); «Отвечать на разрешения в острове»; «Время на ответ»; «Чат по умолчанию» Claude/Codex.
- **Горячая клавиша**: «Открывать чат сочетанием»; выбор сочетания со статусом «активно/занято».
- Свои контролы: `ToggleSwitch`, `SegmentedControl`, `IconButton`, `ProgressBarSlim`, `ProgressRing`, `SlimScrollBar`.

### Трей, автозапуск, экземпляр, аргументы, пути, лог
| Что | C# | Rust |
|---|---|---|
| Трей (`NotifyIcon`, переустановка после перезапуска Explorer) | Настройки, Скрыть/Показать остров, Перезапустить, Выход; двойной клик — настройки; значок — иконка приложения | ABSENT (правый клик — выход, `main.rs:611`) |
| Перезапуск | скрытый PowerShell ждёт pid и запускает снова (`RestartCommand`) | ABSENT |
| Автозапуск | Run `DynamicIsland` = `"<exe>" --autostart`; только для файла `DynamicIsland.exe`; песочница — без | ABSENT |
| Один экземпляр | мьютекс `Local\DynamicIsland.Singleton`; песочница `Local\DynamicIsland.<sha1(lower(trim(dataDir)))[..8]>`; брошенный мьютекс забирается | ABSENT |
| Второй запуск | POST `/di-hook/app/<token>/show-settings` (таймаут 2 с, порт = `--port` или `hookPort`), выход 0 | ABSENT |
| Аргументы (`AppArgs.cs`, без учёта регистра, неизвестные игнорируются) | `--demo [имя]` (по умолчанию idle), `--data-dir`, `--port` (1..65535), `--claude-settings`, `--codex-home`, `--connect-claude`, `--connect-codex`, `--disconnect-all`, `--settings`, `--autostart`; песочница = demo или data-dir | PARTIAL: нет `--demo`, `--settings`, `--autostart`, проверки диапазона порта; есть отладочные `--shot`, `--media-dump` |
| `--disconnect-all` | до мьютекса, без вишек, выход 0 | PARTIAL: окно всё равно открывается |
| Лог | `island.log`, ротация 1 МБ, 3 файла, потокобезопасно, INFO/WARN/ERROR; глобальные обработчики логируют и не падают | ABSENT (`eprintln!`) |
| Пути | см. D | PARTIAL: только `settings.json` |
| Демо | сцены: idle, sliver, media, media-peek, media-expanded, agents, permission, done, chat, timer, timer-done, shelf, volume, battery, download, layout, privacy, bubble, onboarding, tour (3 с шаг); служебные: hidden-idle, shape-compact, shape-peek, shape-expanded, shape-tour, crash | PARTIAL: `--shot <путь> <сцена>` рисует вне экрана (`demo_media`, `demo_agents`); живого `--demo` нет |
| Иконка приложения | `Assets/app.ico` в exe | ABSENT (нет `build.rs`) |
| Манифест | PerMonitorV2, longPathAware, asInvoker | PARTIAL: PerMonitorV2 из кода (`main.rs:635`) |

### Установка, удаление, релиз
- `install.ps1`: нужен .NET 8 SDK; останавливает остров из папки назначения; `dotnet publish -c Release -r win-x64 --self-contained false` во временную папку и копирует; по умолчанию `%LOCALAPPDATA%\Programs\DynamicIsland`; ярлык `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Dynamic Island.lnk` (TargetPath, WorkingDirectory, Description «Dynamic Island»); автозапуск, если в `settings.json` нет `autostart:false` — значение Run `"<exe>" --autostart`; запуск. Параметры: `-Destination`, `-NoAutostart`, `-NoShortcut`, `-NoLaunch`, `-RunKeyPath`, `-ShortcutPath`.
- `uninstall.ps1`: отказывается от чужих папок (нужен `DynamicIsland.exe`; для `-DataDir` — `"hookToken"` в `settings.json`); останавливает процесс; `<exe> --disconnect-all` (с `--claude-settings`, `--codex-home`, `--data-dir`, скрыто, код выхода проверяется); убирает Run и ярлык; удаляет папку; `-Purge` — ещё `%APPDATA%\DynamicIsland` и `%LOCALAPPDATA%\DynamicIsland`.
- Оба скрипта зависят от `dotnet publish`, имени `DynamicIsland.exe` и контракта `--disconnect-all`.
- Релиз: самодостаточный exe в `DynamicIsland-win-x64.zip`. Рецепт в репозитории не записан (собирался `dotnet publish -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:Version=X`).

## Отрисовка Rust
- D3D11 + DXGI flip-sequential swap chain (premultiplied alpha, для композиции) + DirectComposition на HWND + Direct2D (`gfx.rs:866-912`); окно `WS_EX_NOREDIRECTIONBITMAP`.
- Текст: DirectWrite, ru-ru, «Segoe UI Variable Display/Text», без переноса, многоточие.
- Значки: шрифт «Segoe Fluent Icons» (те же коды, что в C#) + SVG-пути (нота, агент, папка, знаки Claude и Codex).
- Память: C# держит `RenderMode.SoftwareOnly` ради < 150 МБ (ADR 0003); Rust — аппаратный путь, замер 2026-11-08 при музыке: 0,23 % ядра и 59 МБ (у C# ~1,8 % и 176 МБ).
- Ввод: свой wndproc (`WM_LBUTTONDOWN/UP`, `WM_MOUSEWHEEL`), опрос курсора 50 мс, переключение click-through. Доступности нет.

## C. Трудные места для Rust
| Нужно | C# | Rust сейчас |
|---|---|---|
| Текст, перенос, многоточие | `TextBlock` | DirectWrite есть; перенос частично (`wrapped`) |
| Окно настроек | WPF | нет. Варианты: свои D2D-контролы во втором окне; GUI-крейт (egui/slint); нативные контролы Win32 |
| Тема настроек | `AppsUseLightTheme` (реестр) | нет (`Win32_System_Registry` не включён) |
| Трей и меню | `NotifyIcon` | нет: `Shell_NotifyIconW` (`Win32_UI_Shell`), меню, `TaskbarCreated` |
| Перетаскивание файлов внутрь и наружу | WPF | нет: OLE `IDropTarget` + `RegisterDragDrop`, источник `CF_HDROP`; окно click-through — менять хит-тест |
| SMTC | CsWinRT | есть |
| Громкость: пик, установка, mute, события | NAudio | частично: чтение; нет установки и `IAudioEndpointVolumeCallback` |
| Микрофон/камера | реестр `ConsentStore` | нет |
| Раскладка, Caps Lock | `GetKeyboardLayout`, `GetKeyState` | нет |
| Батарея | `PowerStatus`, `SystemEvents` | нет: `GetSystemPowerStatus` + `WM_POWERBROADCAST` или опрос |
| Горячая клавиша | `RegisterHotKey` | нет |
| Переднее окно, полноэкранное | `SetWinEventHook` + `SHQueryUserNotificationState` + DWM | частично; нужны `Win32_UI_Accessibility`, `Win32_UI_Shell`, `Win32_Graphics_Dwm` |
| Мониторы и имена | `EnumDisplayMonitors`, `QueryDisplayConfig` | нет |
| Реестр (Run, ConsentStore, тема, «Загрузки») | `Registry` | нет |
| Мьютекс | `Mutex` | нет: `CreateMutexW`, `ERROR_ALREADY_EXISTS`, `WAIT_ABANDONED`; SHA-1 для имени песочницы |
| Ярлык, процессы чата, перезапуск | `WScript.Shell`, `Process` | `std::process::Command` + `CREATE_NO_WINDOW`; `.cmd` |
| JSON | `System.Text.Json` | `serde_json` + `preserve_order` |
| HTTP | `TcpListener` | std `TcpListener` |
| Атомарная запись, копии | `File.Replace` | `write_atomic`, `.bak` — есть |
| Случайный токен | `RandomNumberGenerator` | `BCryptGenRandom` — есть |
| Значки файлов на полке | WPF, shell | нет: `IShellItemImageFactory` или `SHGetFileInfo` |
| Иконка и манифест | csproj | нет `build.rs` |
| Крейты | | `windows 0.62.2`, `windows-numerics 0.3.1`, `serde`, `serde_json` |

## D. Контракты совместимости (должны совпадать байт в байт)
- **Сервер**: `127.0.0.1:47823` (`hookPort`, перекрывается `--port`). `POST /di-hook/{claude|codex}/<token>` и `POST /di-hook/app/<token>/show-settings`. Токен — в пути URL, не в заголовке. Коды: 404 плохой маршрут, 403 плохой токен, 405 метод, 400, 413 тело > 1 МБ, 431 заголовок > 16 КБ. Ответы без решения — пустое тело. Тело решения — `HookPayloadMapper.PermissionResponse(decision)`, для «В терминале» — пустое.
- **Токен**: `hookToken` — 32 строчных hex (16 случайных байт); если нет — создаётся и записывается атомарно.
- **Команды Claude** (`AgentHooks.Command`) в `~/.claude/settings.json`:
  `curl.exe -s [-o NUL ]--connect-timeout 1 -m <сек> --data-binary "@-" http://127.0.0.1:<port>/di-hook/claude/<token> ; exit 0`
  - `SessionStart`, `UserPromptSubmit`, `Notification`, `Stop`, `SessionEnd` (без matcher); `PreToolUse`, `PostToolUse` (matcher `*`) — `-m 2`, `-o NUL`, `timeout` 5.
  - `PermissionRequest` — matcher `*`, `-m 320`, без `-o NUL`, `timeout` 330.
  - строки в `rust/src/agent_io.rs:386-404` совпадают (тест `hook_commands_match_the_installed_form`).
- **Codex** (`~/.codex/hooks.json`; дом из `--codex-home`, иначе `CODEX_HOME`, иначе `~/.codex`): один `PermissionRequest`, matcher `*`, `timeout` 330.
  - `command`: `curl.exe -s --connect-timeout 1 -m 320 --data-binary "@-" http://127.0.0.1:<port>/di-hook/codex/<token> ; exit 0`
  - `commandWindows`: `cmd.exe /d /c "curl.exe -s --connect-timeout 1 -m 320 --data-binary @- http://127.0.0.1:<port>/di-hook/codex/<token> & exit /b 0"` — именно `& exit /b 0` (ADR 0011). Rust совпадает.
- **Раскладка JSON** обоих файлов: `{"hooks":{Event:[{"matcher"?, "hooks":[{"type":"command","command","commandWindows"?,"timeout"}]}]}}`. «Наше» — команда содержит `/di-hook/`. Установка сначала убирает наше, потом добавляет по группе на запись; пустые группы и события удаляются. Перед записью — байтовая копия (`.bak`, `-2.bak`…), затем временный файл и замена, отступы, кириллица без экранирования. Нечитаемый файл — отказ, файл не трогается. В `agent_io.rs` всё совпадает, кроме имени копии и отступов — сверить байтами с тестами C#.
- **settings.json** в `%APPDATA%\DynamicIsland\` (или `--data-dir`): camelCase, перечисления строками, с отступами, атомарная запись; испорченный файл переименовывается в `settings.json.broken-<yyyyMMdd-HHmmss>`; неизвестные поля игнорируются. Поля и умолчания: `schemaVersion` 1, `firstRunDone` false, `autostart` true, `monitorDeviceName` null, `hideInFullscreen` true, `tuckOverWindows` true, `idleStyle` "Pill"|"Sliver"|"Hidden", `features` {`media`, `agents`, `chat`, `timer`, `shelf`, `volumeHud`, `battery`, `keyboard`, `privacy`, `downloads` — все true}, `defaultChatProvider` "Claude"|"Codex", `chatHotkey` true, `chatHotkeyCombo` "Ctrl+Alt+Space", `claudeConnected` false, `codexApprovalsConnected` false, `approvalsInIsland` true, `approvalTimeoutSec` 60 (15..300), `hookPort` 47823, `hookToken` "". Rust сейчас читает только `hookToken`, `hookPort`, `approvalsInIsland`, `approvalTimeoutSec`, `features.agents`.
- **Прочие файлы**: `shelf.json` в папке данных (массив путей); лог `%LOCALAPPDATA%\DynamicIsland\logs\island.log` (песочница `<data-dir>\local\logs`); папка чата `%LOCALAPPDATA%\DynamicIsland\chat-workspace`; Claude по умолчанию `~\.claude\settings.json`.
- **Run**: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, значение `DynamicIsland` = `"<полный путь exe>" --autostart`; exe обязан называться `DynamicIsland.exe`.
- **Мьютекс**: `Local\DynamicIsland.Singleton`; песочница — `Local\DynamicIsland.<первые 8 hex SHA-1 от lowercase(dataDir без завершающего \ или /)>`.
- **Папка установки** `%LOCALAPPDATA%\Programs\DynamicIsland\DynamicIsland.exe`; **ярлык** `…\Start Menu\Programs\Dynamic Island.lnk`; заголовок окна и подсказка трея «Dynamic Island».
- Rust регистрирует класс окна `DynamicIslandRust` — внешне не используется; скрипты ищут процесс `DynamicIsland` → exe Rust должен называться `DynamicIsland.exe` (сейчас пакет `dynamic-island` → `dynamic-island.exe`).

## E. Тесты C#
| Папка | Методов | Состав |
|---|---|---|
| корень | 58 | ActivityHub 5, FeatureManager 7, HoverDwell 4, IslandPresenter 7, IslandShapeGeometry 5, IslandWindowLayout 7, PeekQueue 9, PrivacyDotsLayout 2, SettingsStore 5, Spring 7 |
| Agents | 89 | AgentHub 13, ClaudeHooks 2, CodexHooks 9, CodexRolloutParser 12, CodexRolloutWatcher 8, CodexSessionJoin 7, FullClick 6, GlyphMotion 1, HookPayloadMapper 9 (40 InlineData), HookServer 12, HooksJsonInstaller 10 |
| Chat | 43 | ChatRunner 12, ChatSession 13, HotkeyService 1, StreamParser 17 |
| Demo | 14 | DemoTour 11, BlindFixShot 3 (снимки, не переносятся) |
| Extras | 44 | HudLogic 11, ShelfFeature 7, ShelfStore 9, TimerFeature 5, TimerModel 9, ExtrasModules 2, PeekRepeek 1 |
| Media | 15 | AppNames 3, ColorExtractor 6, MediaSnapshot 6 |
| Shell | 40 | AgentConnections 6, AutostartService 3, FirstRun 3, HotkeyChoices 5, OnboardingYield 3, RestartCommand 2, SettingsTheme 3, SettingsWindow 5, StartupGuard 4, TrayIcon 3, UninstallScript 3 |

Переносить как юнит-тесты Rust (контракты, первыми):
1. Presenter и раскладка: IslandPresenter (tucked, sliver, hidden), IslandWindowLayout, IslandShapeGeometry (капсула), PrivacyDotsLayout. Текущие Rust-тесты кодируют старый вырез и компакт 300 — переписать.
2. Движение и очереди: Spring, HoverDwell, PeekQueue, PeekRepeek, ActivityHub.
3. Агенты: AgentHub, HookPayloadMapper (40 случаев), CodexRolloutParser, CodexSessionJoin, CodexRolloutWatcher, HookServer, ClaudeHooks, CodexHooks, HooksJsonInstaller (эталонный JSON — главное для совместимости).
4. Чат: StreamParser, ChatSession, argv-часть ChatRunner.
5. Настройки и оболочка: SettingsStore, AutostartService, FirstRun, HotkeyChoices, имя мьютекса, AgentConnections, RestartCommand, UninstallScript.
6. Мелочи: TimerModel, ShelfStore, HudLogic (батарея, загрузки, раскладка и приватность `FindActive`), AppNames, ColorExtractor, MediaSnapshot.
7. Не переносятся (WPF): DemoTour, BlindFixShot, SettingsWindow, TrayIcon, FeatureManager, StartupGuard, ShelfFeature/TimerFeature — заменить проверками снимков `--shot`.

## Пути
C#: `src\DynamicIsland\` (`App.xaml.cs`, `AppArgs.cs`, `Core\`, `Platform\`, `UI\IslandWindow.cs`, `Features\*`), `tests\DynamicIsland.Tests\`, `install.ps1`, `uninstall.ps1`.
Rust: `rust\src\` (`main.rs` 836, `island.rs` 463, `gfx.rs` 990, `media.rs` 560, `agents.rs` 913, `agent_io.rs` 948), `rust\Cargo.toml`; `rust\target` 2,2 ГБ — не в git.
