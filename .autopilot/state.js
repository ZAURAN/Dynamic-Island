window.STATE =
{
  "version": 2,
  "slug": "dynamic-island",
  "dir": "2026-11-07-dynamic-island--wip",
  "title": "Dynamic Island для Windows",
  "mode": "full",
  "depth": "deep",
  "tier": "T3",
  "briefFile": "2026-11-07-brief.md",
  "memoryFile": "AGENTS.md",
  "memoryOwner": "autopilot",
  "skillDir": "C:/Users/ganba/.claude/skills/autopilot",
  "baseCommit": null,
  "startedAt": "2026-11-07T20:29:56+02:00",
  "updatedAt": "2026-11-07T20:48:13+02:00",
  "finishedAt": null,
  "stages": [
    {
      "id": "preflight",
      "status": "done",
      "startedAt": "2026-11-07T20:29:56+02:00",
      "finishedAt": "2026-11-07T20:30:13+02:00"
    },
    {
      "id": "manifest",
      "status": "done",
      "startedAt": "2026-11-07T20:30:13+02:00",
      "finishedAt": "2026-11-07T20:30:46+02:00"
    },
    {
      "id": "briefing",
      "status": "skipped",
      "startedAt": "2026-11-07T20:30:46+02:00",
      "finishedAt": "2026-11-07T20:31:23+02:00",
      "note": "полный автомат — самобрифинг"
    },
    {
      "id": "spec",
      "status": "done",
      "startedAt": "2026-11-07T20:35:50+02:00",
      "finishedAt": "2026-11-07T20:44:41+02:00"
    },
    {
      "id": "plan",
      "status": "active",
      "startedAt": "2026-11-07T20:44:41+02:00"
    },
    {
      "id": "build",
      "status": "pending"
    },
    {
      "id": "review",
      "status": "pending"
    },
    {
      "id": "final",
      "status": "pending"
    }
  ],
  "requirements": {
    "total": 18,
    "done": 0,
    "inTicket": 18,
    "inSpec": 0,
    "placeholder": 0,
    "deferred": 0,
    "dropped": 0
  },
  "tickets": [
    {
      "id": "01",
      "title": "Каркас: живой остров на экране",
      "requirements": [
        "R01",
        "R02",
        "R03",
        "R09",
        "R10",
        "R11",
        "R12",
        "R14i",
        "R16i",
        "R18i"
      ],
      "blockedBy": [],
      "wave": 1,
      "zone": [
        "DynamicIsland.sln",
        "src/DynamicIsland/",
        "Core/Island",
        "Core/Settings",
        "Platform/",
        "UI/",
        "Demo/",
        "tests/DynamicIsland.Tests/",
        "tools/shot.ps1"
      ],
      "review": "да — фундамент",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "02",
      "title": "Музыка: что играет и переключение песен",
      "requirements": [
        "R07",
        "R07.1",
        "R07.2",
        "R07.3",
        "R07.4",
        "R07.5",
        "R07.6",
        "R03",
        "A01"
      ],
      "blockedBy": [
        "01"
      ],
      "wave": 2,
      "zone": [
        "src/DynamicIsland/Features/Media/",
        "src/DynamicIsland/Features/Volume/",
        "src/DynamicIsland/Platform/MediaService.cs",
        "src/DynamicIsland/Platform/AudioService.cs",
        "src/DynamicIsland/Core/Media/",
        "tests/DynamicIsland.Tests/Media/"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "03",
      "title": "Агенты: Claude Code в острове",
      "requirements": [
        "R04",
        "R05",
        "R05.1",
        "R05.2",
        "R05.3",
        "R05.4",
        "R05.5",
        "R05.6",
        "R05.7",
        "A10"
      ],
      "blockedBy": [
        "01"
      ],
      "wave": 2,
      "zone": [
        "src/DynamicIsland/Core/Agents/",
        "src/DynamicIsland/Core/Hooks/",
        "src/DynamicIsland/Platform/HookServer.cs",
        "src/DynamicIsland/Features/Agents/",
        "tests/DynamicIsland.Tests/Agents/"
      ],
      "review": "да — правит чужой конфиг пользователя (`~/.claude/settings.json`) и решает разрешения агента",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "04",
      "title": "Агенты: Codex в острове",
      "requirements": [
        "R06",
        "R06.1",
        "R06.2"
      ],
      "blockedBy": [
        "03"
      ],
      "wave": 3,
      "zone": [
        "src/DynamicIsland/Core/Agents/Codex*",
        "src/DynamicIsland/Platform/CodexRolloutWatcher.cs",
        "src/DynamicIsland/Features/Agents/Codex*",
        "tests/DynamicIsland.Tests/Agents/Codex*"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "05",
      "title": "Спросить ИИ прямо из острова",
      "requirements": [
        "R04",
        "R04.1",
        "R04.2",
        "R04.3",
        "R04.4",
        "R04.5",
        "A07"
      ],
      "blockedBy": [
        "01"
      ],
      "wave": 2,
      "zone": [
        "src/DynamicIsland/Core/Chat/",
        "src/DynamicIsland/Platform/ChatRunner.cs",
        "src/DynamicIsland/Platform/CliLocator.cs",
        "src/DynamicIsland/Platform/HotkeyService.cs",
        "src/DynamicIsland/Features/Chat/",
        "tests/DynamicIsland.Tests/Chat/"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "06",
      "title": "Вишки: таймер, полка, батарея, раскладка, микрофон и камера",
      "requirements": [
        "R08",
        "R08.1",
        "A02",
        "A03",
        "A04",
        "A05",
        "A06"
      ],
      "blockedBy": [
        "01"
      ],
      "wave": 2,
      "zone": [
        "src/DynamicIsland/Features/Timer/",
        "Features/Shelf/",
        "Features/Battery/",
        "Features/Keyboard/",
        "Features/Privacy/",
        "src/DynamicIsland/Core/Timer/",
        "Core/Shelf/",
        "src/DynamicIsland/Platform/PowerService.cs",
        "KeyboardService.cs",
        "PrivacyService.cs",
        "tests/DynamicIsland.Tests/Extras/"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "07",
      "title": "Трей, настройки в стиле Apple, автозапуск, первый запуск",
      "requirements": [
        "R13",
        "R15i",
        "R15i.1",
        "R15i.2",
        "R01.1",
        "R14i.1",
        "R18i",
        "R05",
        "R05.5",
        "R06.1",
        "R08.1",
        "A09"
      ],
      "blockedBy": [
        "03",
        "04",
        "05"
      ],
      "wave": 4,
      "zone": [
        "src/DynamicIsland/UI/Settings/",
        "src/DynamicIsland/Platform/TrayIcon.cs",
        "src/DynamicIsland/Platform/AutostartService.cs",
        "src/DynamicIsland/Features/Onboarding/",
        "src/DynamicIsland/App.xaml.cs",
        "tests/DynamicIsland.Tests/Shell/"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "08",
      "title": "Установка одной командой, README и финальная шлифовка",
      "requirements": [
        "R17i",
        "R16i",
        "R16i.1",
        "R03",
        "R03.1",
        "R11",
        "A08",
        "R12"
      ],
      "blockedBy": [
        "02",
        "03",
        "04",
        "05",
        "06",
        "07"
      ],
      "wave": 5,
      "zone": [
        "install.ps1",
        "uninstall.ps1",
        "README.md",
        "src/DynamicIsland/UI/",
        "Features/*/",
        "Demo/"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    }
  ],
  "tests": null,
  "debt": {
    "placeholders": [],
    "assumptions": [
      "Форма — вырез MacBook: остров приклеен к верхней кромке экрана",
      "ИИ = активность агентов Claude Code/Codex + быстрый чат через их CLI, без API-ключей",
      "Claude Code подключается хуками в ~/.claude/settings.json по кнопке «Подключить»",
      "Codex — по хукам или файлам сессий; чужой notify не трогаем",
      "Стек — .NET 8 WPF, не Electron (легче, прямой медиа-API)",
      "Лимиты фона: ~0% CPU в простое, < 150 МБ памяти",
      "Вишки: громкость, батарея, таймер, полка файлов, микрофон/камера, раскладка",
      "Интерфейс на русском"
    ],
    "emptyEnv": []
  },
  "additions": [],
  "coverage": {
    "found": 2,
    "fixed": 1,
    "deferred": 0,
    "items": [
      "R04 — «с ии» понято как чат с Claude/Codex + живая активность агентов; отдельных ИИ-функций внутри острова нет (ASSUMPTION)"
    ]
  },
  "concerns": [],
  "blind": null,
  "beats": [
    "2026-11-07T20:29:56+02:00",
    "2026-11-07T20:30:13+02:00",
    "2026-11-07T20:30:44+02:00",
    "2026-11-07T20:30:46+02:00",
    "2026-11-07T20:31:23+02:00",
    "2026-11-07T20:35:28+02:00",
    "2026-11-07T20:35:50+02:00",
    "2026-11-07T20:44:40+02:00",
    "2026-11-07T20:44:41+02:00",
    "2026-11-07T20:48:07+02:00",
    "2026-11-07T20:48:10+02:00",
    "2026-11-07T20:48:13+02:00"
  ],
  "rev": 13,
  "waiting": null,
  "waits": [],
  "log": [
    {
      "t": "2026-11-07T20:29:56+02:00",
      "k": "init"
    },
    {
      "t": "2026-11-07T20:30:13+02:00",
      "k": "stage",
      "id": "manifest",
      "act": "start"
    },
    {
      "t": "2026-11-07T20:30:46+02:00",
      "k": "stage",
      "id": "briefing",
      "act": "start"
    },
    {
      "t": "2026-11-07T20:31:23+02:00",
      "k": "stage",
      "id": "briefing",
      "act": "skip",
      "note": "полный автомат — самобрифинг"
    },
    {
      "t": "2026-11-07T20:35:28+02:00",
      "k": "add",
      "key": "debt.assumptions",
      "n": 8
    },
    {
      "t": "2026-11-07T20:35:50+02:00",
      "k": "gate",
      "g": "G1",
      "ok": false,
      "open": 18,
      "total": 18
    },
    {
      "t": "2026-11-07T20:35:50+02:00",
      "k": "stage",
      "id": "spec",
      "act": "start"
    },
    {
      "t": "2026-11-07T20:44:40+02:00",
      "k": "gate",
      "g": "G2",
      "ok": false,
      "found": 2,
      "fixed": 1,
      "deferred": 0
    },
    {
      "t": "2026-11-07T20:44:41+02:00",
      "k": "stage",
      "id": "plan",
      "act": "start"
    },
    {
      "t": "2026-11-07T20:48:07+02:00",
      "k": "tier",
      "v": "T3"
    },
    {
      "t": "2026-11-07T20:48:10+02:00",
      "k": "tickets",
      "n": 8
    },
    {
      "t": "2026-11-07T20:48:13+02:00",
      "k": "gate",
      "g": "G3",
      "ok": true,
      "problems": 0
    }
  ],
  "reqList": [
    {
      "id": "R01",
      "text": "«сделать динамик айленд»",
      "status": "in-ticket"
    },
    {
      "id": "R02",
      "text": "«как на макбуках»",
      "status": "in-ticket"
    },
    {
      "id": "R03",
      "text": "«живой»",
      "status": "in-ticket"
    },
    {
      "id": "R04",
      "text": "«с ии»",
      "status": "in-ticket"
    },
    {
      "id": "R05",
      "text": "«он может будет подключатся к СLi Сlade code»",
      "status": "in-ticket"
    },
    {
      "id": "R06",
      "text": "«или Сodex»",
      "status": "in-ticket"
    },
    {
      "id": "R07",
      "text": "«переключение песен»",
      "status": "in-ticket"
    },
    {
      "id": "R08",
      "text": "«и много других вишек»",
      "status": "in-ticket"
    },
    {
      "id": "R09",
      "text": "«Все анимации … можешь проудмать»",
      "status": "in-ticket"
    },
    {
      "id": "R10",
      "text": "«и дизайн можешь проудмать»",
      "status": "in-ticket"
    },
    {
      "id": "R11",
      "text": "«главное чтобыло в стиле эпл»",
      "status": "in-ticket"
    },
    {
      "id": "R12",
      "text": "«Оно будет работать на винде»",
      "status": "in-ticket"
    },
    {
      "id": "R13",
      "text": "«и сразу при открытие винды»",
      "status": "in-ticket"
    },
    {
      "id": "R14i",
      "text": "(подразумевается) остров всегда поверх окон, но не мешает работать: не крадёт фокус, не перехватывает клики вне себя",
      "status": "in-ticket"
    },
    {
      "id": "R15i",
      "text": "(подразумевается) остров можно выключить, перезапустить и настроить (иконка в трее)",
      "status": "in-ticket"
    },
    {
      "id": "R16i",
      "text": "(подразумевается) работает постоянно в фоне — значит лёгкий по памяти и процессору",
      "status": "in-ticket"
    },
    {
      "id": "R17i",
      "text": "(подразумевается) пользователь должен получить работающую программу: собрать/установить и включить автозапуск одной командой",
      "status": "in-ticket"
    },
    {
      "id": "R18i",
      "text": "(подразумевается) корректен на разных мониторах, масштабах (DPI) и в полноэкранных приложениях",
      "status": "in-ticket"
    }
  ],
  "gates": {
    "G1": {
      "ok": false,
      "at": "2026-11-07T20:35:50+02:00",
      "open": 18,
      "total": 18
    },
    "G2": {
      "ok": false,
      "at": "2026-11-07T20:44:40+02:00",
      "found": 2,
      "fixed": 1,
      "deferred": 0
    },
    "G3": {
      "ok": true,
      "at": "2026-11-07T20:48:13+02:00",
      "problems": 0
    }
  },
  "result": null
}
