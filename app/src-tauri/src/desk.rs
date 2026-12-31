//! The running app's state, and what connects the core to the desktop.
use crate::{secrets, system::Change, toast, toast::Toast, update, windows_ui};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use yepbar_azure_devops::AzureDevOps;
use yepbar_core::{
    engine::{Event, Notice, NoticeKind},
    log::Log,
    model::Action,
    provider::Provider,
    service::{Host, Service},
    settings::{self, Account, Loaded, Settings, SignIn},
};

const SLOW_DRAW: Duration = Duration::from_secs(1);
const FIND_CLICKED: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Ui {
    pub pinned: bool,
    pub hidden_at: Option<Instant>,
    /// The row to show, and a number that changes so the same row can be asked for twice.
    pub focus: Option<(String, u32)>,
    pub notice: Option<String>,
    pub update: Option<update::Offer>,
}

pub struct Desk {
    service: OnceLock<Arc<Service>>,
    pub file: PathBuf,
    /// Why settings can't be saved.
    pub locked: Option<String>,
    /// Something about the settings file the user should know.
    pub file_note: Option<String>,
    /// Tokens typed but not saved yet, by account.
    pub typed: Mutex<HashMap<String, String>>,
    ui: Mutex<Ui>,
    dirty: Notify,
    pub log: Arc<Log>,
}

/// The provider for an account. `typed` is a token that isn't in the secret store yet.
pub fn provider(account: &Account, typed: Option<String>, log: Arc<Log>) -> Arc<dyn Provider> {
    let id = account.id.clone();
    #[cfg(feature = "test-server")]
    if let Some(p) = test_provider(account, log.clone()) {
        return p;
    }
    Arc::new(AzureDevOps::new(account, Arc::new(move || typed.clone().or_else(|| secrets::read(&id))), log))
}

/// The organizations the Azure CLI's sign-in belongs to.
pub async fn organizations(log: Arc<Log>) -> yepbar_core::provider::ReadResult<Vec<String>> {
    use yepbar_azure_devops::{auth::{AzCli, Credentials}, organizations, Hosts};
    #[cfg(feature = "test-server")]
    if let Some(hosts) = test_hosts() {
        return organizations(Credentials::Pat(Arc::new(|| Some("test-only".into()))), &hosts, log).await;
    }
    organizations(Credentials::cli(AzCli { tenant: None }), &Hosts::default(), log).await
}

impl Desk {
    pub fn start(app: &AppHandle) -> tauri::Result<()> {
        let log = Arc::new(Log::to(app.path().app_log_dir()?.join("yepbar.log")));
        let file = app.path().app_config_dir()?.join("settings.json");
        let state = app.path().app_local_data_dir()?.join("state.json");
        let (settings, locked, file_note) = match settings::load(&file) {
            Ok(Loaded::Ok(s) | Loaded::New(s)) => (s, None, None),
            Ok(Loaded::Newer(s)) => (s, Some("These settings were saved by a newer Yepbar. Update this copy to change them.".to_string()), None),
            Ok(Loaded::SetAside(s, name)) => (s, None, Some(format!("Your settings file couldn't be read, so Yepbar started fresh. The old file is kept as {name}."))),
            Err(e) => {
                log.line(&format!("settings not read: {}", e.kind()));
                (Settings::default(), Some("Your settings file is there but can't be opened. Close other programs using it, then restart Yepbar.".into()), None)
            }
        };
        app.manage(Self {
            service: OnceLock::new(),
            file,
            locked,
            file_note,
            typed: Mutex::default(),
            ui: Mutex::default(),
            dirty: Notify::new(),
            log: log.clone(),
        });
        let host = Arc::new(Shell(app.clone()));
        let factory_log = log.clone();
        let factory = Box::new(move |a: &Account| provider(a, None, factory_log.clone()));
        let service = tauri::async_runtime::block_on(async { Service::start(settings, Some(state), factory, host, log) });
        let _ = app.state::<Desk>().service.set(service);
        app.state::<Desk>().dirty.notify_one();
        Ok(())
    }

    pub fn service(&self) -> &Arc<Service> {
        self.service.get().expect("the service starts before any window")
    }
    pub fn settings(&self) -> Settings {
        self.service().engine().settings.clone()
    }
    pub fn ui(&self) -> MutexGuard<'_, Ui> {
        self.ui.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn changed(&self) {
        self.dirty.notify_one();
    }

