window.STATE =
{
  "version": 2,
  "slug": "floating-island",
  "dir": "2026-12-02-floating-island--wip",
  "title": "Остров отделён от края экрана",
  "mode": "full",
  "depth": "normal",
  "tier": "T0",
  "briefFile": "2026-12-02-brief.md",
  "memoryFile": "AGENTS.md",
  "memoryOwner": "autopilot",
  "skillDir": "C:/Users/ganba/.claude/skills/autopilot",
  "baseCommit": null,
  "startedAt": "2026-12-02T23:50:52+02:00",
  "updatedAt": "2026-12-02T23:55:54+02:00",
  "finishedAt": null,
  "stages": [
    {
      "id": "preflight",
      "status": "done",
      "startedAt": "2026-12-02T23:50:52+02:00",
      "finishedAt": "2026-12-02T23:51:29+02:00"
    },
    {
      "id": "manifest",
      "status": "done",
      "startedAt": "2026-12-02T23:51:29+02:00",
      "finishedAt": "2026-12-02T23:51:52+02:00"
    },
    {
      "id": "briefing",
      "status": "skipped",
      "startedAt": "2026-12-02T23:51:42+02:00",
      "finishedAt": "2026-12-02T23:51:42+02:00",
      "note": "полный автомат — самобрифинг"
    },
    {
      "id": "spec",
      "status": "done",
      "startedAt": "2026-12-02T23:51:52+02:00",
      "finishedAt": "2026-12-02T23:55:09+02:00"
    },
    {
      "id": "plan",
      "status": "active",
      "startedAt": "2026-12-02T23:55:09+02:00"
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
    "total": 3,
    "done": 0,
    "inTicket": 3,
    "inSpec": 0,
    "placeholder": 0,
    "deferred": 0,
    "dropped": 0
  },
  "tickets": [
    {
      "id": "01",
      "title": "Остров-капсула под краем экрана",
      "requirements": [
        "R01",
        "R02i",
        "R03i"
      ],
      "blockedBy": [],
      "wave": 1,
      "zone": [
        "src/DynamicIsland/Core/Island/",
        "src/DynamicIsland/UI/",
        "src/DynamicIsland/Platform/ForegroundWatcher.cs",
        "src/DynamicIsland/Features/",
        "tests/DynamicIsland.Tests/",
        "CONTEXT.md",
        "README.md"
      ],
      "review": "нет",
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
      "Зазор над островом 8 DIP",
      "Полоска над вкладками браузера остаётся",
      "Переключателя «вырез / островок» нет"
    ],
    "emptyEnv": []
  },
  "additions": [],
  "coverage": {
    "found": 0,
    "fixed": 0,
    "deferred": 0,
    "items": []
  },
  "concerns": [],
  "blind": null,
  "beats": [
    "2026-12-02T23:50:52+02:00",
    "2026-12-02T23:51:01+02:00",
    "2026-12-02T23:51:26+02:00",
    "2026-12-02T23:51:29+02:00",
    "2026-12-02T23:51:42+02:00",
    "2026-12-02T23:51:52+02:00",
    "2026-12-02T23:54:29+02:00",
    "2026-12-02T23:55:09+02:00",
    "2026-12-02T23:55:25+02:00",
    "2026-12-02T23:55:46+02:00",
    "2026-12-02T23:55:50+02:00",
    "2026-12-02T23:55:54+02:00"
  ],
  "rev": 13,
  "waiting": null,
  "waits": [],
  "log": [
    {
      "t": "2026-12-02T23:50:52+02:00",
      "k": "init"
    },
    {
      "t": "2026-12-02T23:51:29+02:00",
      "k": "stage",
      "id": "manifest",
      "act": "start"
    },
    {
      "t": "2026-12-02T23:51:42+02:00",
      "k": "stage",
      "id": "briefing",
      "act": "skip",
      "note": "полный автомат — самобрифинг"
    },
    {
      "t": "2026-12-02T23:51:52+02:00",
      "k": "gate",
      "g": "G1",
      "ok": false,
      "open": 3,
      "total": 3
    },
    {
      "t": "2026-12-02T23:51:52+02:00",
      "k": "stage",
      "id": "spec",
      "act": "start"
    },
    {
      "t": "2026-12-02T23:54:29+02:00",
      "k": "add",
      "key": "debt.assumptions",
      "n": 3
    },
    {
      "t": "2026-12-02T23:55:09+02:00",
      "k": "stage",
      "id": "plan",
      "act": "start"
    },
    {
      "t": "2026-12-02T23:55:25+02:00",
      "k": "tier",
      "v": "T0"
    },
    {
      "t": "2026-12-02T23:55:46+02:00",
      "k": "gate",
      "g": "G2",
      "ok": true,
      "found": 0,
      "fixed": 0,
      "deferred": 0
    },
    {
      "t": "2026-12-02T23:55:50+02:00",
      "k": "tickets",
      "n": 1
    },
    {
      "t": "2026-12-02T23:55:54+02:00",
      "k": "gate",
      "g": "G3",
      "ok": true,
      "problems": 0
    }
  ],
  "reqList": [
    {
      "id": "R01",
      "text": "«сделать динаймик айленд островком» — остров отделён от верхнего края экрана, висит под ним отдельной фигурой",
      "status": "in-ticket"
    },
    {
      "id": "R02i",
      "text": "(подразумевается) «островком» — со всех сторон скруглённая капсула, без «плеч», вросших в край",
      "status": "in-ticket"
    },
    {
      "id": "R03i",
      "text": "(подразумевается) всё, что остров умеет сейчас (наведение, раскрытие, всплытия, полоска над вкладками, скрытие в играх), продолжает работать в новом виде",
      "status": "in-ticket"
    }
  ],
  "gates": {
    "G1": {
      "ok": false,
      "at": "2026-12-02T23:51:52+02:00",
      "open": 3,
      "total": 3
    },
    "G2": {
      "ok": true,
      "at": "2026-12-02T23:55:46+02:00",
      "found": 0,
      "fixed": 0,
      "deferred": 0
    },
    "G3": {
      "ok": true,
      "at": "2026-12-02T23:55:54+02:00",
      "problems": 0
    }
  },
  "result": null
}
