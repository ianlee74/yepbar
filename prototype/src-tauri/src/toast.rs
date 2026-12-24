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

pub const AUMID: &str = "yepbar.prototype";
const CLSID: GUID = GUID::from_u128(0x6b1d7c52_3f0e_4e4b_9c57_52b0a3d9e1f4);
const CLSID_TEXT: &str = "{6B1D7C52-3F0E-4E4B-9C57-52B0A3D9E1F4}";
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
    set_reg(&app, "DisplayName", "Yepbar Prototype")?;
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
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn xml(item: &str, title: &str, body: &str) -> String {
    let button = |label: &str, action: &str| {
        format!(r#"<action content="{label}" activationType="foreground" arguments="{}"/>"#, escape(&format!("{action}|{item}")))
    };
    format!(
        r#"<toast launch="{}"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions>{}{}</actions></toast>"#,
        escape(&format!("open|{item}")), escape(title), escape(body), button("Approve…", "approve"), button("Reject…", "reject"),
    )
}

/// Call off the main thread: Windows refuses some calls made while handling a window message.
pub fn show(item: &str, title: &str, body: &str) -> std::result::Result<(), String> {
    let step = |name: &'static str| move |e: windows::core::Error| format!("{name}: {e}");
    let doc = XmlDocument::new().map_err(step("document"))?;
    doc.LoadXml(&HSTRING::from(xml(item, title, body))).map_err(step("load xml"))?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(step("create"))?;
    toast.SetTag(&HSTRING::from(item)).map_err(step("tag"))?;
    toast.SetGroup(&HSTRING::from(GROUP)).map_err(step("group"))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)).map_err(step("notifier"))?;
    notifier.Show(&toast).map_err(step("show"))
}

/// Runs work on a new thread that is ready for Windows notification calls.
pub fn off_main(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        work()
    });
}

pub fn withdraw(item: &str) -> Result<()> {
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&HSTRING::from(item), &HSTRING::from(GROUP), &HSTRING::from(AUMID))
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
    #[test]
    fn text_from_the_platform_cannot_add_markup() {
        let xml = super::xml("a1", "<action/>\" & more", "ok");
        assert!(xml.contains("&lt;action/&gt;&quot; &amp; more"));
        assert_eq!(xml.matches("<action ").count(), 2);
    }
}
