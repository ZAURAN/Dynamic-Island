//! The app: start-up order, the UI-thread state (`App`), what the shell and the settings window call.

pub mod args;
pub mod instance;
pub mod log;
pub mod paths;
pub mod settings;
pub mod ui_thread;

use crate::features::{self, Feature, FeatureCtx, Registry};
use crate::ui::window::Island;
use crate::{settings_ui, shell};
use args::AppArgs;
use paths::AppPaths;
use settings::SettingsStore;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use ui_thread::{Job, Poster, WM_JOBS};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MessageBoxW, PostQuitMessage, TranslateMessage, MB_ICONERROR, MB_OK, MSG};

/// Everything the UI thread owns. Reach it from a window procedure with `with_app`, from other threads with `Poster`.
pub struct App {
    pub ctx: FeatureCtx,
    pub features: Registry,
    pub island: Island,
    /// Filled by `shell::tray::Tray::install` (task 08).
    pub tray: Option<shell::tray::Tray>,
    /// The open settings window, if any (task 09).
    pub settings_window: Option<settings_ui::SettingsWindow>,
    jobs: Receiver<Job>,
    hidden_by_user: bool,
    _instance: Option<instance::Guard>,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

/// Runs `f` with the app; None when there is none yet or it is busy (a modal loop inside an earlier call).
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    /// Tray «Настройки», a second launch, `--settings`.
    pub fn open_settings(&mut self) {
        settings_ui::open_or_focus(self);
    }

    pub fn is_hidden_by_user(&self) -> bool {
        self.hidden_by_user
    }

    /// Tray «Скрыть остров / Показать остров».
    pub fn toggle_hidden(&mut self) {
        self.hidden_by_user = !self.hidden_by_user;
        self.island.set_hidden_by_user(self.hidden_by_user);
        self.after_event();
    }

    /// Tray «Перезапустить»: a new process waits for this one, then starts; if it cannot be launched the island keeps running.
    pub fn restart(&mut self) {
        if shell::restart::spawn() {
            self.quit();
        }
    }

    /// Tray «Выход».
    pub fn quit(&mut self) {
        unsafe { PostQuitMessage(0) };
    }

    /// Calls `f` with the feature of type `T`, then lets the island catch up.
    pub fn with_feature<T: Feature>(&mut self, f: impl FnOnce(&mut T, &FeatureCtx)) {
        if let Some(feature) = self.features.find::<T>() {
            features::guard("posted job", || f(feature, &self.ctx));
        }
        self.after_event();
    }

    /// Files dropped on the island: the first feature that takes them wins.
    pub fn drop_files(&mut self, paths: &[PathBuf]) -> bool {
        let taken = self.features.drop_files(paths);
        self.after_event();
        taken
    }

    /// A file drag entered the island window (OLE): true if a feature takes it.
    pub fn drag_enter(&mut self) -> bool {
        let taken = self.island.drag_enter(&mut self.features);
        self.after_event();
        taken
    }

    /// The file drag left (`files` empty) or dropped on the island: true if the feature took the files.
    pub fn drag_end(&mut self, files: &[PathBuf]) -> bool {
        let taken = self.island.drag_end(&mut self.features, files);
        self.after_event();
        taken
    }

    fn drain_jobs(&mut self) {
        while let Ok(job) = self.jobs.try_recv() {
            features::guard("job", || job(self));
        }
        self.after_event();
    }

    /// After anything that may have changed settings, presence or peeks.
    pub fn after_event(&mut self) {
        if self.ctx.take_settings_changed() {
            let s = self.ctx.settings();
            self.features.sync(&self.ctx);
            self.island.apply_settings(&s);
            shell::autostart::apply(&self.ctx);
        }
        self.island.sync(&mut self.features, &self.ctx);
    }

    /// The island window procedure's entry; None = not handled.
    pub fn dispatch(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if msg == WM_JOBS {
            self.drain_jobs();
            return Some(LRESULT(0));
        }
        let handled = self.island.handle(msg, w, l, &mut self.features, &self.ctx);
        if handled.is_some() {
            self.after_event();
        }
        handled
    }
}

