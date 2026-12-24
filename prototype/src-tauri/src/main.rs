//! Throwaway prototype for milestone 1. It talks to no server and changes nothing outside this PC.
#![windows_subsystem = "windows"]
mod place;
mod toast;

use place::Area;
use serde::Serialize;
use std::{
    fs::OpenOptions,
    io::Write,
    sync::{mpsc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

include!(concat!(env!("OUT_DIR"), "/tray_icons.rs"));

const PANEL: (f64, f64) = (390.0, 560.0);

struct Item { id: &'static str, title: &'static str, body: &'static str }

/// Made-up items. A click may only name one of these.
const ITEMS: [Item; 2] = [
    Item { id: "gate-1", title: "Approval waiting: Production", body: "shop-deploy #2041 (Deploy to production)" },
    Item { id: "gate-2", title: "Approval waiting: Staging", body: "api-deploy #877 (Deploy <b>& verify</b>)" },
];

#[derive(Clone, Serialize)]
struct Confirm { action: String, title: String, body: String }

#[derive(Default)]
struct Shared { count: u32, confirm: Option<Confirm>, last: String, hidden_at: Option<Instant> }
type Store = Mutex<Shared>;

#[derive(Serialize)]
struct View { count: u32, confirm: Option<Confirm>, last: String }

fn log(app: &AppHandle, text: &str) {
    let Ok(dir) = app.path().app_log_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("prototype.log")) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let _ = writeln!(f, "{ms} pid={} {text}", std::process::id());
    }
}

fn note(app: &AppHandle, text: String) {
    log(app, &text);
    app.state::<Store>().lock().unwrap().last = text;
    let _ = app.emit("changed", ());
}

fn set_count(app: &AppHandle, count: u32) {
    let count = count.min(10);
    app.state::<Store>().lock().unwrap().count = count;
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    let px = [16u32, 20, 24, 32].into_iter().find(|p| *p as f64 >= 16.0 * scale).unwrap_or(32);
    let taskbar = if toast::light_taskbar() { "light" } else { "dark" };
    if let Some(tray) = app.tray_by_id("main") {
        let icon = tray.set_icon(Some(Image::new(tray_rgba(taskbar, px, count), px, px)));
        let label = match count { 0 => "Nothing waiting".into(), 10 => "9+ waiting".into(), n => format!("{n} waiting") };
        let tip = tray.set_tooltip(Some(label));
        log(app, &format!("count={count} px={px} taskbar={taskbar} icon_ok={} tip_ok={}", icon.is_ok(), tip.is_ok()));
    }
    let _ = app.emit("changed", ());
}

fn area(rect: tauri::Rect) -> Area {
    let (p, s) = (rect.position.to_physical::<i32>(1.0), rect.size.to_physical::<i32>(1.0));
    Area { x: p.x, y: p.y, w: s.width, h: s.height }
}

/// Runs off the main thread: creating a webview inside an event handler can deadlock on Windows.
fn open_panel(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let from = Instant::now();
        let existed = app.get_webview_window("panel").is_some();
        if let Err(e) = try_open(&app) {
            return log(&app, &format!("panel open FAILED: {e}"));
        }
        log(&app, &format!("panel open reused={existed} took_ms={}", from.elapsed().as_millis()));
    });
}

fn try_open(app: &AppHandle) -> tauri::Result<()> {
    let window = match app.get_webview_window("panel") {
        Some(w) => w,
        None => WebviewWindowBuilder::new(app, "panel", WebviewUrl::default())
            .title("Yepbar Prototype").inner_size(PANEL.0, PANEL.1)
            .decorations(false).resizable(false).skip_taskbar(true).always_on_top(true).visible(false)
            .build()?,
    };
    let tray = app.tray_by_id("main").and_then(|t| t.rect().ok().flatten()).map(area);
    let monitors = app.available_monitors()?;
    let on_tray = tray.and_then(|t| monitors.iter().find(|m| {
        let (p, s) = (m.position(), m.size());
        Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }.contains(t.x + t.w / 2, t.y + t.h / 2)
    }).cloned());
    if let Some(monitor) = on_tray.or(app.primary_monitor()?) {
        let r = monitor.work_area();
        let work = Area { x: r.position.x, y: r.position.y, w: r.size.width as i32, h: r.size.height as i32 };
        let scale = monitor.scale_factor();
        let tray = tray.unwrap_or(Area { x: work.x + work.w, y: work.y + work.h, w: 0, h: 0 });
        let (w, h) = ((PANEL.0 * scale) as i32, (PANEL.1 * scale) as i32);
        let (x, y) = place::panel(tray, work, w, h, (8.0 * scale) as i32);
        window.set_position(tauri::PhysicalPosition::new(x, y))?;
        window.set_size(tauri::PhysicalSize::new(w as u32, h as u32))?;
        log(app, &format!("panel at {x},{y} {w}x{h} scale={scale} tray={tray:?} work={work:?} monitors={}", monitors.len()));
    }
    window.show()?;
    window.set_focus()
}

fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.hide();
        app.state::<Store>().lock().unwrap().hidden_at = Some(Instant::now());
    }
}

