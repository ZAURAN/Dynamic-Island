# Границы и правила проекта

## Правила проекта
- Стек: .NET 8, WPF, `net8.0-windows10.0.19041.0`. Сборка `dotnet build DynamicIsland.sln -c Debug` (0 ошибок; CS8603 в `TrayIcon.cs` — норма). Проверка: `dotnet test DynamicIsland.sln` (~80 с, последовательно; не включать параллельность). Один класс: `--filter FullyQualifiedName~IslandShapeGeometryTests`.
- Git на `E:` — префикс `GIT_CONFIG_COUNT=2 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' GIT_CONFIG_KEY_1=core.autocrlf GIT_CONFIG_VALUE_1=false git …`.
- Не запускать exe без `--demo`/`--data-dir` (настоящие `%APPDATA%`, `Run`, порт). Снимки: `powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario <имя> -Out shots\<имя>.png -DelayMs 2500`.
- Папку `rust/` не трогать и не коммитить. Тест `AgentConnectionsTests.Without_override_paths...` падает на этой машине и до правки (читает настоящий `~/.claude/settings.json`) — не чинить, в счёт не брать.
- `RenderMode.SoftwareOnly`, страж в `App.OnStartup` — не трогать.
- Договорились (прошлые сборки): —

## Границы, решённые в спецификации
- `IslandLayout` (`Core/Island/IslandLayout.cs`) владеет всеми числами формы: новая `public const double TopGap = 8`; радиусы `IdlePill` 15, `Compact` 18, `IdleSliver` 2.5; `ShoulderRadius` удалён; `WindowSize` выше на `TopGap` (с запасом под тень/свечение сверху).
- `IslandShapeGeometry.Build(IslandSize size, double centerX) : Geometry` — скруглённый прямоугольник `[centerX - w/2, 0] … [centerX + w/2, h]` в координатах фигуры (y = 0 — верх фигуры), все углы `Radius(size)`; `Radius` клэмп `[0, min(w/2, h/2)]`; пусто при w или h ≤ 0.01. `ShoulderX`/`ShoulderFor` удаляются.
- `IslandWindow` — единственный, кто знает про `TopGap`: всё нарисованное (фигура, содержимое, пузырёк, точки) смещено вниз на `TopGap`; `HoverZone`/`BubbleRect` в координатах окна с этим смещением; полоса «наведи на край» — от y = 0 окна.
- `PrivacyDotsLayout`, `IslandPresenter` остаются в координатах фигуры (без `TopGap`).
- `ForegroundWatcher.IsUnderIsland(monitor, halfWidthPx, heightPx)` — сигнатура прежняя; вызывающий передаёт высоту `(TopGap + Compact.Height) * dpi`.
