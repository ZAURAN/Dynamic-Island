//! One island per user session (C# `SingleInstance`): a named mutex; a second launch asks the first to open its settings.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

/// `Local\DynamicIsland.Singleton`, or `Local\DynamicIsland.<sha1(lowercase(dataDir without trailing \ /))[..8]>` for a sandbox.
pub fn mutex_name(sandbox_data_dir: Option<&Path>) -> String {
    match sandbox_data_dir {
        None => "Local\\DynamicIsland.Singleton".into(),
        Some(dir) => {
            let key = dir.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
            format!("Local\\DynamicIsland.{}", &sha1_smol::Sha1::from(key).digest().to_string()[..8])
        }
    }
}

/// Held for the life of the process; dropping it frees the mutex for the next launch.
pub struct Guard(HANDLE);

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            _ = ReleaseMutex(self.0);
            _ = CloseHandle(self.0);
        }
    }
}

/// None when another living instance owns it; a mutex abandoned by a crashed instance becomes ours.
pub fn acquire(name: &str) -> Option<Guard> {
    unsafe {
        let handle = CreateMutexW(None, true, &HSTRING::from(name)).ok()?;
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return Some(Guard(handle));
        }
        let got = WaitForSingleObject(handle, 0);
        if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
            return Some(Guard(handle));
        }
        _ = CloseHandle(handle);
        None
    }
}

/// `POST /di-hook/app/<token>/show-settings` to the running island (2 s). True on HTTP 200.
pub fn notify_first(port: u16, token: &str) -> bool {
    let send = || -> std::io::Result<String> {
        let timeout = Duration::from_secs(2);
        let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), timeout)?;
        s.set_read_timeout(Some(timeout))?;
        s.set_write_timeout(Some(timeout))?;
        write!(s, "POST /di-hook/app/{token}/show-settings HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        let mut reply = String::new();
        s.read_to_string(&mut reply)?;
        Ok(reply)
    };
    send().is_ok_and(|r| r.starts_with("HTTP/1.1 200"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_csharp_version() {
        // expected values computed by .NET SHA1 over the same strings (SingleInstance.NameFor)
        assert_eq!(mutex_name(None), "Local\\DynamicIsland.Singleton");
        assert_eq!(mutex_name(Some(Path::new("C:\\Temp\\DI-Sandbox\\"))), "Local\\DynamicIsland.4b8ad2fe");
        assert_eq!(mutex_name(Some(Path::new("E:\\Мои Софты\\Песочница/"))), "Local\\DynamicIsland.0b6e52ab");
    }

    #[test]
    fn a_second_acquire_fails_until_the_first_is_dropped() {
        let name = format!("Local\\DynamicIsland.test-{}", std::process::id());
        let first = acquire(&name).expect("first");
        let other = std::thread::spawn({
            let name = name.clone();
            move || acquire(&name).is_some()
        });
        assert!(!other.join().unwrap(), "a second owner while the first lives");
        drop(first);
        assert!(std::thread::spawn(move || acquire(&name).is_some()).join().unwrap());
    }
}
