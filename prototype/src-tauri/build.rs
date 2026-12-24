//! Turns the branding SVGs into raw RGBA tray icons, then runs Tauri's build step.
use resvg::{tiny_skia, usvg};
use std::{env, fs, path::Path};

fn main() {
    let branding = Path::new("../../branding");
    let out = env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed=../../branding");
    let mut arms = String::new();
    for taskbar in ["dark", "light"] {
        for px in [16u32, 20, 24, 32] {
            // The 16 px drawing has bolder digits, which stay readable at 24 px (150% scaling).
            let grid = if px <= 24 { 16 } else { 32 };
            for count in 0..=10u32 {
                let svg = match count {
                    0 => branding.join(format!("yepbar-tray-{taskbar}-taskbar.svg")),
                    10 => branding.join(format!("badges/waiting-9plus-{grid}-{taskbar}-taskbar.svg")),
                    n => branding.join(format!("badges/waiting-{n}-{grid}-{taskbar}-taskbar.svg")),
                };
                let data = fs::read(&svg).unwrap_or_else(|e| panic!("{}: {e}", svg.display()));
                let tree = usvg::Tree::from_data(&data, &usvg::Options::default(), &usvg::Resolvers::default()).unwrap();
                let mut map = tiny_skia::Pixmap::new(px, px).unwrap();
                let scale = px as f32 / tree.size().width();
                resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
                let rgba: Vec<u8> = map.pixels().iter().flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                }).collect();
                let name = format!("{taskbar}-{px}-{count}.rgba");
                fs::write(Path::new(&out).join(&name), rgba).unwrap();
                arms += &format!("(\"{taskbar}\",{px},{count}) => include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\")),\n");
            }
        }
    }
    fs::write(Path::new(&out).join("tray_icons.rs"),
        format!("fn tray_rgba(taskbar: &str, px: u32, count: u32) -> &'static [u8] {{ match (taskbar, px, count) {{\n{arms}_ => unreachable!() }} }}")).unwrap();
    tauri_build::build()
}
