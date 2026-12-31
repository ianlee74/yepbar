//! The tray icon, the panel, the settings window and the taskbar button.
//! On a Mac those are the menu bar and the Dock.
use crate::{
    desk::Desk,
    place::{self, Area},
};
#[cfg(windows)]
use crate::toast;
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, UserAttentionType, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent, Wry,
};
use tauri_plugin_opener::OpenerExt;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

const PANEL: (f64, f64) = (390.0, 620.0);
const SETTINGS: (f64, f64) = (820.0, 680.0);
/// An open panel uses about 75 MB even when hidden, and reopens in about 0.3 s once closed.
const CLOSE_AFTER: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq)]
struct Drawn {
    face: String,
    warn: bool,
    drawing: &'static str,
    px: u32,
    tip: String,
    paused: bool,
}
struct Tray {
    drawn: Mutex<Option<Drawn>>,
    resume: MenuItem<Wry>,
}

fn thread_do(app: &AppHandle, what: &'static str, work: impl FnOnce(&AppHandle) -> tauri::Result<()> + Send + 'static) {
    // Making a webview inside an event handler can deadlock on Windows.
    let app = app.clone();
    thread::spawn(move || {
        if let Err(e) = work(&app) {
            app.state::<Desk>().log.line(&format!("{what} failed: {e}"));
        }
    });
}

// ---- tray

pub fn make_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let resume = MenuItem::with_id(app, "resume", "Resume notifications", false, None::<&str>)?;
    let pause = Submenu::with_items(app, "Pause notifications", true, &[&item("pause-hour", "For 1 hour")?, &item("pause-day", "Until tomorrow")?, &resume])?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&item("open", "Open")?, &item("refresh", "Refresh now")?, &pause, &item("settings", "Settings")?, &line, &item("quit", "Quit")?])?;
    app.manage(Tray { drawn: Mutex::default(), resume });
    let (drawing, px) = tray_drawing(app);
    let icon = Image::new(tray_rgba(drawing, px, "0", false), px, px);
    let tray = TrayIconBuilder::with_id("main");
    let tray = if cfg!(target_os = "macos") { tray.icon_templated(icon) } else { tray.icon(icon) };
    tray
        .tooltip("Yepbar")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| {
            let desk = app.state::<Desk>();
            match e.id.as_ref() {
                "open" => open_home(app),
                "refresh" => desk.service().refresh(),
                "pause-hour" => desk.service().pause_until(Some(yepbar_core::now_ms() + 3_600_000)),
                "pause-day" => desk.service().pause_until(Some(tomorrow())),
                "resume" => desk.service().pause_until(None),
                "settings" => open_settings(app),
                "quit" => {
                    desk.log.line("quit");
                    app.exit(0)
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let app = tray.app_handle();
                // Clicking the icon takes focus from the panel first, which hides it. Don't open it again.
                let just_hid = app.state::<Desk>().ui().hidden_at.is_some_and(|t| t.elapsed() < Duration::from_millis(300));
                if !just_hid {
                    open_home(app)
                }
            }
        })
        .build(app)?;
    Ok(())
}

fn tomorrow() -> i64 {
    let day = chrono::Local::now().date_naive().succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0));
    day.and_then(|d| d.and_local_timezone(chrono::Local).earliest()).map_or_else(|| yepbar_core::now_ms() + 12 * 3_600_000, |d| d.timestamp_millis())
}

fn tooltip(prs: usize, approvals: usize) -> String {
    let count = |n, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match (prs, approvals) {
        (0, 0) => "Nothing waiting".into(),
        (p, 0) => format!("{} waiting", count(p, "PR")),
        (0, a) => format!("{} waiting", count(a, "approval")),
        (p, a) => format!("{}, {} waiting", count(p, "PR"), count(a, "approval")),
    }
}

/// Which set of icons to use, and its size in pixels.
#[cfg(windows)]
fn tray_drawing(app: &AppHandle) -> (&'static str, u32) {
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    let px = [16u32, 20, 24, 32].into_iter().find(|p| *p as f64 >= 16.0 * scale).unwrap_or(32);
    (if toast::light_taskbar() { "light" } else { "dark" }, px)
}
/// macOS colours and scales the icon itself.
#[cfg(target_os = "macos")]
fn tray_drawing(_: &AppHandle) -> (&'static str, u32) {
    ("menubar", 36)
}

