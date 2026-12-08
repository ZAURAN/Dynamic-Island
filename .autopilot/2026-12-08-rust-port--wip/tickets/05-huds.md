# 05 — Всплытия: батарея, раскладка и Caps Lock, микрофон и камера, загрузки

**Требования:** R08i
**Зависит от:** 02
**Зона:** `rust/src/features/battery.rs`, `rust/src/features/keyboard.rs`, `rust/src/features/privacy.rs`, `rust/src/features/downloads.rs`, `rust/src/platform/power.rs`, `rust/src/platform/registry_watch.rs` (если нужен)
**Волна:** 3
**Ревью:** нет
**Модель:** обычная

## Что должно заработать

Четыре HUD-вишки как в C#: «Зарядка · N %», «Низкий заряд» на 20 и 10 %; смена раскладки и Caps Lock; микрофон/камера — всплытие с именем приложения и точки в острове; «Загрузка завершена · имя».

## Из брифа, дословно

> «мне нужно чтобы ты мне переписало на язык Rust»

## Разделы спецификации

Истории 13 (точки — API из таска 02), 30–33; C#: `Features/Battery/*`, `Features/Keyboard/*`, `Features/Privacy/*`, `Features/Downloads/*`, `Platform/PowerService.cs`, `Platform/KeyboardService.cs`, `Platform/PrivacyService.cs`, `Features/Battery/ExtrasUi.cs` (`HudPeek`).

## Критерии приёмки

- [ ] Общая рисовалка HUD-всплытия (значок в круге с подложкой + заголовок + подзаголовок) как `ExtrasUi.HudPeek` — в `features/battery.rs` как `pub fn hud_peek`, остальные три её зовут
- [ ] Батарея: `GetSystemPowerStatus` + `WM_POWERBROADCAST`/опрос 30 с; ПК без батареи — тишина; тесты `BatteryAlerts` перенесены
- [ ] Раскладка: язык переднего окна, Caps Lock; тексты как в C#; тест логики перенесён
- [ ] Приватность: опрос ConsentStore 2 с (включая NonPackaged), имя приложения, `hub.set_privacy(mic, cam)`; тест `FindActive` перенесён
- [ ] Загрузки: папка из User Shell Folders `{374DE290-…}`, иначе `%USERPROFILE%\Downloads`; наблюдение `ReadDirectoryChangesW` в потоке; `DownloadNames.IsFinished` (тест перенесён); всплытие 4 с
- [ ] Демо-сцены `battery`, `layout`, `privacy`, `download`; снимки посмотрены
