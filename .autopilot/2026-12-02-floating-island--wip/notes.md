# Заметки по коду (исследование 2026-12-02)

Пути от `src/DynamicIsland/`. Git — с `-c safe.directory=*`.

## Форма — `UI/IslandShapeGeometry.cs`
- `IslandSize(Width, Height, BottomRadius)` — `Core/Island/IslandTypes.cs:14`; отдельного верхнего радиуса нет.
- `Radius(s)` (24) — клэмп `BottomRadius` в `[0, min(w/2, h)]`. `ShoulderFor` (14), `ShoulderX` (21) — плечи.
- `Build(size, centerX, shoulder)` (27–49): старт `(left - sx, 0)`, дуга плеча, вниз, нижние дуги `r`, вверх, дуга плеча; верх плоский на y = 0. Пусто при w или h ≤ 0.01.
- Вызовы `Build`/`ShoulderX`: `UI/IslandWindow.cs:366` (`HoverZone`), `:510` (`ApplyShape`), тесты, `IslandLayout.ShoulderRadius`.
- `AgentsFeature.cs:244` — `AgentViews.PulseRim(IslandLayout.Peek.BottomRadius)`.

## Размеры — `Core/Island/IslandLayout.cs`
- `IdlePill` 180×30 r13; `IdleSliver` 120×5 r2.5; `Peek` 400×76 r28; `Bubble` 36×36 r18; `HiddenSize` 120×0 r0; `Compact(w)` 200..420 × 36 r16; `Expanded(h)` 560 × 200..400 r36.
- `ShoulderRadius = 8`, `BubbleGap = 6`, `HoverMargin = 24`; `WindowSize = (760, 460)`.

## Окно — `UI/IslandWindow.cs`
- `Top = 0` (98), `Position()` (292–300) → `SetWindowPos(..., m.BoundsPx.Y, …)`; `CenterX = WindowSize.w / 2` (31).
- `ApplyShape` (507–534): геометрия в `_shape.Data` и `_content.Clip`; `_shadowFx` (59) только в Expanded; `_alertFx` (57).
- `_alertScale = ScaleTransform(1,1,CenterX,0)` (55) — масштаб от верхней кромки.
- `Build` (645–653) `Canvas.SetTop(root, 0)`; root `Border` `RenderTransformOrigin (0.5, 0)`. `UpdateContent` (567–591).
- `BuildCompact` (656) — Grid высотой 36 по верху. `BuildExpanded` (670–688) — верхний отступ 12/16; `Chrome()` (388). `TabStripHeight = 30`.
- Peek (637) `Padding (18,10,18,10)`; `AgentsFeature` гасит его `Margin(-18,-10,-18,-10)`.
- `HoverZone()` (363–371): обычно `Rect(CenterX - w/2 - s, 0, w + 2s, h)`; полоска/скрытый (h < 10) — `Rect(CenterX - 90, 0, 180, 10)` у кромки. `nearZone` +24. `BubbleRect` (373–378) `Rect(_bubbleX - 18, 0, 36, 36)`.
- Пузырёк `_bubble` 36×36, `Canvas.SetTop(_bubble, 0)` (530); `UpdateBubble` (449–475): x = right + BubbleGap + 18.
- Точки приватности: `PlaceDots` (536–545) → `UI/PrivacyDotsLayout.cs` (`top = (min(h,36) - 6)/2` от y = 0), прячутся при h ≤ 12.
- Скрытие: `HiddenSize` 120×0 — сжатие в кромку; `OnFrame` (494–495) → `Hide()`. `PlayIntro` (261–266) растёт из 0×0.
- Полноэкранное: `EvaluateFullscreen` (308–316), опрос 1 с (193–202).
- Полоска над окнами (5dea566): `AppSettings.TuckOverWindows` (по умолчанию true), `ForegroundWatcher.IsUnderIsland(Monitor, compact/2*dpi, 36*dpi)` (`Platform/ForegroundWatcher.cs:74–93`) — высота перекрытия 36 от верха монитора зашита.

## Presenter — `Core/Island/IslandPresenter.cs`
`Compute` (18–36): fullscreen/hide → Hidden; hover/pin → Expanded; peek → Peek; primary && !Tucked → Compact; иначе Tucked&&Pill → Sliver, Sliver, Hidden, IdlePill.

## Rust (`rust/`, не в git)
Своя форма: `rust/src/island.rs` (`SHOULDER_RADIUS`, `outline`), `rust/src/gfx.rs`. Не трогаем.

## Тесты, которые заденет
- `IslandShapeGeometryTests`: `Pill_has_flat_top_at_zero_and_8_dip_shoulders_on_both_sides`, `Sliver_keeps_8_dip_shoulders_and_hidden_is_empty`, `Overshooting_spring_values_never_break_the_shape` (сигнатура `Build`).
- `IslandPresenterTests` — при смене радиусов (`Expanded_size_is_560_wide_height_clamped_200_to_400_radius_36` и др.).
- `IslandWindowLayoutTests` — `Children[1]` корневого Canvas = `_content`; ломаются при смене дерева.
- `PrivacyDotsLayoutTests` — если `Content`/`Dots` начнут учитывать отступ.
- `Position()`, `HoverZone`, пузырёк — без тестов.

## Демо и снимки
Сцены: `idle`, `sliver`, `hidden-idle`, `media`, `media-peek`, `media-expanded`, `agents`, `permission`, `bubble`, `privacy`, `shape-compact`, `shape-peek`, `shape-expanded`, `shape-tour`, `tour` и др. `tools/shot.ps1 -Scenario <имя> -Out shots\<имя>.png` снимает 800×470 DIP сверху по центру.

## Документы про «вырез»
- `CONTEXT.md:7–10` «Остров … приклеенная к верхней кромке экрана»; строка 3 «как вырез MacBook»; `:36–38` «Плечи».
- `README.md:3` «как вырез на MacBook»; `:76` про кромку у скрытого простоя.
- ADR кромку не закрепляют; закреплено только в прошлом spec (`2026-11-07-dynamic-island/spec.md:26,65`) и R02 прошлого манифеста — новый бриф это отменяет.
