# 02 — Остров: капсула и всё поведение окна как в C#

**Требования:** R02i
**Зависит от:** 01
**Зона:** `rust/src/island/**`, `rust/src/ui/**`, `rust/src/platform/foreground.rs`, `rust/src/platform/monitors.rs`, `rust/src/app/**` (только вызовы окна), `rust/src/demo.rs`, `rust/src/main.rs`
**Волна:** 2
**Ревью:** да — фундамент
**Модель:** сильная

## Что должно заработать

Окно острова повторяет C#-версию: капсула на 8 DIP под кромкой со всеми скруглёнными углами, простой/полоска/скрыт, компакт с клэмпом 140..420, всплытие, раскрытый с вкладками по числу вишек со страницами, пузырёк второй активности, наведение с кромки, клик, полноэкранное скрытие, полоска над вкладками у самой кромки, выбор монитора и DPI, точки приватности, пульс и «прыжок», режим фокуса для ввода, приём перетаскиваемых файлов. Вишки рисуются через трейт `Feature` — окно о конкретных вишках не знает.

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Разделы спецификации

Истории 3–14; «Решения по реализации» (отрисовка, перетаскивание, ввод чата — только режим фокуса окна, нагрузка); `notes.md` «Окно и форма»; C#: `UI/IslandWindow.cs`, `Core/Island/*`, `UI/IslandShapeGeometry.cs`, `UI/PrivacyDotsLayout.cs`, `Platform/ForegroundWatcher.cs`, `Platform/MonitorService.cs`.

## Критерии приёмки

- [ ] `island::layout` — константы C# `IslandLayout` (TopGap 8, IdlePill 180×30 r15, IdleSliver 120×5 r2.5, Peek 400×76 r28, Bubble 36, Compact 140..420 h36 r18, Expanded 560 × 200..400 r36, WindowSize 760×468); `island::shape` — капсула; тесты перенесены из `IslandShapeGeometryTests`, старые тесты выреза удалены
- [ ] `island::presenter::compute` — правила C# с Tucked, HiddenByUser, RequestedPage, Secondary, IdleStyle; тесты перенесены из `IslandPresenterTests` (все 7)
- [ ] Зона наведения от y=0 окна во всех состояниях; полоска/скрытый — полоса `TopGap+h+10`; `HoverDwell` с `Reset(requireExit)`; тесты из `HoverDwellTests`, `IslandWindowLayoutTests` (логическая часть)
- [ ] Отступ сверху — пружина: 8, под Tucked-полоской 0; `IsUnderIsland` с высотой `TopGap+36` — тест на прямоугольниках
- [ ] Полноэкранное: `SHQueryUserNotificationState`, DWM extended frame bounds, исключения оболочки и zoomed+caption, `SetWinEventHook` (foreground + location), повторный topmost; логика на прямоугольниках покрыта тестом
- [ ] Монитор: `EnumDisplayMonitors` + имена `QueryDisplayConfig`, выбор по `monitorDeviceName`, иначе основной; `WM_DPICHANGED`/`WM_DISPLAYCHANGE` — переразмещение; тест выбора на данных
- [ ] Точки приватности: резерв и раскладка как `PrivacyDotsLayout` (тесты перенесены); API для вишки приватности (`hub.set_privacy(mic, cam)`)
- [ ] Вкладки по числу включённых вишек со страницами; пузырёк справа, клик открывает страницу второй активности; смена содержимого на 40 % пути формы
- [ ] Пульс таймера (1→1,04 ×3, свечение) и «прыжок» первого запуска; учёт «уменьшить анимацию» Windows
- [ ] Режим фокуса (`wants_focus` вишки): окно снимает NOACTIVATE и получает клавиатуру, `on_key` с `WM_CHAR`/`WM_KEYDOWN`; выход по Esc/клику вне
- [ ] Перетаскивание внутрь: `RegisterDragDrop`, во время drag окно ловит мышь и раскрывается, `on_drop` вишке, которая согласилась
- [ ] Перерисовка только при изменениях/анимациях (покой — ни одного кадра в секунду); потеря устройства D3D — пересоздание
- [ ] `--shot <png> <сцена>` для сцен формы `idle`, `sliver`, `hidden-idle`, `shape-compact`, `shape-peek`, `shape-expanded`, `bubble`; снимки в `shots/rust/` посмотрены — совпадают с C# по форме и размерам