    pub fn save(&self, new: Settings) -> Result<(), String> {
        if let Some(why) = &self.locked {
            return Err(why.clone());
        }
        let problems = new.problems();
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }
        let old = self.settings();
        let mut renewed = vec![];
        for a in &new.accounts {
            if let Some(secret) = self.typed.lock().unwrap().remove(&a.id) {
                if a.sign_in == SignIn::Pat {
                    secrets::save(&a.id, &secret)?;
                    renewed.push(a.id.clone());
                }
            }
        }
        settings::write_json(&self.file, &new).map_err(|e| format!("Couldn't save the settings: {e}"))?;
        // Only after the file is saved, so a failed save can't lose a token.
        for a in old.accounts.iter().filter(|a| a.sign_in == SignIn::Pat) {
            if !new.accounts.iter().any(|n| n.id == a.id && n.sign_in == SignIn::Pat) {
                secrets::delete(&a.id)?;
            }
        }
        self.service().clone().update_settings(new, &renewed);
        Ok(())
    }
}

struct Shell(AppHandle);

impl Host for Shell {
    fn changed(&self) {
        self.0.state::<Desk>().changed();
    }

    fn event(&self, event: Event) {
        let log = self.0.state::<Desk>().log.clone();
        // Kinds and counts only, never what they say.
        log.line(&match &event {
            Event::Notices(n) => format!("notify items={}", n.len()),
            Event::Summary(_) => "notify summary".into(),
            Event::Withdraw(k) => format!("withdraw items={}", k.len()),
            Event::SignedOut { .. } => "notify signed-out".into(),
        });
        if let Event::Notices(list) = &event {
            if list.iter().any(|n| n.kind == NoticeKind::Approval) {
                windows_ui::flash(&self.0);
            }
        }
        toast::off_main(move || {
            let show = |t: Toast| {
                if let Err(e) = t.show() {
                    log.line(&format!("notification not shown: {e}"));
                }
            };
            match event {
                Event::Notices(list) => list.iter().for_each(|n| show(notice(n))),
                Event::Summary(text) => show(Toast { tag: "summary".into(), title: text, lines: vec![], launch: "panel|".into(), buttons: vec![], stays: false }),
                Event::Withdraw(keys) => keys.iter().for_each(|k| toast::withdraw(k)),
                Event::SignedOut { account, text } => show(Toast {
                    tag: "signed-out".into(),
                    title: format!("Yepbar is signed out of {account}"),
                    lines: vec![text],
                    launch: "panel|".into(),
                    buttons: vec![],
                    stays: false,
                }),
            }
        });
    }
}

fn notice(n: &Notice) -> Toast {
    let to = |action: &str| format!("{action}|{}", n.item);
    let open = (format!("Open in {}", n.platform), to("open"));
    Toast {
        tag: n.key.clone(),
        title: n.title.clone(),
        lines: n.lines.clone(),
        launch: to("review"),
        buttons: match n.kind {
            NoticeKind::Approval => vec![("Approve…".into(), to("approve")), ("Reject…".into(), to("reject")), open],
            _ => vec![("Review".into(), to("review")), open],
        },
        stays: n.kind == NoticeKind::Approval,
    }
}

