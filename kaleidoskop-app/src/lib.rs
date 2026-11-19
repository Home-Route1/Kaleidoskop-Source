//! Kaleidoskop: gemeinsamer Kern der Linux-App und der Android-App.

/// Version für Menü und Dateinamen (Haupt- und Unterversion aus Cargo.toml)
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR"));

pub mod app;
pub mod audio;
mod contents;
mod eqbars;
mod physics;
#[cfg(not(target_os = "android"))]
mod record;
pub mod pieces;
mod render;
pub mod settings;
mod sim;
mod touch_ui;
mod tunnel;
mod ui;

#[cfg(target_os = "android")]
mod android;
