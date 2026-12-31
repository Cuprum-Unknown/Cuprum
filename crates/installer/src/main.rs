//! Windows installer front end for Cuprum. The UI is drawn with Win32/GDI;
//! installation and removal are driven by the embedded silent NSIS engine.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![cfg_attr(not(target_os = "windows"), allow(dead_code, unused_imports))]

const CORE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nsis_core.bin"));
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app_icon.ico"));
const FONT: &[u8] = include_bytes!("../assets/installer-font.ttf");
const DISPLAY_FONT: &[u8] = include_bytes!("../assets/installer-display.ttf");
const MONO_FONT: &[u8] = include_bytes!("../assets/installer-mono.ttf");
const LICENSE: &str = include_str!("../../../LICENSE");

#[cfg(target_os = "windows")]
mod app;
#[cfg(target_os = "windows")]
mod icons;
#[cfg(target_os = "windows")]
mod paint;
#[cfg(target_os = "windows")]
mod platform;
#[cfg(target_os = "windows")]
mod text;
#[cfg(target_os = "windows")]
mod theme;

#[cfg(target_os = "windows")]
fn main() {
    let fonts = [FONT, DISPLAY_FONT, MONO_FONT];
    if let Err(message) = app::run(CORE, ICON, &fonts, LICENSE) {
        platform::message_box(&message);
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("The Cuprum installer implements the Windows setup interface.");
}
