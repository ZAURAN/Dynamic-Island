# 01 — Каркас: живой остров на экране

**Требования:** R01, R02, R03, R09, R10, R11, R12, R14i, R16i, R18i
**Зависит от:** —
**Зона:** `DynamicIsland.sln` · `src/DynamicIsland/` (App, `Core/Island`, `Core/Settings`, `Platform/` базовые сервисы, `UI/`, `Demo/`) · `tests/DynamicIsland.Tests/` · `tools/shot.ps1`
**Волна:** 1
**Ревью:** да — фундамент
**Модель:** сильная

## Что должно заработать

Запускаешь программу — сверху по центру основного монитора появляется чёрный остров формы выреза MacBook. На демо-сценариях он на пружине перетекает между простоем, компактным видом, всплытием и развёрнутой панелью; содержимое проявляется из размытия; по наведению раскрывается и сворачивается, когда мышь ушла. Мимо острова клики проходят в окна под ним, фокус он не забирает, в полноэкранном приложении прячется. Это каркас, на который следующие таски вешают музыку, агентов, чат и вишки, не трогая общих файлов.

Ticket 01 creates: the solution, the WPF project (with `NAudio` package reference already added), the test project, every Core type in «Island core» and «Settings», `AppPaths`, `Log`, `SingleInstance`, `MonitorService`, `CursorTracker`, `ForegroundWatcher`, the `IIslandFeature` contract, `UI/Composition` (`IFeatureModule`, `FeatureContext`, `ServiceRegistry`, `FeatureManager`), `IslandWindow` with `IslandShapeGeometry`, theme resources (colors, fonts, glyph font fallback per spec «Дизайн»), shared controls the features will reuse (`IconButton` with press-scale, `SegmentedControl`, `ToggleSwitch` iOS-style, `ProgressBarSlim`, `ProgressRing`), `App` entry with all arguments from «App entry» parsed (unimplemented ones — later tickets — are accepted and ignored), global exception handlers, `Demo/` infrastructure that routes `--demo <scenario>` to `IIslandFeature.ApplyDemo`, a demo-only placeholder feature for shape checks, and `tools/shot.ps1`.

## Из брифа, дословно

> «твоя задача сделать динамик айленд как на макбуках живой»
> «Все анимации и дизайн можешь проудмать и главное чтобыло в стиле эпл»
> «Оно будет работать на винде»

## Разделы спецификации

«Дизайн», «Движение», «Решения по реализации», истории 1–3, 5–7, 33, 35, 36, 41, 42, 44, 52. Границы — `interfaces.md` целиком (Island core, Settings, App entry, Feature composition, Island window, Platform services).

## Критерии приёмки

- [ ] `dotnet test DynamicIsland.sln` зелёный; тесты покрывают `Spring` (сходится к цели, перехват цели сохраняет скорость, `IsAtRest`), `PeekQueue` (схлопывание по ключу, интервал ≥ 0.8 s, приоритет, Sticky до Dismiss), `ActivityHub` (Primary/Secondary по приоритету, ничьи — последний поднятый), `IslandPresenter.Compute` (все ветви порядка из `interfaces.md`), `SettingsStore` (умолчания, атомарная запись, битый файл → `.broken-*` + умолчания, генерация `HookToken`)
- [ ] `--demo idle` и `--demo sliver`: фигура по размерам из спеки, плоский верх у кромки экрана, вогнутые плечи 8 DIP, скруглённый низ — видно на скриншоте `tools\shot.ps1`
- [ ] `--demo shape-tour` (заглушечная фича) циклически проводит фигуру через простой → компактный (+ пузырь) → всплытие → развёрнутый: переходы пружинные, содержимое меняется с размытием, без рывков при смене цели посреди анимации
- [ ] Наведение курсора на остров на 120 мс раскрывает его, уход дальше 24 DIP на 350 мс — сворачивает; работает и в режиме тонкой полоски
- [ ] Клик по прозрачной области окна острова попадает в окно под ним; клик по острову не отнимает фокус у активного окна; острова нет на панели задач и в Alt+Tab
- [ ] Остров прячется (плавно), когда активное окно занимает весь монитор (проверено окном на весь экран, напр. `F11` в браузере), и возвращается после выхода
- [ ] На мониторе 125%/150% остров чёткий и по центру; `MonitorService` отдаёт список мониторов, `MoveToMonitor` переносит остров
- [ ] В покое нет кадров отрисовки (`CompositionTarget.Rendering` отписан), процесс в `--demo idle` держит ~0% CPU и < 150 МБ рабочего набора (замер в отчёте)
- [ ] `FeatureManager` находит модули рефлексией, стартует включённые, на `Store.Changed` останавливает/запускает по переключателям — проверено тестом на заглушечных модулях
- [ ] Второй запуск без `--data-dir` не создаёт второй остров (мьютекс), запуск с `--data-dir` — отдельный экземпляр; необработанное исключение в обработчике событий логируется в `logs\island.log`, остров продолжает работать
