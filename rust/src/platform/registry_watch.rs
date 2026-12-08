//! Polling registry trees (the privacy ConsentStore): subkey names and REG_QWORD values. Read-only.

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, KEY_READ, RRF_RT_REG_QWORD};

/// Names of the direct subkeys of `root\path`; empty when the key is missing.
pub fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut buf = [0u16; 512];
    for i in 0.. {
        let mut len = buf.len() as u32;
        if unsafe { RegEnumKeyExW(key, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) } != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    unsafe { _ = RegCloseKey(key) };
    names
}

/// A REG_QWORD value; None when missing or of another type.
pub fn read_qword(root: HKEY, key: &str, name: &str) -> Option<u64> {
    let mut value = 0u64;
    let mut size = 8u32;
    let ok = unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_QWORD, None, Some(&mut value as *mut u64 as _), Some(&mut size)) };
    (ok == ERROR_SUCCESS).then_some(value)
}
