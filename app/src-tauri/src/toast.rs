//! Windows notifications whose buttons work even when the app has quit.
//!
//! Windows starts the app through COM: the AUMID names an activator class, and the class
//! names this exe. No Start menu shortcut property is needed for that.
use std::sync::mpsc::Sender;
use windows::{
    core::{implement, w, Interface, Ref, Result, BOOL, GUID, HSTRING, PCWSTR},
    Data::Xml::Dom::XmlDocument,
    Win32::{
        Foundation::{CLASS_E_NOAGGREGATION, WIN32_ERROR},
        System::{Com::*, Registry::*},
        UI::{
            Notifications::{INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA},
            Shell::SetCurrentProcessExplicitAppUserModelID,
        },
    },
    UI::Notifications::{ToastNotification, ToastNotificationManager},
};

// The test copy has its own identity, so testing never touches an installed Yepbar. `windows/hooks*.nsh` repeats these.
pub const AUMID: &str = if TEST { "io.github.ianlee74.yepbar.test" } else { "io.github.ianlee74.yepbar" };
pub const NAME: &str = if TEST { "Yepbar Test" } else { "Yepbar" };
const CLSID: GUID = GUID::from_u128(if TEST { 0x0c5d2c0b_8e0d_4c2c_9b0a_6d5b8c1f7e43 } else { 0x0c5d2c0b_8e0d_4c2c_9b0a_6d5b8c1f7e42 });
const CLSID_TEXT: &str = if TEST { "{0C5D2C0B-8E0D-4C2C-9B0A-6D5B8C1F7E43}" } else { "{0C5D2C0B-8E0D-4C2C-9B0A-6D5B8C1F7E42}" };
const TEST: bool = cfg!(feature = "test-server");
pub const ACTIVATED_FLAG: &str = "-ToastActivated";
const GROUP: &str = "waiting";

#[implement(INotificationActivationCallback)]
struct Activator(Sender<String>);

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(&self, _app: &PCWSTR, args: &PCWSTR, _data: *const NOTIFICATION_USER_INPUT_DATA, _count: u32) -> Result<()> {
        let args = if args.is_null() { String::new() } else { unsafe { args.to_string() }.unwrap_or_default() };
        let _ = self.0.send(args);
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory(Sender<String>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<windows::core::IUnknown>, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: INotificationActivationCallback = Activator(self.0.clone()).into();
        unsafe { activator.query(iid, out).ok() }
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

fn set_reg(key: &str, name: &str, value: &str) -> Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let name = HSTRING::from(name);
    let status: WIN32_ERROR = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &name, REG_SZ.0, Some(data.as_ptr().cast()), (data.len() * 2) as u32)
    };
    status.ok()
}

/// Tells Windows who we are and how to start us. Repeated at each start, so moving the app repairs it.
pub fn register(exe: &std::path::Path) -> Result<()> {
    let app = format!("Software\\Classes\\AppUserModelId\\{AUMID}");
    set_reg(&app, "DisplayName", NAME)?;
    set_reg(&app, "CustomActivator", CLSID_TEXT)?;
    let server = format!("Software\\Classes\\CLSID\\{CLSID_TEXT}\\LocalServer32");
    set_reg(&server, "", &format!("\"{}\" {ACTIVATED_FLAG}", exe.display()))?;
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID)) }
}

/// Receives button clicks for as long as the process lives.
pub fn listen(clicks: Sender<String>, ready: Sender<Result<()>>) {
    std::thread::spawn(move || unsafe {
        let started = CoInitializeEx(None, COINIT_MULTITHREADED).ok().and_then(|()| {
            let factory: IClassFactory = Factory(clicks).into();
            CoRegisterClassObject(&CLSID, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)
        });
        let _ = ready.send(started.map(|_| ()));
        loop {
            std::thread::park();
        }
    });
}

fn escape(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Arguments hold an action and an item key, nothing else. They come back untrusted.
pub struct Toast {
    /// What it is about. A second one with the same tag replaces the first.
    pub tag: String,
    pub title: String,
    pub lines: Vec<String>,
    pub launch: String,
    pub buttons: Vec<(String, String)>,
    /// Stays on screen until dismissed. Do Not Disturb still applies.
    pub stays: bool,
}

/// Windows allows 64 characters in a tag and keys can be longer. FNV-1a, so it is the same after a restart.
fn tag(text: &str) -> HSTRING {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    HSTRING::from(format!("{hash:016x}"))
}

impl Toast {
    fn xml(&self) -> String {
        let texts: String = std::iter::once(&self.title).chain(&self.lines).map(|t| format!("<text>{}</text>", escape(t))).collect();
        let buttons: String = self
            .buttons
            .iter()
            .map(|(label, args)| format!(r#"<action content="{}" activationType="foreground" arguments="{}"/>"#, escape(label), escape(args)))
            .collect();
        let scenario = if self.stays && !self.buttons.is_empty() { r#" scenario="reminder""# } else { "" };
        format!(
            r#"<toast launch="{}"{scenario}><visual><binding template="ToastGeneric">{texts}</binding></visual><actions>{buttons}</actions></toast>"#,
            escape(&self.launch)
        )
    }

    /// Call off the main thread: Windows refuses some calls made while handling a window message.
    pub fn show(&self) -> Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(self.xml()))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        toast.SetTag(&tag(&self.tag))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
    }
}

/// Runs work on a new thread that is ready for Windows notification calls.
pub fn off_main(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        work()
    });
}

pub fn withdraw(about: &str) -> Result<()> {
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&tag(about), &HSTRING::from(GROUP), &HSTRING::from(AUMID))
}

/// Whether the taskbar is light. It has its own setting, separate from apps.
pub fn light_taskbar() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&mut value as *mut u32).cast()), Some(&mut size))
    };
    status.is_ok() && value == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_the_platform_cannot_add_markup() {
        let toast = Toast {
            tag: "k".repeat(200),
            title: "<action/>\" & more\u{1}".into(),
            lines: vec!["</text><script>".into()],
            launch: "review|a\"b".into(),
            buttons: vec![("Open".into(), "open|k".into())],
            stays: true,
        };
        let xml = toast.xml();
        assert!(xml.contains("&lt;action/&gt;&quot; &amp; more</text>") && xml.contains("a&quot;b"));
        assert_eq!((xml.matches("<action ").count(), xml.contains("<script")), (1, false));
        assert_eq!(tag(&toast.tag).len(), 16);
        assert_ne!(tag("a"), tag("b"));
    }
}