/// Draws the tray icon, and the taskbar button's count, if anything about them changed.
pub fn draw(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let (health, (prs, approvals), paused, empty) = {
        let e = app.state::<Desk>().service().clone();
        let e = e.engine();
        (e.health(), e.counts(), e.saved.paused_until.is_some(), e.settings.accounts.is_empty())
    };
    let waiting = prs + approvals;
    let (face, mut tip) = match health {
        _ if empty => ("0".to_string(), "Yepbar isn't set up yet".to_string()),
        h if !h.working && h.signed_out => ("signed-out".into(), "Signed out".into()),
        h if !h.working => ("unreachable".into(), "Can't reach your accounts".into()),
        _ => (waiting.min(10).to_string(), tooltip(prs, approvals)),
    };
    let warn = health.working && health.trouble;
    if warn {
        tip += " · an account needs attention";
    }
    if paused {
        tip += " · notifications paused";
    }
    if app.state::<Desk>().ui().update.is_some() {
        tip += " · update available";
    }
    let (drawing, px) = tray_drawing(app);
    let now = Drawn { face, warn, drawing, px, tip, paused };
    let mut drawn = tray.drawn.lock().unwrap();
    if drawn.as_ref() == Some(&now) {
        return;
    }
    if let Some(icon) = app.tray_by_id("main") {
        let image = Some(Image::new(tray_rgba(drawing, px, &now.face, now.warn), px, px));
        let set = if cfg!(target_os = "macos") { icon.set_icon_templated(image) } else { icon.set_icon(image) };
        let ok = set.is_ok() && icon.set_tooltip(Some(&now.tip)).is_ok();
        app.state::<Desk>().log.line(&format!("tray face={} warn={} px={px} ok={ok}", now.face, now.warn));
    }
    let _ = tray.resume.set_enabled(paused);
    overlay(app, waiting);
    *drawn = Some(now);
}

/// After Explorer restarts, everything has to be drawn again.
pub fn redraw(app: &AppHandle) {
    if let Some(tray) = app.try_state::<Tray>() {
        *tray.drawn.lock().unwrap() = None;
    }
    app.state::<Desk>().changed();
}

fn taskbar_mode(app: &AppHandle) -> bool {
    app.state::<Desk>().service().engine().settings.app.taskbar_button
}

fn overlay(app: &AppHandle, waiting: usize) {
    if let Some(w) = app.get_webview_window("panel").filter(|_| taskbar_mode(app)) {
        #[cfg(windows)]
        let _ = w.set_overlay_icon((waiting > 0).then(|| Image::new(overlay_rgba(waiting.min(10) as u32), 32, 32)));
        #[cfg(target_os = "macos")]
        let _ = w.set_badge_count((waiting > 0).then_some(waiting as i64));
    }
}

/// Yepbar lives in the menu bar. The setting for a taskbar button adds it to the Dock instead.
#[cfg(target_os = "macos")]
pub fn show_in_dock(app: &AppHandle) {
    use tauri::ActivationPolicy::{Accessory, Regular};
    let _ = app.set_activation_policy(if taskbar_mode(app) { Regular } else { Accessory });
}

pub fn flash(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel").filter(|w| taskbar_mode(app) && !w.is_focused().unwrap_or(false)) {
        let _ = w.request_user_attention(Some(UserAttentionType::Informational));
    }
}

/// Windows ends the highlight when the window is used, so bring it back while an update counts down.
fn highlight_update(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The window is still active while it is losing focus.
        tokio::time::sleep(Duration::from_millis(300)).await;
        if app.state::<Desk>().ui().update.as_ref().is_some_and(|u| u.at.is_some()) {
            flash(&app);
        }
    });
}

// ---- windows

pub fn open_url(app: &AppHandle, url: &str) {
    if url.starts_with("https://") {
        let _ = app.opener().open_url(url, None::<&str>);
    }
}

/// The panel, or the first-run steps when there is nothing to show yet.
pub fn open_home(app: &AppHandle) {
    if app.state::<Desk>().settings().sources.is_empty() {
        open_settings(app)
    } else {
        open_panel(app)
    }
}

