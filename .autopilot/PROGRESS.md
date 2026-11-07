<!-- autopilot:progress -->
# Dynamic Island для Windows — что осталось

Последняя сборка: `.autopilot/2026-11-07-dynamic-island/` — остров с музыкой, агентами Claude Code и Codex, чатом, вишками, треем, настройками, автозапуском и установкой одной командой; 396 тестов зелёные, слепая приёмка из чистого клона пройдена.

## Договорились — не пересматривать

—

## Не доделано

- Не проверено вживую (нужен ручной ввод): ответ на разрешение кнопкой в острове с настоящим агентом, чат с настоящим Claude/Codex, горячая клавиша чата, кнопки музыки, перетаскивание файлов на полку (R04, R05, R07, R08)
- Не проверено вживую: настоящая установка в `%LOCALAPPDATA%\Programs`, ярлык в «Пуске», запуск после перезагрузки Windows (R13, R17i)
- Codex с настоящей сессией не проверен: живой сессии не было, `codex exec` в проверках не запускали (R06)
- Проверка подлинности сервера для хуков (TLS с закреплённым ключом или именованный канал) — не сделана, см. «Известные баги» (R05, R06)

## Известные баги

- Пока остров выключен, чужой локальный процесс может занять порт 47823 и ответить «allow» на PermissionRequest Claude/Codex — `Core/Agents/AgentHooks.cs` (быстрые хуки уже защищены `-o NUL`)
- Повторённый ключ в `~/.claude/settings.json` → `ArgumentException` вместо `HooksConfigException`, подключение/отключение молча не срабатывает — `Core/Hooks/HooksJsonInstaller.cs:125`
- `--disconnect-all` выходит с 0, даже если файл хуков не изменился; `uninstall.ps1` пишет «Хуки убраны» — `Features/Agents/AgentsModule.cs:27`, `CodexAgents.cs:27`
- Текст Deny с кириллицей, комментарий обещает ASCII — `Core/Agents/HookPayloadMapper.cs:50`
- Сессия Codex, закончившая ход до старта острова, показана «Запущен» — `Platform/CodexRolloutWatcher.cs:246`
- Alt+F4 при наборе в чате закрывает окно острова до «Перезапустить» — `UI/IslandWindow.cs` (нет `OnClosing`)
- Второй запуск открывает настройки, но без `AllowSetForegroundWindow` окно может быть позади — `App.xaml.cs` (`NotifyFirstInstance`)
- `install.ps1 -NoAutostart` без `-NoLaunch` автозапуск не выключает — `install.ps1:85`, `FirstRun.cs`
- Тест `ExtrasModulesTests` держит настоящий порт 47823 и горячую клавишу чата на время прогона — `tests/.../Extras/ExtrasModulesTests.cs:41`
- Тесты окна лезут в приватное дерево (`Children[1]`, reflection `OnFrame`) — `tests/.../IslandWindowLayoutTests.cs:56`, `Demo/DemoTourTests.cs:73`
- «Музыка» выкл/вкл в течение 5 мин после паузы → пауза в компакте навсегда (`_pausedAt` не сбрасывается) — `Features/Media/MediaModule.cs:89,170`
- Если запрос A ушёл в терминал по таймауту, запрос B той же сессии висит в острове до своего таймаута — `Core/Agents/AgentHub.cs`
- Во всплытии «Разрешить» отвечает со второго клика: первый раскрывает остров (сознательно, ради безопасности) — `UI/IslandWindow.cs` `OnIslandPressed`
- В логе не видно, какую запасную горячую клавишу чата взял остров, когда `Ctrl+Alt+Space` занят — `Features/Chat/ChatModule.cs`
- Предупреждение сборки CS8603 — `Platform/TrayIcon.cs:61`

## Правки без автопилота

<!-- дата — что — почему; пишет обычная сессия, следующая сборка разбирает -->