fn demo_data_dir() -> PathBuf {
    std::env::temp_dir().join(format!("DynamicIsland-demo-{}", std::process::id()))
}

/// The whole life of the process after argument parsing; returns the exit code.
pub fn run(args: AppArgs) -> i32 {
    if let Some(pid) = args.wait_pid {
        shell::restart::wait_for(pid);
    }
    let data_dir = args.data_dir.clone().or_else(|| args.demo.as_ref().map(|_| demo_data_dir()));
    let paths = AppPaths::new(data_dir.as_deref(), args.claude_settings.as_deref(), args.codex_home.as_deref());
    if let Err(e) = paths.ensure_created() {
        let text = windows::core::HSTRING::from(format!("{}: {e}", paths.data_dir.display()));
        unsafe { MessageBoxW(None, &text, windows::core::w!("Dynamic Island"), MB_OK | MB_ICONERROR) };
        return 1;
    }
    log::init(&paths.logs_dir);
    log::install_panic_hook();
    log::info(format!("start pid={} args=[{}] data={}", std::process::id(), std::env::args().skip(1).collect::<Vec<_>>().join(" "), paths.data_dir.display()));
    if !args.unknown.is_empty() {
        log::warn(format!("unknown arguments ignored: {}", args.unknown.join(" ")));
    }
    let store = SettingsStore::new(paths.settings_file.clone());

    if args.disconnect_all {
        // features uninstall what they installed; nothing starts, no window
        let (poster, _jobs) = Poster::channel();
        let ctx = FeatureCtx::new(paths, args, store.load(), store, poster);
        Registry::new(&ctx).handle_command_line(&ctx);
        log::info("--disconnect-all done");
        return 0;
    }

    let sandbox = paths.sandboxed.then_some(paths.data_dir.as_path());
    let Some(guard) = instance::acquire(&instance::mutex_name(sandbox)) else {
        log::info("another instance owns the mutex — exiting");
        if !paths.sandboxed {
            let s = store.load();
            if !instance::notify_first(args.port.unwrap_or(s.port()), &s.hook_token) {
                log::warn("show-settings request to the first instance failed");
            }
        }
        return 0;
    };

    let mut settings = store.load();
    if let Some(scene) = &args.demo {
        crate::demo::prepare_settings(scene, &mut settings);
    }
    let (poster, jobs) = Poster::channel();
    let demo = args.demo.clone();
    let open_settings = args.open_settings;
    let ctx = FeatureCtx::new(paths, args, settings, store, poster.clone());
    let mut registry = Registry::new(&ctx);
    registry.handle_command_line(&ctx);

    let island = match Island::create(&ctx) {
        Ok(island) => island,
        Err(e) => {
            log::error(format!("startup failed — exiting: {e}"));
            return 1;
        }
    };
    poster.set_target(island.hwnd());
    if demo.is_none() {
        features::agents::start_server(&ctx);
    }
    let app = App { ctx: ctx.clone(), features: registry, island, tray: None, settings_window: None, jobs, hidden_by_user: false, _instance: Some(guard) };
    APP.with(|a| *a.borrow_mut() = Some(app));

    with_app(|app| {
        let s = app.ctx.settings();
        app.island.apply_settings(&s);
        match &demo {
            Some(scene) => crate::demo::feed(&mut app.features, &app.ctx, scene),
            None => {
                app.features.sync(&app.ctx);
                shell::firstrun::run(app);
                shell::autostart::apply(&app.ctx);
                app.tray = shell::tray::Tray::install(app);
            }
        }
        if open_settings {
            app.open_settings();
        }
        app.after_event();
    });

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    with_app(|app| app.features.stop_all(&app.ctx));
    log::info("exit code=0");
    APP.with(|a| a.borrow_mut().take());
    0
}