pub fn open_at_start(app: &AppHandle, quiet: bool) {
    if !quiet {
        return open_home(app);
    }
    thread_do(app, "taskbar button", |app| {
        // On a Mac it stays hidden: the Dock icon is there without it.
        let _w = make_panel(app, true)?;
        #[cfg(windows)]
        {
            _w.minimize()?;
            _w.show()?;
            _w.minimize()?;
        }
        redraw(app);
        Ok(())
    });
}

fn build<'a>(app: &'a AppHandle, label: &str, page: &str) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Yepbar")
        .visible(false)
        // Only the app's own pages, whatever ends up in them.
        .on_navigation(|url| matches!((url.scheme(), url.host_str()), ("tauri", _) | ("http" | "https", Some("tauri.localhost"))) || (cfg!(debug_assertions) && url.host_str() == Some("localhost")))
}

fn make_panel(app: &AppHandle, button: bool) -> tauri::Result<WebviewWindow> {
    let b = build(app, "panel", "index.html").inner_size(PANEL.0, PANEL.1);
    if button {
        // On Windows the panel's own header is the title bar. A Mac keeps its own.
        b.decorations(!cfg!(windows)).min_inner_size(360.0, 360.0).build()
    } else {
        b.decorations(false).resizable(false).skip_taskbar(true).always_on_top(true).visible_on_all_workspaces(cfg!(target_os = "macos")).build()
    }
}

/// Windows can refuse to give a window the focus when the click that asked for it is no longer recent, and then
/// leaves it behind the others. Being on top for a moment brings it forward regardless.
fn to_top(w: &WebviewWindow) -> tauri::Result<()> {
    if cfg!(windows) {
        w.set_always_on_top(true)?;
        w.set_always_on_top(false)?;
    }
    Ok(())
}

/// Runs in the background, so it is safe to call from anywhere.
pub fn open_panel(app: &AppHandle) {
    thread_do(app, "panel", |app| {
        let from = Instant::now();
        let button = taskbar_mode(app);
        let (w, reused) = match app.get_webview_window("panel") {
            Some(w) => (w, true),
            None => (make_panel(app, button)?, false),
        };
        if button {
            w.unminimize()?;
            if !reused {
                redraw(app);
            }
        } else if !w.is_visible()? {
            place_panel(app, &w)?;
        }
        app.state::<Desk>().ui().hidden_at = None;
        app.state::<Desk>().service().set_panel_open(true);
        w.show()?;
        if button {
            to_top(&w)?;
        }
        w.set_focus()?;
        app.state::<Desk>().log.line(&format!("panel open reused={reused} ms={}", from.elapsed().as_millis()));
        app.state::<Desk>().changed();
        Ok(())
    });
}

fn area(rect: tauri::Rect) -> Area {
    let (p, s) = (rect.position.to_physical::<i32>(1.0), rect.size.to_physical::<i32>(1.0));
    Area { x: p.x, y: p.y, w: s.width, h: s.height }
}

fn place_panel(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<()> {
    let tray = app.tray_by_id("main").and_then(|t| t.rect().ok().flatten()).map(area);
    let monitors = app.available_monitors()?;
    let holds = |m: &tauri::Monitor, t: &Area| {
        let (p, s) = (m.position(), m.size());
        Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }.contains(t.x + t.w / 2, t.y + t.h / 2)
    };
    let Some(monitor) = tray.and_then(|t| monitors.iter().find(|m| holds(m, &t)).cloned()).or(app.primary_monitor()?) else { return Ok(()) };
    let r = monitor.work_area();
    let work = Area { x: r.position.x, y: r.position.y, w: r.size.width as i32, h: r.size.height as i32 };
    let scale = monitor.scale_factor();
    let gap = (8.0 * scale) as i32;
    let tray = tray.unwrap_or(Area { x: work.x + work.w, y: work.y + work.h, w: 0, h: 0 });
    let (width, height) = ((PANEL.0 * scale) as i32, ((PANEL.1 * scale) as i32).min(work.h - 2 * gap));
    let (x, y) = place::panel(tray, work, width, height, gap);
    // Move first: the size is then set on the right monitor, so its scaling isn't applied again.
    w.set_position(tauri::PhysicalPosition::new(x, y))?;
    w.set_size(tauri::PhysicalSize::new(width as u32, height as u32))
}

