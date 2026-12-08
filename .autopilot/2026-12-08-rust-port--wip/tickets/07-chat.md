# 07 — Чат с Claude/Codex по горячей клавише

**Требования:** R05i
**Зависит от:** 02
**Зона:** `rust/src/features/chat.rs`, `rust/src/chat/**`, `rust/src/platform/hotkey.rs`, `rust/src/platform/clipboard.rs`
**Волна:** 3
**Ревью:** нет
**Модель:** сильная

## Что должно заработать

Чат как в C#: горячая клавиша (`Ctrl+Alt+Space` или первая свободная из запасных) открывает страницу «Спросить» с полем ввода; вопрос уходит в `claude -p …` или `codex exec …` выбранного по умолчанию провайдера; ответ течёт потоком; Стоп, Новый чат, Копировать; ошибки по-русски.

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Разделы спецификации

Истории 24–27; «Решения по реализации» — ввод чата; C#: `Features/Chat/*`, `Core/Chat/*` (`ChatSession`, `StreamParsers`, `ChatRunner`, `CliLocator`), `UI/Settings/HotkeyChoices.cs`, `Platform/HotkeyService.cs`.

## Критерии приёмки

- [ ] Тесты перенесены: `StreamParserTests` 17, `ChatSessionTests` 13, argv-часть `ChatRunnerTests`, `HotkeyChoicesTests` 5
- [ ] Поиск CLI: PATH + `%APPDATA%\npm`, `.exe` затем `.cmd` через cmd; вопрос через stdin UTF-8 без BOM; папка `chat-workspace`; таймаут простоя 5 мин; процессы без окна
- [ ] Горячая клавиша: message-only окно, `RegisterHotKey` + `MOD_NOREPEAT`, запасные по порядку C#; выбранная — в лог и доступна настройкам (`chat::hotkey::active()`)
- [ ] Поле ввода: кириллица, Backspace/Delete, стрелки, Shift+стрелки выделение, Enter — отправить, Shift+Enter — перенос, Ctrl+V/Ctrl+C/Ctrl+A, Esc — закрыть, каретка мигает; модель поля покрыта тестом
- [ ] Ответ с переносом строк и прокруткой; кнопки Стоп / Новый чат / Копировать; «Claude Code не найден» и прочие тексты как в C#
- [ ] Демо-сцена `chat`; снимок посмотрен; ручной прогон в песочнице с настоящим `claude` дал ответ (если `claude` есть в PATH)
