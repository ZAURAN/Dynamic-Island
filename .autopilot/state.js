window.STATE =
{
  "version": 2,
  "slug": "rust-port",
  "dir": "2026-12-08-rust-port--wip",
  "title": "Dynamic Island на Rust",
  "mode": "full",
  "depth": "deep",
  "tier": "T3",
  "briefFile": "2026-12-08-brief.md",
  "memoryFile": "AGENTS.md",
  "memoryOwner": "autopilot",
  "skillDir": "C:/Users/ganba/.claude/skills/autopilot",
  "baseCommit": null,
  "startedAt": "2026-12-08T03:22:28+02:00",
  "updatedAt": "2026-12-08T03:32:08+02:00",
  "finishedAt": null,
  "stages": [
    {
      "id": "preflight",
      "status": "done",
      "startedAt": "2026-12-08T03:22:28+02:00",
      "finishedAt": "2026-12-08T03:22:43+02:00"
    },
    {
      "id": "manifest",
      "status": "done",
      "startedAt": "2026-12-08T03:22:43+02:00",
      "finishedAt": "2026-12-08T03:28:21+02:00"
    },
    {
      "id": "briefing",
      "status": "skipped",
      "startedAt": "2026-12-08T03:28:10+02:00",
      "finishedAt": "2026-12-08T03:28:10+02:00",
      "note": "полный автомат — самобрифинг"
    },
    {
      "id": "spec",
      "status": "done",
      "startedAt": "2026-12-08T03:28:21+02:00",
      "finishedAt": "2026-12-08T03:31:42+02:00"
    },
    {
      "id": "plan",
      "status": "active",
      "startedAt": "2026-12-08T03:31:42+02:00"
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
    "total": 14,
    "done": 0,
    "inTicket": 14,
    "inSpec": 0,
    "placeholder": 0,
    "deferred": 0,
    "dropped": 0
  },
  "tickets": [
    {
      "id": "01",
      "title": "Основа: крейт DynamicIsland.exe, настройки, аргументы, лог, один экземпляр, каркас вишек",
      "requirements": [
        "R01",
        "R11i",
        "R14i"
      ],
      "blockedBy": [],
      "wave": 1,
      "zone": [
        "rust/",
        "Cargo.toml",
        "build.rs",
        "src/**",
        ".gitignore",
        "rust/target/"
      ],
      "review": "да — фундамент",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "02",
      "title": "Остров: капсула и всё поведение окна как в C#",
      "requirements": [
        "R02i"
      ],
      "blockedBy": [
        "01"
      ],
      "wave": 2,
      "zone": [
        "rust/src/island/**",
        "rust/src/ui/**",
        "rust/src/platform/foreground.rs",
        "rust/src/platform/monitors.rs",
        "rust/src/app/**",
        "rust/src/demo.rs",
        "rust/src/main.rs"
      ],
      "review": "да — фундамент",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "03",
      "title": "Музыка и HUD громкости",
      "requirements": [
        "R03i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/features/media.rs",
        "rust/src/features/volume.rs",
        "rust/src/media/**"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "04",
      "title": "Агенты Claude Code и Codex, онбординг",
      "requirements": [
        "R04i",
        "R11i",
        "R10i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/features/agents.rs",
        "rust/src/features/onboarding.rs",
        "rust/src/agents/**"
      ],
      "review": "да — совместимость хуков (запись в чужие файлы пользователя)",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "05",
      "title": "Всплытия: батарея, раскладка и Caps Lock, микрофон и камера, загрузки",
      "requirements": [
        "R08i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/features/battery.rs",
        "rust/src/features/keyboard.rs",
        "rust/src/features/privacy.rs",
        "rust/src/features/downloads.rs",
        "rust/src/platform/power.rs",
        "rust/src/platform/registry_watch.rs"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "06",
      "title": "Таймер и полка",
      "requirements": [
        "R06i",
        "R07i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/features/timer.rs",
        "rust/src/features/shelf.rs",
        "rust/src/platform/dragout.rs",
        "rust/src/platform/shellicons.rs"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "07",
      "title": "Чат с Claude/Codex по горячей клавише",
      "requirements": [
        "R05i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/features/chat.rs",
        "rust/src/chat/**",
        "rust/src/platform/hotkey.rs",
        "rust/src/platform/clipboard.rs"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "08",
      "title": "Трей, автозапуск, перезапуск, первый запуск",
      "requirements": [
        "R10i"
      ],
      "blockedBy": [
        "02"
      ],
      "wave": 3,
      "zone": [
        "rust/src/shell/**"
      ],
      "review": "нет",
      "model": "обычная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "09",
      "title": "Окно настроек",
      "requirements": [
        "R09i"
      ],
      "blockedBy": [
        "04",
        "07",
        "08"
      ],
      "wave": 4,
      "zone": [
        "rust/src/settings_ui/**"
      ],
      "review": "нет",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    },
    {
      "id": "10",
      "title": "Демо и тур, установка, удаление, релиз, замер, документы",
      "requirements": [
        "R01",
        "R12i",
        "R13i",
        "R14i"
      ],
      "blockedBy": [
        "03",
        "04",
        "05",
        "06",
        "07",
        "09"
      ],
      "wave": 5,
      "zone": [
        "rust/src/demo.rs",
        "install.ps1",
        "uninstall.ps1",
        "tools/release.ps1",
        "tools/shot.ps1",
        "README.md",
        "docs/architecture.md",
        "docs/adr/"
      ],
      "review": "да — установка пишет в реестр и профиль пользователя",
      "model": "сильная",
      "status": "pending",
      "retries": 0,
      "repairs": 0
    }
  ],
  "tests": null,
  "debt": {
    "placeholders": [],
    "assumptions": [
      "Rust-версия становится продуктом; C#-код остаётся в репозитории и не удаляется",
      "Окно настроек рисуется Direct2D, как остров, без GUI-библиотек",
      "Код Rust лежит в папке rust/ и коммитится; rust/target — в .gitignore",
      "Отправка на GitHub, релиз и установка на компьютер — только после твоего «да»"
    ],
    "emptyEnv": []
  },
  "additions": [],
  "coverage": {
    "found": 1,
    "fixed": 1,
    "deferred": 0,
    "items": []
  },
  "concerns": [],
  "blind": null,
  "beats": [
    "2026-12-08T03:22:28+02:00",
    "2026-12-08T03:22:40+02:00",
    "2026-12-08T03:22:43+02:00",
    "2026-12-08T03:28:10+02:00",
    "2026-12-08T03:28:14+02:00",
    "2026-12-08T03:28:21+02:00",
    "2026-12-08T03:31:42+02:00",
    "2026-12-08T03:31:45+02:00",
    "2026-12-08T03:31:48+02:00",
    "2026-12-08T03:31:51+02:00",
    "2026-12-08T03:32:08+02:00"
  ],
  "rev": 12,
  "waiting": null,
  "waits": [],
  "log": [
    {
      "t": "2026-12-08T03:22:28+02:00",
      "k": "init"
    },
    {
      "t": "2026-12-08T03:22:43+02:00",
      "k": "stage",
      "id": "manifest",
      "act": "start"
    },
    {
      "t": "2026-12-08T03:28:10+02:00",
      "k": "stage",
      "id": "briefing",
      "act": "skip",
      "note": "полный автомат — самобрифинг"
    },
    {
      "t": "2026-12-08T03:28:14+02:00",
      "k": "add",
      "key": "debt.assumptions",
      "n": 4
    },
    {
      "t": "2026-12-08T03:28:21+02:00",
      "k": "gate",
      "g": "G1",
      "ok": true,
      "open": 0,
      "total": 14
    },
    {
      "t": "2026-12-08T03:28:21+02:00",
      "k": "stage",
      "id": "spec",
      "act": "start"
    },
    {
      "t": "2026-12-08T03:31:42+02:00",
      "k": "stage",
      "id": "plan",
      "act": "start"
    },
    {
      "t": "2026-12-08T03:31:45+02:00",
      "k": "tier",
      "v": "T3"
    },
    {
      "t": "2026-12-08T03:31:48+02:00",
      "k": "tickets",
      "n": 10
    },
    {
      "t": "2026-12-08T03:31:51+02:00",
      "k": "gate",
      "g": "G3",
      "ok": true,
      "problems": 0
    },
    {
      "t": "2026-12-08T03:32:08+02:00",
      "k": "gate",
      "g": "G2",
      "ok": true,
      "found": 1,
      "fixed": 1,
      "deferred": 0
    }
  ],
  "reqList": [
    {
      "id": "R01",
      "text": "«мне нужно чтобы ты мне переписало на язык Rust» — вся программа острова работает как Rust-приложение",
      "status": "in-ticket"
    },
    {
      "id": "R02i",
      "text": "(подразумевается) остров на Rust выглядит и ведёт себя как нынешний: капсула под краем, простой/полоска/скрыт, компакт, всплытие, раскрытый, пузырёк, наведение, клик, скрытие в играх, полоска над вкладками, несколько мониторов",
      "status": "in-ticket"
    },
    {
      "id": "R03i",
      "text": "(подразумевается) музыка — всё, что есть в C#: трек, обложка, кнопки, перемотка, чипы, эквалайзер, громкость с колесом и «без звука», HUD громкости",
      "status": "in-ticket"
    },
    {
      "id": "R04i",
      "text": "(подразумевается) ИИ-агенты Claude Code и Codex — сессии, разрешения в острове, подключение/отключение хуков, наблюдатель Codex",
      "status": "in-ticket"
    },
    {
      "id": "R05i",
      "text": "(подразумевается) чат с Claude/Codex по горячей клавише",
      "status": "in-ticket"
    },
    {
      "id": "R06i",
      "text": "(подразумевается) таймер",
      "status": "in-ticket"
    },
    {
      "id": "R07i",
      "text": "(подразумевается) полка файлов с перетаскиванием",
      "status": "in-ticket"
    },
    {
      "id": "R08i",
      "text": "(подразумевается) всплытия: батарея, раскладка и Caps Lock, микрофон и камера с точками, загрузки",
      "status": "in-ticket"
    },
    {
      "id": "R09i",
      "text": "(подразумевается) окно настроек со всеми прежними пунктами",
      "status": "in-ticket"
    },
    {
      "id": "R10i",
      "text": "(подразумевается) значок в трее с меню, автозапуск с Windows, первый запуск и онбординг, перезапуск",
      "status": "in-ticket"
    },
    {
      "id": "R11i",
      "text": "(подразумевается) Rust-версия встаёт на место C#-версии без потерь: те же настройки, токен, хуки Claude/Codex, ключ автозапуска, мьютекс, папки, аргументы командной строки",
      "status": "in-ticket"
    },
    {
      "id": "R12i",
      "text": "(подразумевается) установка, удаление и релиз работают с Rust-версией",
      "status": "in-ticket"
    },
    {
      "id": "R13i",
      "text": "(подразумевается) не тяжелее C#: память < 150 МБ, почти 0 % процессора в покое",
      "status": "in-ticket"
    },
    {
      "id": "R14i",
      "text": "(подразумевается) проверки: логика покрыта Rust-тестами, есть демо-сцены и снимки для визуальной сверки",
      "status": "in-ticket"
    }
  ],
  "gates": {
    "G1": {
      "ok": true,
      "at": "2026-12-08T03:28:21+02:00",
      "open": 0,
      "total": 14
    },
    "G3": {
      "ok": true,
      "at": "2026-12-08T03:31:51+02:00",
      "problems": 0
    },
    "G2": {
      "ok": true,
      "at": "2026-12-08T03:32:08+02:00",
      "found": 1,
      "fixed": 1,
      "deferred": 0
    }
  },
  "result": null
}
