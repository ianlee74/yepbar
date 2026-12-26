//! Yepbar's desktop shell. All rules live in `yepbar-core`; this connects them to Windows and macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod desk;
mod place;
mod secrets;
mod system;
mod toast;
mod update;
mod windows_ui;

use desk::Desk;
use std::sync::mpsc;
use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

/// Added when the system starts the app at sign-in. Nothing opens then.
const AT_SIGN_IN: &str = "--at-sign-in";
/// Added when an update restarts the app while the user is in one of its windows.
const SHOW: &str = "--show";

/// An update restarts the app with its old arguments and one more, so the last one decides.
fn starts_quietly(args: &[String]) -> bool {
    args.iter().rev().find(|a| [toast::ACTIVATED_FLAG, AT_SIGN_IN, SHOW].contains(&a.as_str())).is_some_and(|a| a != SHOW)
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            #[cfg(feature = "test-server")]
            if desk::test_command(app, &args) {
                return;
            }
            // Windows can start a second copy for a notification; the running one gets the click itself.
            if !args.iter().any(|a| a == toast::ACTIVATED_FLAG || a == AT_SIGN_IN) {
                windows_ui::open_home(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![AT_SIGN_IN])))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::view,
            commands::refresh,
            commands::open_action,
            commands::cancel_action,
            commands::confirm_action,
            commands::open_link,
            commands::close_panel,
            commands::set_pinned,
            commands::open_settings,
            commands::resume,
            commands::settings_view,
            commands::save_settings,
            commands::read_address,
            commands::organizations,
            commands::connect,
            commands::preview,
            commands::test_notification,
            commands::open_help,
            commands::open_logs,
            commands::check_update,
            commands::install_update,
        ])
        .on_window_event(windows_ui::on_event)
        .setup(|app| {
            let app = app.handle().clone();
            let args: Vec<String> = std::env::args().collect();
            let quiet = starts_quietly(&args);
            Desk::start(&app)?;
            let desk = app.state::<Desk>();
            desk.log.line(&format!("start version={} quiet={quiet} elevated={}", app.package_info().version, system::elevated()));

            let registered = toast::register();
            #[cfg(target_os = "macos")]
            windows_ui::show_in_dock(&app);
            windows_ui::make_tray(&app)?;
            let (click_tx, click_rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel();
            toast::listen(click_tx, ready_tx);
            let listening = ready_rx.recv().map_err(|e| e.to_string()).and_then(|r| r);
            desk.log.line(&format!("notifications registered={registered:?} listening={listening:?}"));
            let handle = app.clone();
            std::thread::spawn(move || click_rx.into_iter().for_each(|args| desk::clicked(&handle, &args)));

            let handle = app.clone();
            system::watch(move |change| desk::system_changed(&handle, change));
            desk::run_loops(&app);
            if !quiet || desk.settings().app.taskbar_button {
                windows_ui::open_at_start(&app, quiet);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Yepbar could not start");
    app.run(|_app, event| match event {
        // Closing a window must not end the app. Quit passes a code.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        // Its Dock icon was clicked, or it was opened again from Finder.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => windows_ui::open_home(_app),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_argument_decides_whether_it_starts_quietly() {
        let quiet = |a: &[&str]| starts_quietly(&a.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert!(!quiet(&["yepbar.exe"]));
        assert!(quiet(&["yepbar.exe", AT_SIGN_IN]));
        assert!(!quiet(&["yepbar.exe", AT_SIGN_IN, SHOW]));
        assert!(quiet(&["yepbar.exe", AT_SIGN_IN, SHOW, AT_SIGN_IN]));
    }
}
