//! Tells the app when the computer locks, wakes or changes in a way that matters to it.
use std::sync::OnceLock;

#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(target_os = "macos", path = "system/mac.rs")]
mod platform;
pub use platform::elevated;

pub const NAME: &str = if cfg!(target_os = "macos") { "macOS" } else { "Windows" };

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Locked,
    Unlocked,
    /// Awake again, or the network came back.
    Back,
    /// The theme or scaling changed.
    #[cfg(windows)]
    Look,
    /// The taskbar was made again, so anything drawn on it is gone.
    #[cfg(windows)]
    Taskbar,
}

type Tell = Box<dyn Fn(Change) + Send + Sync>;
static TELL: OnceLock<Tell> = OnceLock::new();

fn tell(change: Change) {
    if let Some(t) = TELL.get() {
        t(change)
    }
}

/// Call once, on the main thread.
pub fn watch(told: impl Fn(Change) + Send + Sync + 'static) {
    if TELL.set(Box::new(told)).is_ok() {
        platform::start()
    }
}
