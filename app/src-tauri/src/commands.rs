//! Everything the interface can ask for. Keys, ids and addresses from it are checked again here.
use crate::{
    desk::{provider, Desk},
    secrets, system, toast, windows_ui,
};
use serde::Serialize;
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;
use yepbar_core::{
    model::Action,
    provider::{FoundProject, Me},
    rules,
    settings::{Account, Rules, Scope, Settings, SignIn, Source, Theme},
    view::Snapshot,
};

type Answer<T> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Focus {
    key: String,
    n: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    snapshot: Snapshot,
    theme: Theme,
    pinned: bool,
    /// The panel is an ordinary window with a taskbar button.
    window: bool,
    focus: Option<Focus>,
    notice: Option<String>,
    update: Option<String>,
}

#[tauri::command]
pub fn view(desk: State<Desk>) -> View {
    let snapshot = desk.service().snapshot();
    let app = desk.settings().app;
    let ui = desk.ui();
    View {
        snapshot,
        theme: app.theme,
        pinned: ui.pinned,
        window: app.taskbar_button,
        focus: ui.focus.clone().map(|(key, n)| Focus { key, n }),
        notice: ui.notice.clone(),
        update: ui.update.clone(),
    }
}

#[tauri::command]
pub fn refresh(desk: State<Desk>) {
    desk.service().refresh()
}

#[tauri::command]
pub async fn open_action(desk: State<'_, Desk>, key: String, action: Action) -> Answer<()> {
    desk.service().open_action(&key, action).await
}

#[tauri::command]
pub fn cancel_action(desk: State<Desk>) {
    desk.service().cancel_action()
}

#[tauri::command]
pub async fn confirm_action(desk: State<'_, Desk>, id: String, comment: String) -> Answer<()> {
    desk.service().confirm(&id, &comment).await
}

/// Opens only addresses that Yepbar built itself.
#[tauri::command]
pub fn open_link(app: AppHandle, desk: State<Desk>, url: String) -> Answer<()> {
    if !desk.service().engine().knows_url(&url) {
        return Err("That link isn't one of Yepbar's.".into());
    }
    windows_ui::open_url(&app, &url);
    Ok(())
}

#[tauri::command]
pub fn close_panel(app: AppHandle) {
    windows_ui::hide_panel(&app)
}

#[tauri::command]
pub fn set_pinned(desk: State<Desk>, pinned: bool) {
    desk.ui().pinned = pinned;
    desk.changed();
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    windows_ui::open_settings(&app)
}

#[tauri::command]
pub fn resume(desk: State<Desk>) {
    desk.service().pause_until(None)
}

// ---- settings window

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    settings: Settings,
    defaults: Rules,
    /// Why nothing can be saved.
    locked: Option<String>,
    note: Option<String>,
    elevated: bool,
    version: String,
    update: Option<String>,
    /// Accounts that have a saved token. Never the token.
    tokens: BTreeMap<String, bool>,
}

#[tauri::command]
pub fn settings_view(app: AppHandle, desk: State<Desk>) -> SettingsView {
    let settings = desk.settings();
    SettingsView {
        tokens: settings.accounts.iter().filter(|a| a.sign_in == SignIn::Pat).map(|a| (a.id.clone(), secrets::read(&a.id).is_some())).collect(),
        settings,
        defaults: Rules::default(),
        locked: desk.locked.clone(),
        note: desk.file_note.clone(),
        elevated: system::elevated(),
        version: app.package_info().version.to_string(),
        update: desk.ui().update.clone(),
    }
}

/// Async so it runs inside the async runtime, which the account loops need.
#[tauri::command]
pub async fn save_settings(app: AppHandle, desk: State<'_, Desk>, settings: Settings) -> Answer<()> {
    let old = desk.settings().app;
    let new = settings.app.clone();
    desk.save(settings)?;
    let auto = app.autolaunch();
    let is_on = auto.is_enabled().unwrap_or(false);
    let changed = match (new.start_at_sign_in, is_on) {
        (true, false) => auto.enable(),
        (false, true) => auto.disable(),
        _ => Ok(()),
    };
    if old.taskbar_button != new.taskbar_button {
        windows_ui::restyle_panel(&app);
    }
    desk.changed();
    changed.map_err(|_| format!("Saved, but {} didn't change whether Yepbar starts at sign-in.", system::NAME))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    organization: String,
    project: Option<String>,
}

#[tauri::command]
pub fn read_address(text: String) -> Answer<Read> {
    yepbar_azure_devops::parse_address(&text)
        .map(|a| Read { organization: a.organization, project: a.project })
        .ok_or_else(|| "That isn't an Azure DevOps address. It should look like https://dev.azure.com/your-organization.".into())
}

