//! `<logs>\island.log` as the C# `Log`: `yyyy-MM-dd HH:mm:ss.fff zzz LEVEL message`, rolls at 1 MB, keeps 3 files,
//! thread-safe, never fails. A panic anywhere is written here too.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Time::SystemTimeToFileTime;

const MAX_BYTES: u64 = 1024 * 1024;
const KEEP: usize = 3;

static PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn init(logs_dir: &Path) {
    if fs::create_dir_all(logs_dir).is_ok() {
        *PATH.lock().unwrap_or_else(|e| e.into_inner()) = Some(logs_dir.join("island.log"));
    }
}

pub fn path() -> Option<PathBuf> {
    PATH.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}

/// Local time and its UTC offset in minutes.
pub fn local_now() -> (SYSTEMTIME, i64) {
    unsafe {
        let (local, utc) = (GetLocalTime(), GetSystemTime());
        let ticks = |t: &SYSTEMTIME| {
            let mut f = Default::default();
            _ = SystemTimeToFileTime(t, &mut f);
            ((f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64) / 10_000
        };
        (local, ((ticks(&local) - ticks(&utc)) as f64 / 60_000.0).round() as i64)
    }
}

/// `yyyyMMdd-HHmmss` in local time (names of moved-aside files).
pub fn stamp() -> String {
    let (t, _) = local_now();
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

fn write(level: &str, message: &str) {
    let (t, offset) = local_now();
    let sign = if offset < 0 { '-' } else { '+' };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {sign}{:02}:{:02} {level} {message}\r\n",
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond,
        t.wMilliseconds,
        offset.abs() / 60,
        offset.abs() % 60
    );
    let guard = PATH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = guard.as_ref() {
        append(p, &line);
    }
}

/// Appends one line, rolling `island.log → island.1.log → island.2.log` first when the file passed 1 MB.
pub fn append(path: &Path, line: &str) {
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        for i in (1..KEEP).rev() {
            let src = if i == 1 { path.to_path_buf() } else { numbered(path, i - 1) };
            let dst = numbered(path, i);
            _ = fs::remove_file(&dst);
            _ = fs::rename(&src, &dst);
        }
    }
    // disk full or locked: the line is dropped
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        _ = f.write_all(line.as_bytes());
    }
}

fn numbered(path: &Path, i: usize) -> PathBuf {
    path.with_extension(format!("{i}.log"))
}

/// Panics go to the log as well as to the default hook (stderr in debug).
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        error(format!("panic: {info}"));
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_at_one_megabyte_and_keeps_three_files() {
        let d = std::env::temp_dir().join(format!("di-log-{}", std::process::id()));
        _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let log = d.join("island.log");
        append(&log, "first\r\n");
        assert_eq!(fs::read_to_string(&log).unwrap(), "first\r\n");
        for generation in ["a", "b", "c"] {
            fs::write(&log, generation.repeat(MAX_BYTES as usize + 1)).unwrap();
            append(&log, "next\r\n");
            assert_eq!(fs::read_to_string(&log).unwrap(), "next\r\n");
        }
        assert!(fs::read_to_string(d.join("island.1.log")).unwrap().starts_with('c'));
        assert!(fs::read_to_string(d.join("island.2.log")).unwrap().starts_with('b'));
        let mut names: Vec<String> = fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["island.1.log", "island.2.log", "island.log"]);
    }
}
