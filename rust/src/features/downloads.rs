//! Загрузки: «Загрузка завершена · имя» for 4 s when a finished file lands in the Downloads folder
//! (C# `DownloadsFeature`, `DownloadNames`). Watches with `ReadDirectoryChangesW` on its own thread while started.

use super::battery::{draw_hud, show_hud, Hud, BLUE};
use super::{Feature, FeatureCtx, Kind, PeekPayload};
use crate::app::log;
use crate::app::ui_thread::Poster;
use crate::platform::registry::{read_string, HKCU};
use crate::ui::render::{Draw, Rect};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_RENAMED_NEW_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const PEEK_KEY: &str = "download";
const ICON: &str = "\u{E896}";

/// A finished file, not a browser's partial download or a hidden/system file.
pub fn is_finished(name: &str) -> bool {
    const PARTIAL: [&str; 6] = [".crdownload", ".part", ".partial", ".download", ".tmp", ".opdownload"];
    let lower = name.to_lowercase();
    !name.trim().is_empty() && !name.starts_with('.') && !name.starts_with("~$") && lower != "desktop.ini" && !PARTIAL.iter().any(|e| lower.ends_with(e))
}

/// The user's real Downloads folder (it can be moved), else `%USERPROFILE%\Downloads`.
pub fn downloads_dir() -> PathBuf {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
    // REG_EXPAND_SZ: RegGetValueW expands %USERPROFILE% itself
    match read_string(HKCU, key, "{374DE290-123F-4565-9164-39C4925E467B}") {
        Some(raw) if !raw.trim().is_empty() => PathBuf::from(raw),
        _ => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Downloads"),
    }
}

fn done(name: &str) -> Hud {
    Hud { glyph: ICON, accent: BLUE, title: "Загрузка завершена".into(), subtitle: Some(name.into()) }
}

/// The watching thread; stops and joins on drop.
struct Watcher {
    stop: isize,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    fn start(dir: &Path, poster: Poster) -> Option<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        let handle = unsafe { CreateFileW(&HSTRING::from(dir.as_os_str()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, flags, None) }.ok()?;
        let Ok(stop) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
            unsafe { _ = CloseHandle(handle) };
            return None;
        };
        let (dir_h, stop_h) = (handle.0 as isize, stop.0 as isize);
        let thread = std::thread::Builder::new().name("downloads".into()).spawn(move || watch(HANDLE(dir_h as _), HANDLE(stop_h as _), poster)).ok();
        Some(Self { stop: stop_h, thread })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let stop = HANDLE(self.stop as _);
        unsafe { _ = SetEvent(stop) };
        if let Some(t) = self.thread.take() {
            _ = t.join();
        }
        unsafe { _ = CloseHandle(stop) };
    }
}

/// Reads change batches until `stop` is set; owns and closes `dir`.
fn watch(dir: HANDLE, stop: HANDLE, poster: Poster) {
    let Ok(io) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        unsafe { _ = CloseHandle(dir) };
        return;
    };
    // DWORD-aligned, as FILE_NOTIFY_INFORMATION needs
    let mut buf = vec![0u32; 16 * 1024];
    loop {
        let mut ov = OVERLAPPED { hEvent: io, ..Default::default() };
        let size = (buf.len() * 4) as u32;
        if let Err(e) = unsafe { ReadDirectoryChangesW(dir, buf.as_mut_ptr() as _, size, false, FILE_NOTIFY_CHANGE_FILE_NAME, None, Some(&mut ov), None) } {
            log::warn(format!("downloads watcher: {e}"));
            break;
        }
        let mut got = 0u32;
        if unsafe { WaitForMultipleObjects(&[io, stop], false, INFINITE) } != WAIT_OBJECT_0 {
            // stop: cancel the read and wait until the system lets go of `buf` and `ov`
            unsafe {
                _ = CancelIoEx(dir, Some(&ov));
                _ = GetOverlappedResult(dir, &ov, &mut got, true);
            }
            break;
        }
        if unsafe { GetOverlappedResult(dir, &ov, &mut got, false) }.is_err() || got == 0 {
            continue; // overflow: the batch is lost, keep watching
        }
        for name in finished_names(&buf) {
            poster.post_feature::<DownloadsFeature>(move |f, _| f.on_file(&name));
        }
    }
    unsafe {
        _ = CloseHandle(io);
        _ = CloseHandle(dir);
    }
}

/// Created or renamed-to names in a `FILE_NOTIFY_INFORMATION` chain that are finished files
/// (browsers rename .crdownload/.part to the final name).
fn finished_names(buf: &[u32]) -> Vec<String> {
    let mut names = Vec::new();
    let mut i = 0usize;
    while i + 3 <= buf.len() {
        let (next, action, len) = (buf[i] as usize, buf[i + 1], buf[i + 2] as usize);
        let chars = (len / 2).min((buf.len() - i - 3) * 2);
        let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(buf.as_ptr().add(i + 3) as *const u16, chars) });
        if (action == FILE_ACTION_ADDED.0 || action == FILE_ACTION_RENAMED_NEW_NAME.0) && is_finished(&name) {
            names.push(name);
        }
        if next == 0 {
            break;
        }
        i += next / 4;
    }
    names
}

pub struct DownloadsFeature {
    ctx: FeatureCtx,
    watcher: Option<Watcher>,
}

impl DownloadsFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), watcher: None }
    }

    fn on_file(&mut self, name: &str) {
        if self.watcher.is_some() {
            show_hud(&self.ctx, Kind::Downloads, PEEK_KEY, Duration::from_secs(4), false, 50, done(name));
        }
    }
}

impl Feature for DownloadsFeature {
    fn kind(&self) -> Kind {
        Kind::Downloads
    }

    fn title(&self) -> &'static str {
        "Загрузки"
    }

    fn glyph(&self) -> &'static str {
        ICON
    }

    fn compact_width(&self) -> f64 {
        300.0
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        draw_hud(d, r, payload);
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(ICON, 15.0, r, BLUE);
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        let dir = downloads_dir();
        if dir.is_dir() {
            self.watcher = Watcher::start(&dir, ctx.poster());
        }
    }

    fn stop(&mut self, ctx: &FeatureCtx) {
        self.watcher = None;
        ctx.hub().dismiss_peek(PEEK_KEY);
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if scenario == "download" {
            show_hud(ctx, Kind::Downloads, PEEK_KEY, Duration::ZERO, true, 50, done("Отчёт за ноябрь.pdf"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_files_count() {
        let cases = [
            ("report.pdf", true),
            ("setup.exe", true),
            ("Unconfirmed 123456.crdownload", false),
            ("video.mp4.part", false),
            ("archive.zip.PART", false),
            ("file.tmp", false),
            ("desktop.ini", false),
            (".hidden", false),
            ("~$doc.docx", false),
            ("", false),
        ];
        for (name, finished) in cases {
            assert_eq!(is_finished(name), finished, "{name:?}");
        }
    }

    #[test]
    fn the_watcher_reports_finished_files_only_and_stops() {
        let dir = std::env::temp_dir().join(format!("di-downloads-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (poster, rx) = Poster::channel();
        let watcher = Watcher::start(&dir, poster).expect("watching");
        std::fs::write(dir.join("movie.mp4.crdownload"), b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err(), "a partial download is not news");
        std::fs::rename(dir.join("movie.mp4.crdownload"), dir.join("movie.mp4")).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "the renamed final file is");
        drop(watcher);
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_downloads_folder_is_an_expanded_absolute_path() {
        let dir = downloads_dir();
        assert!(dir.is_absolute() && !dir.to_string_lossy().contains('%'), "{dir:?}");
    }
}
