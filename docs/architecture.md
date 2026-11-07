# Архитектура

Почему так — `docs/adr/`. Слова — `CONTEXT.md`. Здесь: как устроено сейчас.

## Слои (`src/DynamicIsland/`)

- `Core/` — чистая логика без WPF/WinRT (даже `Color` нельзя: цвет — `(byte r,g,b)`). Время подаётся снаружи (`Func<DateTimeOffset>`), потому тестируется без окна. Не потокобезопасна.
- `Platform/` — Win32, WinRT, процессы, реестр, сеть: `HookServer`, `CodexRolloutWatcher`, `ChatRunner`, `MediaService`, `AudioService`, `AutostartService`, `AppPaths`, `Log`.
- `UI/` — `IslandWindow` (единственное окно), `IIslandFeature`, `Composition/` (`FeatureManager`, `FeatureContext`), `Controls/`, `Settings/`, `Theme.xaml`.
- `Features/<Имя>/` — клей одной вишки: `<Имя>Module` (фабрика) + `<Имя>Feature` (виды и модель вида).
- `Demo/` — сценарии `--demo`, кормят виды выдуманными данными.
- Зависимости только вниз: `Features` → `UI`/`Platform`/`Core`; `Core` ни на что не ссылается.

## Поток данных

1. `App.xaml.cs` разбирает `AppArgs`, строит `AppPaths`, `SettingsStore`, `ActivityHub`, `FeatureContext`, затем `FeatureManager` и `IslandWindow`.
2. `FeatureManager` находит `IFeatureModule` в сборке рефлексией, сортирует по `Order`, зовёт `HandleCommandLine`, потом `Create`; `StartEnabled` запускает те, что включены в `AppSettings.Features`. Смена настроек (`SettingsStore.Changed`) включает/выключает фичи на лету.
3. Фича публикует присутствие `ActivityHub.SetPresence(kind, priority)` и всплытия `RequestPeek(...)`. Приоритеты — константы `Priorities` (`Core/Island`).
4. `IslandPresenter.Compute(PresenterInput)` — единственное место, решающее, что показывает остров (режим, содержимое, размер). `IslandWindow` только применяет результат пружинами (`Spring`, `SpringDriver`).
5. Агенты: Claude Code шлёт хуки `curl` → `HookServer` (127.0.0.1) → `HookPayloadMapper` → `AgentHub.Apply`. Codex: активность из `~/.codex/sessions/**/rollout-*.jsonl` (`CodexRolloutWatcher` → `CodexRolloutParser` → `CodexSessionJoin`), разрешения — через хук. `PermissionRequest` держит ответ открытым до клика или таймаута (потом «терминал»).
6. Чат: `ChatRunner` запускает `claude`/`codex` как процесс, вопрос идёт через stdin, ответ разбирают `ClaudeStreamParser`/`CodexStreamParser` в `ChatEvent`.

## Границы и контракты

- Добавить вишку = новый `Features/<Имя>/<Имя>Module.cs` (`IFeatureModule`) + значение в `ActivityKind` + флаг в `FeatureToggles`. Общий файл композиции править не нужно.
- Общие синглтоны между фичами — `ctx.Services.Get(() => new X())` (`ServiceRegistry`), не статика.
- Сервис, который должен работать независимо от переключателя (`HookServer`), создаётся в `Create` модуля, не в `Start`.
- Флаги командной строки, влияющие на фичи (`--connect-*`, `--disconnect-all`), обрабатывает `IFeatureModule.HandleCommandLine`, а не `App`.
- `IIslandFeature.CompactContentWidth`/`ExpandedPageHeight` меняются → `ctx.Island?.RequestLayout()`.
- Размеры и радиусы острова — только `IslandLayout`; хоть одно число вне него — дрейф.
- Настройки: `Core/Settings/AppSettings.cs` (JSON camelCase), `SettingsStore` пишет атомарно; битый файл переименовывается в `*.broken-<ts>`.

## Соглашения

- Любая мутация хабов, моделей вида и UI — на WPF Dispatcher; сервисы маршалят через `Dispatcher.InvokeAsync`. `CodexRolloutWatcher.onEvent` приходит с рабочего потока.
- Сбой сервиса не роняет остров: `catch` → `Log.Error(ex, "контекст")` → фича деградирует. Глобальные обработчики логируют и живут дальше.
- Текст интерфейса и сообщений пользователю — русский; идентификаторы и логи — английский.
- Пространства имён не называй как тип WPF/BCL (см. ADR 0015): `Core.Countdown`, `Features.TimerHud`, `Features.KeyboardHud` при папках `Timer`/`Keyboard`.
- Новый пакет NuGet — только `NAudio` разрешён; остальное согласовать.
- Рендер `SoftwareOnly` ради памяти < 150 МБ (ADR 0003); не менять без замера.
- Правка UI закрывается снимком демо-сцены (`tools/shot.ps1`) и просмотром PNG.
- Тесты: xUnit, последовательно (`Extras/SequentialTests.cs`); чистое — фикстурами JSON/временными файлами, окна — снимком `RenderTargetBitmap`.
