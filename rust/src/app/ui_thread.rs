//! Work from any thread into the UI thread: a channel plus `PostMessageW(WM_JOBS)` to the island window.

use super::App;
use crate::features::{Feature, FeatureCtx};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_JOBS: u32 = WM_APP + 1;

/// Runs on the UI thread with the whole app.
pub type Job = Box<dyn FnOnce(&mut App) + Send>;

/// Cheap to clone, `Send`: hand it to threads.
#[derive(Clone)]
pub struct Poster {
    tx: Sender<Job>,
    hwnd: Arc<AtomicIsize>,
}

impl Poster {
    pub fn channel() -> (Poster, Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (Poster { tx, hwnd: Arc::new(AtomicIsize::new(0)) }, rx)
    }

    /// The window that wakes up for jobs; jobs posted before it exists wait in the channel.
    pub fn set_target(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.wake();
    }

    pub fn post(&self, job: Job) {
        if self.tx.send(job).is_ok() {
            self.wake();
        }
    }

    /// Runs `f` with the feature of type `T` (whether or not it is running).
    pub fn post_feature<T: Feature>(&self, f: impl FnOnce(&mut T, &FeatureCtx) + Send + 'static) {
        self.post(Box::new(move |app: &mut App| app.with_feature::<T>(f)));
    }

    fn wake(&self) {
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe { _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_JOBS, WPARAM(0), LPARAM(0)) };
        }
    }
}
