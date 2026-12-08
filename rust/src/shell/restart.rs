//! «Перезапустить»: a new process of the same exe with `--wait-pid <this pid>` (task 08).

/// Launches the replacement; false = could not, keep running. Stub until task 08.
pub fn spawn() -> bool {
    crate::app::log::warn("restart is not implemented yet");
    false
}

/// `--wait-pid`: waits for the old process to exit before taking the mutex and the port. Stub until task 08.
pub fn wait_for(_pid: u32) {}
