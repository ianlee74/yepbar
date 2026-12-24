//! Tells the app about locking, waking, the network, the theme and Explorer restarting.
use std::sync::OnceLock;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        NetworkManagement::IpHelper::NotifyNetworkConnectivityHintChange,
        Networking::WinSock::{NetworkConnectivityLevelHintInternetAccess, NL_NETWORK_CONNECTIVITY_HINT},
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{Shell::IsUserAnAdmin, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Locked,
    Unlocked,
    /// Awake again, or the network came back.
    Back,
    /// The theme or scaling changed.
    Look,
    /// The taskbar was made again, so anything drawn on it is gone.
    Taskbar,
}

type Tell = Box<dyn Fn(Change) + Send + Sync>;
static TELL: OnceLock<Tell> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

fn tell(change: Change) {
    if let Some(t) = TELL.get() {
        t(change)
    }
}

unsafe extern "system" fn window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => tell(Change::Locked),
            WTS_SESSION_UNLOCK => tell(Change::Unlocked),
            _ => {}
        },
        WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => tell(Change::Back),
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => tell(Change::Look),
        m if TASKBAR_CREATED.get() == Some(&m) => tell(Change::Taskbar),
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

unsafe extern "system" fn network(_: *const core::ffi::c_void, hint: NL_NETWORK_CONNECTIVITY_HINT) {
    if hint.ConnectivityLevel == NetworkConnectivityLevelHintInternetAccess {
        tell(Change::Back)
    }
}

/// Runs a hidden window for as long as the process lives. A message-only window would miss broadcasts.
pub fn watch(told: impl Fn(Change) + Send + Sync + 'static) {
    if TELL.set(Box::new(told)).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(window), hInstance: module.into(), lpszClassName: w!("YepbarSystem"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(module.into()), None) else { return };
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let mut handle = HANDLE::default();
        let _ = NotifyNetworkConnectivityHintChange(Some(network), None, 0, &mut handle);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
}

/// Windows can refuse notifications from an elevated app.
pub fn elevated() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}
