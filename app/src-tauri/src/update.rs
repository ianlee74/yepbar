//! Finds updates, counts down to them and installs them. The countdown runs here because the panel can be closed.
use crate::{desk::Desk, windows_ui, AT_SIGN_IN, SHOW};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;
use yepbar_core::now_ms;

const COUNTDOWN_MS: i64 = 5 * 60_000;
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(10 * 60);

/// An update that can be installed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub version: String,
    /// When it installs by itself. None: only when asked to.
    pub at: Option<i64>,
    pub installing: bool,
}

/// What a check changes. A countdown that has started keeps its time, even if a newer version appears.
fn offered(old: Option<Offer>, version: Option<String>, automatic: bool, now: i64) -> Option<Offer> {
    let (at, installing) = old.map_or((None, false), |o| (o.at, o.installing));
    version.map(|version| Offer { version, at: at.or(automatic.then_some(now + COUNTDOWN_MS)), installing })
}

/// A copy run from source would replace itself with the released one.
fn automatic(app: &AppHandle) -> bool {
    !cfg!(debug_assertions) && app.state::<Desk>().settings().app.check_for_updates
}

/// A request may still be on its way.
fn writing(app: &AppHandle) -> bool {
    !app.state::<Desk>().service().engine().saved.holds.values().all(|h| h.released)
}

/// Restarting now would lose something the user is in the middle of.
fn in_use(app: &AppHandle) -> bool {
    writing(app) || app.state::<Desk>().service().engine().has_dialog() || app.get_webview_window("settings").is_some()
}

pub async fn look(app: &AppHandle) -> Result<Option<String>, String> {
    let found = app.updater().map_err(|e| e.to_string())?.check().await;
    let desk = app.state::<Desk>();
    match found {
        // The Mac app joins a release up to a day after the Windows one. Until then there is nothing to offer.
        #[cfg(target_os = "macos")]
        Err(tauri_plugin_updater::Error::ReleaseNotFound) => Ok(None),
        Ok(u) => {
            let version = u.map(|u| u.version);
            let automatic = automatic(app);
            let (was, is) = {
                let mut ui = desk.ui();
                let was = ui.update.take();
                ui.update = offered(was.clone(), version.clone(), automatic, now_ms());
                (was, ui.update.clone())
            };
            if let Some(at) = is.as_ref().and_then(|o| o.at).filter(|_| was.as_ref().and_then(|o| o.at).is_none()) {
                desk.log.line(&format!("update {} installs in {} s", version.as_deref().unwrap_or_default(), COUNTDOWN_MS / 1000));
                tauri::async_runtime::spawn(count_down(app.clone(), at));
            }
            if was.is_none() && is.is_some() {
                windows_ui::flash(app);
            }
            desk.changed();
            Ok(version)
        }
        Err(_) => {
            desk.log.line("update check failed");
            Err("Couldn't check for updates.".into())
        }
    }
}

/// Compares clock times, so time asleep counts too.
async fn count_down(app: AppHandle, at: i64) {
    let desk = app.state::<Desk>();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        {
            let mut ui = desk.ui();
            let Some(offer) = ui.update.as_mut().filter(|o| o.at == Some(at)) else { return };
            // The user clicked Update. If that fails, it ends the countdown.
            if offer.installing {
                continue;
            }
        }
        if !automatic(&app) {
            if let Some(offer) = desk.ui().update.as_mut() {
                offer.at = None;
            }
            return desk.changed();
        }
        if now_ms() < at || in_use(&app) {
            continue;
        }
        if let Err(e) = install(&app, true).await {
            desk.ui().notice = Some(e);
            desk.changed();
        }
        return;
    }
}

/// Downloads, waits for any action to finish, installs and restarts. It returns only if that didn't work.
pub async fn install(app: &AppHandle, by_itself: bool) -> Result<(), String> {
    if writing(app) {
        return Err("An action is still finishing. Try again in a moment.".into());
    }
    let desk = app.state::<Desk>();
    if let Some(offer) = desk.ui().update.as_mut() {
        if std::mem::replace(&mut offer.installing, true) {
            return Ok(());
        }
    }
    desk.changed();
    let result = download_and_install(app, by_itself).await;
    if let Err(e) = &result {
        desk.log.line(&format!("update not installed: {e}"));
    }
    // Leave the button, but don't try again by itself until the next check.
    if let Some(offer) = desk.ui().update.as_mut() {
        (offer.installing, offer.at) = (false, None);
    }
    desk.changed();
    result
}

async fn download_and_install(app: &AppHandle, by_itself: bool) -> Result<(), String> {
    const FAILED: &str = "The update didn't install. Nothing was changed.";
    let mut builder = app.updater_builder();
    // Come back without opening a window, unless the user is in one now. The installer hands this on to the new copy.
    if cfg!(windows) {
        let in_front = app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false));
        builder = builder.installer_arg(if in_front { SHOW } else { AT_SIGN_IN });
    }
    let found = builder.build().map_err(|e| e.to_string())?.check().await.map_err(|_| "Couldn't check for updates.")?;
    let mut update = found.ok_or("Yepbar is up to date.")?;
    update.timeout = Some(DOWNLOAD_LIMIT);
    let desk = app.state::<Desk>();
    desk.log.line(&format!("downloading {}", update.version));
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|_| FAILED)?;
    // Installing ends the app at once, and something may have been started during the download.
    while if by_itself { in_use(app) } else { writing(app) } {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    desk.log.line(&format!("installing {}", update.version));
    update.install(bytes).map_err(|_| FAILED)?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(version: &str, at: Option<i64>) -> Option<Offer> {
        Some(Offer { version: version.into(), at, installing: false })
    }

    #[test]
    fn an_update_installs_five_minutes_after_it_is_found() {
        assert_eq!(offered(None, Some("2.0.0".into()), true, 1_000), offer("2.0.0", Some(301_000)));
        assert_eq!(offered(None, None, true, 1_000), None);
    }

    #[test]
    fn with_checks_off_it_waits_to_be_asked() {
        assert_eq!(offered(None, Some("2.0.0".into()), false, 1_000), offer("2.0.0", None));
    }

    #[test]
    fn another_check_never_restarts_the_countdown() {
        assert_eq!(offered(offer("2.0.0", Some(301_000)), Some("2.0.1".into()), true, 200_000), offer("2.0.1", Some(301_000)));
        assert_eq!(offered(offer("2.0.0", Some(301_000)), None, true, 200_000), None);
    }

    #[test]
    fn a_check_does_not_forget_that_it_is_installing() {
        let busy = Some(Offer { version: "2.0.0".into(), at: None, installing: true });
        assert!(offered(busy, Some("2.0.0".into()), true, 1_000).unwrap().installing);
    }
}