pub fn hide_panel(app: &AppHandle) {
    let desk = app.state::<Desk>();
    let Some(w) = app.get_webview_window("panel") else { return };
    desk.service().set_panel_open(false);
    if taskbar_mode(app) {
        let _ = if cfg!(target_os = "macos") { w.hide() } else { w.minimize() };
        return;
    }
    let _ = w.hide();
    let now = Instant::now();
    {
        let mut ui = desk.ui();
        ui.hidden_at = Some(now);
        ui.notice = None;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CLOSE_AFTER).await;
        if app.state::<Desk>().ui().hidden_at == Some(now) {
            if let Some(w) = app.get_webview_window("panel") {
                let _ = w.destroy();
            }
        }
    });
}

/// Used when the taskbar button is turned on or off, because the window's style differs.
pub fn restyle_panel(app: &AppHandle) {
    thread_do(app, "panel style", |app| {
        if let Some(w) = app.get_webview_window("panel") {
            w.destroy()?;
        }
        app.state::<Desk>().service().set_panel_open(false);
        if taskbar_mode(app) {
            // Wait for the old window's name to be free again.
            while app.get_webview_window("panel").is_some() {
                thread::sleep(Duration::from_millis(20));
            }
            open_at_start(app, true);
        }
        #[cfg(target_os = "macos")]
        {
            show_in_dock(app);
            // Leaving the Dock puts the app's windows behind the others.
            if let Some(w) = app.get_webview_window("settings") {
                w.set_focus()?;
            }
        }
        Ok(())
    });
}

pub fn open_settings(app: &AppHandle) {
    thread_do(app, "settings", |app| {
        let w = match app.get_webview_window("settings") {
            Some(w) => w,
            None => build(app, "settings", "index.html#settings").title("Yepbar settings").inner_size(SETTINGS.0, SETTINGS.1).min_inner_size(560.0, 420.0).center().build()?,
        };
        w.unminimize()?;
        w.show()?;
        to_top(&w)?;
        w.set_focus()
    });
}

pub fn on_event(w: &Window, event: &WindowEvent) {
    if w.label() != "panel" {
        return;
    }
    let app = w.app_handle();
    let button = taskbar_mode(app);
    match event {
        WindowEvent::Focused(false) if !button => {
            // Stay up while a question is open or the panel is pinned.
            let desk = app.state::<Desk>();
            let stay = desk.ui().pinned || desk.service().engine().has_dialog();
            if !stay && w.is_visible().unwrap_or(false) {
                hide_panel(app)
            }
        }
        WindowEvent::Focused(false) => highlight_update(app),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide_panel(app)
        }
        WindowEvent::Resized(_) if button => app.state::<Desk>().service().set_panel_open(!w.is_minimized().unwrap_or(false)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltips_read_well() {
        assert_eq!([(0, 0), (1, 0), (0, 2), (2, 1)].map(|(p, a)| tooltip(p, a)), ["Nothing waiting", "1 PR waiting", "2 approvals waiting", "2 PRs, 1 approval waiting"]);
    }

    #[test]
    fn tomorrow_is_within_a_day() {
        let ahead = tomorrow() - yepbar_core::now_ms();
        assert!(ahead > 0 && ahead <= 25 * 3_600_000);
    }

    #[test]
    fn a_warning_changes_the_icon_but_keeps_the_count() {
        let sizes: &[u32] = if cfg!(target_os = "macos") { &[36] } else { &[16, 20, 24, 32] };
        let drawing = if cfg!(target_os = "macos") { "menubar" } else { "dark" };
        for &px in sizes {
            let (plain, warn) = (tray_rgba(drawing, px, "3", false), tray_rgba(drawing, px, "3", true));
            let right_half = |d: &[u8]| d.chunks(4).enumerate().filter(|(i, _)| *i as u32 % px > px / 2).flat_map(|(_, p)| p.to_vec()).collect::<Vec<_>>();
            assert_ne!(plain, warn);
            assert_eq!(right_half(plain), right_half(warn));
        }
    }
}
