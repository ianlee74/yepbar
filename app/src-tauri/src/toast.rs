//! Notifications with buttons, and the clicks that come back.
#[cfg_attr(windows, path = "toast/windows.rs")]
#[cfg_attr(target_os = "macos", path = "toast/mac.rs")]
mod platform;
pub use platform::*;

// The test copy has its own identity, so testing never touches an installed Yepbar.
const TEST: bool = cfg!(feature = "test-server");
#[cfg(windows)]
const AUMID: &str = if TEST { "io.github.ianlee74.yepbar.test" } else { "io.github.ianlee74.yepbar" };
pub const NAME: &str = if TEST { "Yepbar Test" } else { "Yepbar" };
/// Added by Windows when a click starts the app. macOS starts it without arguments.
pub const ACTIVATED_FLAG: &str = "-ToastActivated";

/// Arguments hold an action and an item key, nothing else. They come back untrusted.
pub struct Toast {
    /// What it is about. A second one with the same tag replaces the first.
    pub tag: String,
    pub title: String,
    pub lines: Vec<String>,
    pub launch: String,
    pub buttons: Vec<(String, String)>,
    /// Stays on screen until dismissed. Do Not Disturb still applies. On a Mac the person chooses this in System Settings.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub stays: bool,
}