/// A notification click. The text is untrusted: only a known action on a known item does anything.
fn clicked(app: &AppHandle, args: &str) {
    let found = args.split_once('|').and_then(|(action, id)| {
        let action = ["open", "approve", "reject"].into_iter().find(|a| *a == action)?;
        Some((action, ITEMS.iter().find(|i| i.id == id)?))
    });
    let Some((action, item)) = found else { return note(app, "click ignored: unknown action or item".into()) };
    if action != "open" {
        app.state::<Store>().lock().unwrap().confirm =
            Some(Confirm { action: action.into(), title: item.title.into(), body: item.body.into() });
    }
    note(app, format!("click action={action} item={}", item.id));
    open_panel(app);
}

fn send_toasts(app: &AppHandle) {
    let handle = app.clone();
    toast::off_main(move || for item in &ITEMS {
        match toast::show(item.id, item.title, item.body) {
            Ok(()) => log(&handle, &format!("toast shown {}", item.id)),
            Err(e) => note(&handle, format!("toast FAILED {}: {e}", item.id)),
        }
    });
    set_count(app, ITEMS.len() as u32);
}

/// Test switches, passed to the running copy by starting the exe again.
fn command(app: &AppHandle, args: &[String]) {
    let mut args = args.iter().skip(1);
    let mut any = false;
    while let Some(arg) = args.next() {
        any = true;
        match arg.as_str() {
            "--toast" => send_toasts(app),
            "--withdraw" => {
                let handle = app.clone();
                toast::off_main(move || for i in &ITEMS {
                    log(&handle, &format!("withdraw {} {:?}", i.id, toast::withdraw(i.id)));
                });
            }
            "--count" => set_count(app, args.next().and_then(|n| n.parse().ok()).unwrap_or(0)),
            "--open" => open_panel(app),
            "--hide" => hide_panel(app),
            "--destroy" => if let Some(w) = app.get_webview_window("panel") { let _ = w.destroy(); },
            "--quit" => { log(app, "quit"); app.exit(0) }
            _ => {}
        }
    }
    if !any { open_panel(app) }
}

#[tauri::command]
fn view(store: State<Store>) -> View {
    let s = store.lock().unwrap();
    View { count: s.count, confirm: s.confirm.clone(), last: s.last.clone() }
}
#[tauri::command]
fn change_count(app: AppHandle, by: i32) {
    let now = app.state::<Store>().lock().unwrap().count as i32;
    set_count(&app, (now + by).clamp(0, 10) as u32);
}
#[tauri::command]
fn test_notifications(app: AppHandle) { send_toasts(&app) }
#[tauri::command]
fn answer(app: AppHandle, yes: bool) {
    let had = app.state::<Store>().lock().unwrap().confirm.take();
    if let Some(c) = had {
        note(&app, format!("dialog {} for {}. Nothing was sent anywhere.", if yes { "confirmed" } else { "cancelled" }, c.action));
    }
}
#[tauri::command]
fn close_panel(app: AppHandle) { hide_panel(&app) }

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| command(app, &args)))
        .manage(Store::default())
        .invoke_handler(tauri::generate_handler![view, change_count, test_notifications, answer, close_panel])
        .on_window_event(|w, event| {
            if let WindowEvent::Focused(false) = event {
                // Keep the panel up while a question is open.
                if w.state::<Store>().lock().unwrap().confirm.is_none() { hide_panel(w.app_handle()) }
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let args: Vec<String> = std::env::args().collect();
            let from_click = args.iter().any(|a| a == toast::ACTIVATED_FLAG);
            log(&handle, &format!("start from_click={from_click}"));

            let registered = std::env::current_exe().map(|exe| toast::register(&exe));
            log(&handle, &format!("register {registered:?}"));

            let menu = Menu::with_items(app, &[
                &MenuItem::with_id(app, "open", "Open", true, None::<&str>)?,
                &MenuItem::with_id(app, "toast", "Send test notifications", true, None::<&str>)?,
                &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
            ])?;
            TrayIconBuilder::with_id("main")
                .icon(Image::new(tray_rgba("dark", 32, 0), 32, 32))
                .menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => open_panel(app),
                    "toast" => send_toasts(app),
                    _ => { log(app, "quit"); app.exit(0) }
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        let app = tray.app_handle();
                        // Clicking the icon first takes focus from the panel, which hides it. Don't reopen it.
                        let just_hid = app.state::<Store>().lock().unwrap().hidden_at
                            .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
                        if !just_hid { open_panel(app) }
                    }
                })
                .build(app)?;
            set_count(&handle, 0);

            let (click_tx, click_rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel();
            toast::listen(click_tx, ready_tx);
            log(&handle, &format!("listening {:?}", ready_rx.recv()));
            let h = handle.clone();
            thread::spawn(move || for args in click_rx { clicked(&h, &args) });

            if args.iter().any(|a| a.starts_with("--")) { command(&handle, &args) }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app could not start");
    app.run(|_, event| {
        // Closing the panel must not end the app; Quit passes a code.
        if let RunEvent::ExitRequested { api, code: None, .. } = event { api.prevent_exit() }
    });
}
