//! «Перезапустить»: a new process of the same exe with the same arguments plus `--wait-pid <this pid>`; it waits for
//! this one to exit before taking the mutex and the port. No PowerShell (C# `RestartCommand` used one).

use crate::app::log;
use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

/// How long the new process waits for the old one; then it goes on (the mutex decides).
const WAIT_MS: u32 = 15_000;

/// The replacement's arguments: `args` without an earlier `--wait-pid <n>`, then `--wait-pid <pid>`.
pub fn args_for(pid: u32, args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + 2);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.eq_ignore_ascii_case("--wait-pid") {
            it.next();
        } else {
            out.push(a.clone());
        }
    }
    out.extend(["--wait-pid".to_string(), pid.to_string()]);
    out
}

/// Launches the replacement; false = could not, keep running.
pub fn spawn() -> bool {
    let args = args_for(std::process::id(), &std::env::args().skip(1).collect::<Vec<_>>());
    let result = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(&args).spawn());
    match result {
        Ok(child) => {
            log::info(format!("restart: new process pid={}", child.id()));
            true
        }
        Err(e) => {
            log::error(format!("restart failed: {e}"));
            false
        }
    }
}

/// `--wait-pid`: waits (up to 15 s) for the old process to exit. Already gone → returns at once.
pub fn wait_for(pid: u32) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        if WaitForSingleObject(process, WAIT_MS) == WAIT_TIMEOUT {
            log::warn(format!("restart: pid {pid} still running after {WAIT_MS} ms"));
        }
        _ = CloseHandle(process);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn waits_for_our_pid_and_keeps_the_same_arguments() {
        let args = strings(&["--autostart", "--data-dir", r"C:\tmp dir\O'Neil d"]);
        assert_eq!(args_for(4242, &args), strings(&["--autostart", "--data-dir", r"C:\tmp dir\O'Neil d", "--wait-pid", "4242"]));
    }

    #[test]
    fn a_restart_of_a_restarted_process_waits_only_for_the_newest_pid() {
        let args = strings(&["--WAIT-PID", "1", "--port", "47908"]);
        assert_eq!(args_for(2, &args), strings(&["--port", "47908", "--wait-pid", "2"]));
        assert_eq!(args_for(7, &[]), strings(&["--wait-pid", "7"]));
    }

    #[test]
    fn the_new_process_waits_until_the_old_one_has_exited() {
        let mut old = std::process::Command::new("ping.exe").args(["-n", "2", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        wait_for(old.id());
        assert!(old.try_wait().unwrap().is_some(), "returned while the old process was still running");
    }
}
