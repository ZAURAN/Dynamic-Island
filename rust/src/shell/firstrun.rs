//! First run of a data folder (C# `FirstRun`): `firstRunDone` set and saved, autostart applied. The onboarding page
//! (`features::onboarding`) starts on its own before this, while `firstRunDone` is still false.
//!
//! Autostart keeps the loaded `autostart` value — `true` by default, so a plain first start turns it on; `false` only
//! when `install.ps1 -NoAutostart` wrote `"autostart": false` before launching (the C# bug: it forced `true`).

use super::autostart;
use crate::app::App;
use crate::features::FeatureCtx;
use std::path::Path;

/// Once per data dir (demo never gets here). True = this was the first run.
pub fn complete(ctx: &FeatureCtx, run_key: Option<&str>, exe: &Path) -> bool {
    if ctx.settings().first_run_done {
        return false;
    }
    ctx.update_settings(|s| s.first_run_done = true);
    autostart::sync(run_key, ctx.settings().autostart, exe);
    true
}

pub fn run(app: &mut App) {
    let exe = std::env::current_exe().unwrap_or_default();
    if complete(&app.ctx, autostart::run_key(app.ctx.paths()), &exe) {
        crate::app::log::info(format!("first run: autostart={}", app.ctx.settings().autostart));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::temp;
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::SettingsStore;
    use crate::app::ui_thread::Poster;
    use crate::shell::autostart::tests::TestKey;

    const EXE: &str = r"C:\x\DynamicIsland.exe";

    fn ctx(dir: &Path) -> (FeatureCtx, SettingsStore) {
        let store = SettingsStore::new(dir.join("settings.json"));
        let paths = AppPaths::new(Some(dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
        let (poster, _jobs) = Poster::channel();
        let ctx = FeatureCtx::new(paths, AppArgs::default(), store.load(), SettingsStore::new(dir.join("settings.json")), poster);
        (ctx, store)
    }

    #[test]
    fn first_run_turns_autostart_on_marks_done_and_saves() {
        let dir = temp("firstrun-1");
        let key = TestKey::new("firstrun-1");
        let (ctx, store) = ctx(&dir);

        assert!(complete(&ctx, Some(&key.0), Path::new(EXE)));

        assert_eq!(autostart::current(&key.0).as_deref(), Some("\"C:\\x\\DynamicIsland.exe\" --autostart"));
        let saved = store.load();
        assert!(saved.first_run_done && saved.autostart);
    }

    #[test]
    fn a_second_start_changes_nothing() {
        let dir = temp("firstrun-2");
        let key = TestKey::new("firstrun-2");
        std::fs::write(dir.join("settings.json"), r#"{"firstRunDone": true, "autostart": false}"#).unwrap();
        let (ctx, _store) = ctx(&dir);

        assert!(!complete(&ctx, Some(&key.0), Path::new(EXE)));

        assert_eq!(autostart::current(&key.0), None);
        assert!(!ctx.settings().autostart);
    }

    #[test]
    fn a_sandboxed_first_run_has_no_run_key_and_still_completes() {
        let dir = temp("firstrun-3");
        let (ctx, store) = ctx(&dir);
        assert!(complete(&ctx, None, Path::new(EXE)));
        assert!(store.load().first_run_done);
    }

    #[test]
    fn install_with_no_autostart_keeps_autostart_off_on_the_first_run() {
        let dir = temp("firstrun-4");
        let key = TestKey::new("firstrun-4");
        std::fs::write(dir.join("settings.json"), r#"{"autostart": false}"#).unwrap(); // what install.ps1 -NoAutostart leaves
        let (ctx, store) = ctx(&dir);

        assert!(complete(&ctx, Some(&key.0), Path::new(EXE)));

        assert_eq!(autostart::current(&key.0), None);
        let saved = store.load();
        assert!(saved.first_run_done && !saved.autostart);
    }
}
