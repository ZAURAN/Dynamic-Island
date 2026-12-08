# 04 — Агенты Claude Code и Codex, онбординг

**Требования:** R04i, R11i, R10i, G02
**Зависит от:** 02
**Зона:** `rust/src/features/agents.rs`, `rust/src/features/onboarding.rs`, `rust/src/agents/**`
**Волна:** 3
**Ревью:** да — совместимость хуков (запись в чужие файлы пользователя)
**Модель:** сильная

## Что должно заработать

Агенты как в C#: сессии, состояния, всплытия, разрешения в острове, подключение/отключение хуков байт-в-байт с C#, наблюдатель rollout Codex. Страница онбординга первого запуска: найденные Claude/Codex — «Подключить» / «Позже», приветственное всплытие.

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Из GitHub, дословно

> issue #2: «не подвязало клод мой»

## Разделы спецификации

Истории 19–23, 39, 54, 55 (страница онбординга), 40; `notes.md` §D (сервер, команды, раскладка JSON); C#: `Core/Agents/*`, `Platform/HookServer.cs`, `Platform/CodexRolloutWatcher.cs`, `Features/Agents/*`, `Features/Onboarding/*`, `Core/Hooks/HooksJsonInstaller.cs`.

## Критерии приёмки

- [ ] Перенесены тесты: `AgentHubTests` 13, `HookPayloadMapperTests` (40 случаев), `CodexRolloutParserTests`, `CodexSessionJoinTests`, `CodexRolloutWatcherTests`, `HookServerTests`, `ClaudeHooksTests`, `CodexHooksTests`, `HooksJsonInstallerTests` (эталонный JSON байт-в-байт: отступы, имена копий `.bak`/`-2.bak`, кириллица), `AgentConnectionsTests` (кроме читающего настоящий профиль), `FullClickTests` (логика)
- [ ] Страница агентов, строки, значки Claude/Codex, анимация звёздочки, прокрутка — как в C# `AgentViews.cs`/`AgentsFeature.cs` (компакт 320)
- [ ] Всплытие разрешения: Разрешить / Отклонить / В терминале, рамка, первый клик раскрывает (как в C#), таймаут 15..300 → терминал
- [ ] Статус подключения (Подключено / Найден, не подключён / Не найден) доступен окну настроек: `agents::connections::status(paths) -> {claude, codex}` и `connect/disconnect`
- [ ] Порт занят — остров работает, WARN в лог, статус доступен настройкам
- [ ] Онбординг: страница и приветственное всплытие как C# `Features/Onboarding`; тест `OnboardingYieldTests`
- [ ] Песочница: настоящий `claude -p "привет" --settings <tmp>\claude\settings.json` в отдельной папке даёт в логе события SessionStart / PromptSubmitted / Stopped / SessionEnd (команда из AGENTS.md, exe — Rust)
- [ ] Демо-сцены `agents`, `permission`, `done`, `onboarding`; снимки посмотрены
- [ ] G02: поиск Claude/Codex CLI — PATH, `%APPDATA%\npm`, `%USERPROFILE%\.local\bin`, `%LOCALAPPDATA%\Programs\claude`, `.exe`/`.cmd`; тест на временных папках
- [ ] G02: CLI не найден, но есть `~/.claude` — «Подключить» всё равно доступна (онбординг и `connections`); сбой подключения — статус с причиной по-русски и запись в лог с путём файла; тест