/// Organizations to choose from. Without an Azure CLI sign-in there are none, and the address still works.
#[tauri::command]
pub async fn organizations(desk: State<'_, Desk>) -> Answer<Vec<String>> {
    crate::desk::organizations(desk.log.clone()).await.map_err(|e| e.text())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connected {
    me: Me,
    projects: Vec<FoundProject>,
}

/// Tries an account that may not be saved yet. A token goes in and never comes back out.
#[tauri::command]
pub async fn connect(desk: State<'_, Desk>, account: Account, token: Option<String>) -> Answer<Connected> {
    let token = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let typed = token.clone().or_else(|| desk.typed.lock().unwrap().get(&account.id).cloned());
    let p = provider(&account, typed, desk.log.clone());
    let me = p.identify().await.map_err(|e| e.text())?;
    let projects = p.discover().await.map_err(|e| e.text())?;
    if let Some(t) = token {
        desk.typed.lock().unwrap().insert(account.id, t);
    }
    Ok(Connected { me, projects })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    reviewer: usize,
    all: usize,
}

/// How many PRs each choice would put in the count right now.
#[tauri::command]
pub async fn preview(desk: State<'_, Desk>, account: Account, sources: Vec<Source>) -> Answer<Preview> {
    let typed = desk.typed.lock().unwrap().get(&account.id).cloned();
    let read = provider(&account, typed, desk.log.clone()).watch(&sources).await;
    let mut out = Preview { reviewer: 0, all: 0 };
    let all = Rules { scope: Scope::All, ..Rules::default() };
    for s in read.sources {
        for pr in s.prs.map_err(|e| e.text())? {
            out.reviewer += rules::waiting(&pr, &Rules::default(), false) as usize;
            out.all += rules::waiting(&pr, &all, false) as usize;
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn test_notification() -> Answer<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    toast::off_main(move || {
        let t = toast::Toast {
            tag: "test".into(),
            title: "Yepbar can reach you".into(),
            lines: vec!["This is what a notification looks like.".into()],
            launch: "panel|".into(),
            buttons: vec![("Open Yepbar".into(), "panel|".into())],
            stays: false,
        };
        let _ = tx.send(t.show());
    });
    let shown = tauri::async_runtime::spawn_blocking(move || rx.recv()).await.map_err(|e| e.to_string())?;
    shown.map_err(|e| e.to_string())?.map_err(|e| format!("{} didn't accept it: {e}", system::NAME))
}

/// Fixed pages only.
#[tauri::command]
pub fn open_help(app: AppHandle, page: String, organization: Option<String>) -> Answer<()> {
    let url = match (&*page, organization) {
        ("tokens", Some(o)) => {
            let o = yepbar_azure_devops::parse_address(&o).ok_or("That isn't an organization.")?.organization;
            format!("https://dev.azure.com/{o}/_usersettings/tokens")
        }
        ("azure-cli", _) => format!("https://learn.microsoft.com/cli/azure/install-azure-cli-{}", if cfg!(target_os = "macos") { "macos" } else { "windows" }),
        ("source", _) => "https://github.com/ianlee74/yepbar".into(),
        ("issues", _) => "https://github.com/ianlee74/yepbar/issues".into(),
        #[cfg(windows)]
        ("taskbar", _) => {
            return app.opener().open_url("ms-settings:taskbar", None::<&str>).map_err(|_| "Windows didn't open the taskbar settings.".into());
        }
        _ => return Err("There is no such page.".into()),
    };
    windows_ui::open_url(&app, &url);
    Ok(())
}

#[tauri::command]
pub fn open_logs(app: AppHandle) -> Answer<()> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|_| format!("{} didn't open the folder.", system::NAME))
}

pub async fn look_for_update(app: &AppHandle) -> Answer<Option<String>> {
    let found = app.updater().map_err(|e| e.to_string())?.check().await;
    let desk = app.state::<Desk>();
    match found {
        // The Mac app joins a release up to a day after the Windows one. Until then there is nothing to offer.
        #[cfg(target_os = "macos")]
        Err(tauri_plugin_updater::Error::ReleaseNotFound) => Ok(None),
        Ok(u) => {
            let version = u.map(|u| u.version);
            desk.ui().update = version.clone();
            desk.changed();
            Ok(version)
        }
        Err(_) => {
            desk.log.line("update check failed");
            Err("Couldn't check for updates.".into())
        }
    }
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Answer<Option<String>> {
    look_for_update(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle, desk: State<'_, Desk>) -> Answer<()> {
    if !desk.service().engine().saved.holds.values().all(|h| h.released) {
        return Err("An action is still finishing. Try again in a moment.".into());
    }
    let found = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|_| "Couldn't check for updates.")?;
    let update = found.ok_or("Yepbar is up to date.")?;
    desk.log.line(&format!("installing {}", update.version));
    update.download_and_install(|_, _| {}, || {}).await.map_err(|_| "The update didn't install. Nothing was changed.")?;
    app.restart()
}