/// A notification click. The text is untrusted, so the item is looked up again and nothing is ever written from here.
pub fn clicked(app: &AppHandle, args: &str) {
    let desk = app.state::<Desk>();
    let (action, key) = args.split_once('|').unwrap_or((args, ""));
    if !["review", "open", "approve", "reject"].contains(&action) || key.is_empty() {
        desk.log.line("click: panel");
        return windows_ui::open_panel(app);
    }
    let (app, action, key) = (app.clone(), action.to_string(), key.to_string());
    tauri::async_runtime::spawn(async move {
        let desk = app.state::<Desk>();
        // The app may have been started by this click and still be reading.
        let from = Instant::now();
        let url = loop {
            let found = desk.service().engine().url_of(&key);
            let reading = desk.service().snapshot().updated_at.is_none();
            if found.is_some() || !reading || from.elapsed() > FIND_CLICKED {
                break found;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        };
        desk.log.line(&format!("click: {action} found={}", url.is_some()));
        let Some(url) = url else {
            desk.ui().notice = Some("That item isn't waiting any more.".into());
            return windows_ui::open_panel(&app);
        };
        if action == "open" {
            return windows_ui::open_url(&app, &url);
        }
        {
            let mut ui = desk.ui();
            let n = ui.focus.as_ref().map_or(0, |f| f.1) + 1;
            ui.focus = Some((key.clone(), n));
            ui.notice = None;
        }
        windows_ui::open_panel(&app);
        let write = match &*action {
            "approve" => Action::ApproveGate,
            "reject" => Action::RejectGate,
            _ => return,
        };
        if let Err(e) = desk.service().open_action(&key, write).await {
            desk.ui().notice = Some(e);
        }
        desk.changed();
    });
}

pub fn system_changed(app: &AppHandle, change: Change) {
    let desk = app.state::<Desk>();
    match change {
        Change::Locked => desk.service().set_locked(true),
        Change::Unlocked => desk.service().set_locked(false),
        Change::Back => desk.service().refresh(),
        #[cfg(windows)]
        Change::Look => desk.changed(),
        #[cfg(windows)]
        Change::Taskbar => windows_ui::redraw(app),
    }
}

pub fn run_loops(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let desk = handle.state::<Desk>();
        let mut signed_out = false;
        loop {
            desk.dirty.notified().await;
            let from = Instant::now();
            windows_ui::draw(&handle);
            // Redrawing a panel nobody sees is wasted work. Opening it sends this again.
            if desk.service().is_panel_open() {
                let _ = handle.emit_to("panel", "changed", ());
            }
            let _ = handle.emit_to("settings", "changed", ());
            // Both wait for the main thread. While it is stuck, no window can come to the front.
            if from.elapsed() > SLOW_DRAW {
                desk.log.line(&format!("slow draw {}ms", from.elapsed().as_millis()));
            }
            let now = desk.service().engine().health().signed_out;
            if signed_out && !now {
                toast::off_main(|| toast::withdraw("signed-out"));
            }
            signed_out = now;
            // Many changes can arrive together. Draw at most ten times a second.
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            if handle.state::<Desk>().settings().app.check_for_updates {
                let _ = update::look(&handle).await;
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

#[cfg(feature = "test-server")]
fn test_hosts() -> Option<yepbar_azure_devops::Hosts> {
    let url = std::fs::read_to_string(std::env::temp_dir().join("yepbar-test-server.txt")).ok()?;
    let url = url.trim().to_string();
    if !url.starts_with("http://127.0.0.1:") {
        return None;
    }
    Some(yepbar_azure_devops::Hosts { dev: url.clone(), identity: url.clone(), profile: url })
}

#[cfg(feature = "test-server")]
fn test_provider(account: &Account, log: Arc<Log>) -> Option<Arc<dyn Provider>> {
    use yepbar_azure_devops::auth::Credentials;
    let hosts = test_hosts()?;
    Some(Arc::new(AzureDevOps::with(account, Credentials::Pat(Arc::new(|| Some("test-only".into()))), None, hosts, log)))
}

/// Lets the installed-app test drive the running copy. Not in release builds.
#[cfg(feature = "test-server")]
pub fn test_command(app: &AppHandle, args: &[String]) -> bool {
    let Some(at) = args.iter().position(|a| a == "--test") else { return false };
    let desk = app.state::<Desk>();
    match args.get(at + 1).map(String::as_str) {
        Some("open") => windows_ui::open_panel(app),
        Some("hide") => windows_ui::hide_panel(app),
        Some("quit") => app.exit(0),
        // A Mac test can't press a notification's button, so it starts from what the button sends.
        Some("click") => clicked(app, args.get(at + 2).map_or("", String::as_str)),
        Some("notify") => {
            let log = desk.log.clone();
            toast::off_main(move || {
                let t = Toast { tag: "test".into(), title: "Test".into(), lines: vec!["One".into()], launch: "panel|".into(), buttons: vec![("Open".into(), "panel|".into())], stays: false };
                log.line(&format!("test notify {:?}", t.show()))
            });
        }
        Some("settings") => windows_ui::open_settings(app),
        Some("autostart") => {
            use tauri_plugin_autostart::ManagerExt;
            let auto = app.autolaunch();
            desk.log.line(&format!("test autostart {:?} on={:?}", auto.enable().is_ok(), auto.is_enabled().ok()));
        }
        Some("refresh") => desk.service().refresh(),
        Some("confirm") => {
            let (service, comment) = (desk.service().clone(), args.get(at + 2).cloned().unwrap_or_default());
            let id = service.snapshot().dialog.map(|d| d.id).unwrap_or_default();
            let log = desk.log.clone();
            tauri::async_runtime::spawn(async move { log.line(&format!("test confirm {:?}", service.confirm(&id, &comment).await)) });
        }
        Some("state") => {
            let s = desk.service().snapshot();
            let dialog = s.dialog.as_ref().map(|d| format!("{:?} checking={} error={:?}", d.action, d.checking, d.error));
            desk.log.line(&format!("test state prs={} approvals={} rows={}+{} dialog={dialog:?}", s.waiting_prs, s.waiting_approvals, s.prs.len(), s.runs.len()));
        }
        _ => {}
    }
    true
}
