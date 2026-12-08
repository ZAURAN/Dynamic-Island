# F1 — Ремонт ветки: удаление, время на ответ, поиск CLI в чате, кадры после модального цикла

**Требования:** R12i, R04i, R05i, G02, R02i
**Зависит от:** —
**Зона:** `uninstall.ps1` · `rust/src/features/agents.rs` · `rust/src/agents/server.rs` · `rust/src/chat/runner.rs` · `rust/src/ui/window.rs`
**Волна:** 6
**Ревью:** да — ремонт ветки
**Модель:** сильная

## Что должно заработать

Находки проверки всей ветки, подтверждённые скептиком, закрыты.

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»
> issue #2: «не подвязало клод мой»

## Разделы спецификации

Истории 20, 26, 35, 47, 54; `interfaces.md` (таски 04, 07, 11).

## Критерии приёмки

- [ ] uninstall.ps1:78 — папка из `-Destination` удаляется целиком, только если в ней лишь файлы острова (DynamicIsland.exe и известные остатки C#-версии из списка install.ps1); иначе удаляется только DynamicIsland.exe, и скрипт пишет, что папка оставлена. Проверка на тестовой папке с чужим файлом — чужой файл остаётся
- [ ] rust/src/features/agents.rs:172 — сервер берёт approval_timeout_sec (клэмп 15..300) из текущих настроек на каждом PermissionRequest (например, общий Arc<AtomicU64>, обновляемый при смене настроек); тест: после update_settings(approval_timeout_sec) следующий Ask получает новый deadline
- [ ] rust/src/chat/runner.rs:39 — у CliLocator::default_dirs и connections::search_dirs один список папок (default_dirs возвращает connections::search_dirs()); тест: claude.exe в <USERPROFILE>\.local\bin на временной папке находит Runner::is_available, относительная запись PATH игнорируется
- [ ] rust/src/ui/window.rs:131 — WM_VSYNC или WM_JOBS, пришедшие, пока App занят (модальный цикл SHDoDragDrop внутри on_pointer), не останавливают кадры и задания: после выхода из модального цикла следующий кадр приходит сам, накопленные задания выполняются без нового post (сброс pending и повторный PostMessage, когда with_app не удался, или дочитка в конце dispatch); тест на логику пейсера
- [ ] `cargo test` и `cargo build --release` зелёные
