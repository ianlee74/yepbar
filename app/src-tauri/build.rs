//! Draws the tray and overlay icons from the branding files, then runs Tauri's build step.
use resvg::{tiny_skia, usvg};
use std::{env, fmt::Write, fs, path::Path};

/// A small triangle for "one account has a problem", in the corner the count doesn't use.
const WARNING: &str = r##"<path d="M0 16L3.5 8.5L7 16z" fill="#000" stroke="#000" stroke-width="2" stroke-linejoin="round"/>"##;
const WARNING_TOP: &str = r##"<path d="M0.6 15.6L3.5 10L6.4 15.6z" fill="#ff4040"/>"##;

fn render(svg: &str, px: u32) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &usvg::Resolvers::default()).expect("a branding file is not valid SVG");
    let mut map = tiny_skia::Pixmap::new(px, px).unwrap();
    let scale = px as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    map
}

fn rgba(map: &tiny_skia::Pixmap) -> Vec<u8> {
    map.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect()
}

fn with_warning(mut map: tiny_skia::Pixmap, px: u32) -> tiny_skia::Pixmap {
    let layer = |body: &str| render(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">{body}</svg>"#), px);
    let cut = tiny_skia::PixmapPaint { blend_mode: tiny_skia::BlendMode::DestinationOut, ..Default::default() };
    map.draw_pixmap(0, 0, layer(WARNING).as_ref(), &cut, tiny_skia::Transform::identity(), None);
    map.draw_pixmap(0, 0, layer(WARNING_TOP).as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    map
}

/// Only the count, for the taskbar button's overlay.
fn badge_only(svg: &str) -> String {
    let rect = svg.rsplit("<rect ").next().unwrap();
    let get = |name: &str| rect.split(&format!("{name}=\"")).nth(1).unwrap().split('"').next().unwrap().to_string();
    let view = format!("viewBox=\"{} {} {} {}\"", get("x"), get("y"), get("width"), get("height"));
    svg.replacen("viewBox=\"0 0 16 16\"", &view, 1).replacen("width=\"16\" height=\"16\"", &format!("width=\"{}\" height=\"{}\"", get("width"), get("height")), 1)
}

fn main() {
    let branding = Path::new("../../branding");
    let out = env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed=../../branding");
    println!("cargo:rerun-if-changed=build.rs");
    let read = |file: String| fs::read_to_string(branding.join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let badge = |count: u32| if count == 10 { "waiting-9plus".into() } else { format!("waiting-{count}") };
    let mut arms = String::new();
    let mut save = |name: String, pattern: String, data: Vec<u8>| {
        fs::write(Path::new(&out).join(&name), data).unwrap();
        writeln!(arms, "({pattern}) => include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\")),").unwrap();
    };
    for taskbar in ["dark", "light"] {
        for px in [16u32, 20, 24, 32] {
            // The 16 px drawing has bolder digits, which stay readable at 24 px (150% scaling).
            let grid = if px <= 24 { 16 } else { 32 };
            let mut faces: Vec<(String, String)> = (1..=10).map(|n| (n.to_string(), format!("badges/{}-{grid}-{taskbar}-taskbar.svg", badge(n)))).collect();
            faces.push(("0".into(), format!("yepbar-tray-{taskbar}-taskbar.svg")));
            faces.push(("signed-out".into(), format!("badges/stopped-{grid}-{taskbar}-taskbar.svg")));
            faces.push(("unreachable".into(), format!("badges/unknown-{grid}-{taskbar}-taskbar.svg")));
            for (face, file) in faces {
                let map = render(&read(file), px);
                save(format!("{taskbar}-{px}-{face}.rgba"), format!("\"{taskbar}\", {px}, \"{face}\", false"), rgba(&map));
                save(format!("{taskbar}-{px}-{face}-warn.rgba"), format!("\"{taskbar}\", {px}, \"{face}\", true"), rgba(&with_warning(map, px)));
            }
        }
    }
    let icons = format!("fn tray_rgba(taskbar: &str, px: u32, face: &str, warn: bool) -> &'static [u8] {{ match (taskbar, px, face, warn) {{\n{arms}_ => unreachable!() }} }}\n");
    arms = String::new();
    for n in 1..=10 {
        let name = format!("overlay-{n}.rgba");
        fs::write(Path::new(&out).join(&name), rgba(&render(&badge_only(&read(format!("badges/{}-16-dark-taskbar.svg", badge(n)))), 32))).unwrap();
        writeln!(arms, "{n} => include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\")),").unwrap();
    }
    fs::write(Path::new(&out).join("icons.rs"), format!("{icons}fn overlay_rgba(count: u32) -> &'static [u8] {{ match count {{\n{arms}_ => unreachable!() }} }}\n")).unwrap();

    // Naming the commands makes each one need a permission, so a window gets only what its capability lists.
    let commands = tauri_build::AppManifest::new().commands(&[
        "view", "refresh", "open_action", "cancel_action", "confirm_action", "open_link", "close_panel", "set_pinned", "open_settings", "resume",
        "settings_view", "save_settings", "read_address", "organizations", "connect", "preview", "test_notification", "open_help", "open_logs", "check_update", "install_update",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)).expect("the Tauri build step failed");
}
