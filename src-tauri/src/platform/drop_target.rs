//! Receives things dragged onto the panel: files and shortcuts from the desktop,
//! and links or images from a web browser.
//!
//! On Windows the drop handler built into Tauri accepts files only, so links are
//! refused before the panel sees them. There the panel registers its own drop
//! target. On macOS Tauri's handler stays in charge.

use serde::Serialize;

/// Name of the event emitted to the UI for every step of a drag.
pub const DROP_EVENT: &str = "pad://drop";

/// One step of a drag over the panel, in physical pixels from the window corner.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
// Only the Windows drop target builds these; macOS uses Tauri's own drop events.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum DropEvent {
    Over { x: f64, y: f64 },
    Leave,
    Drop { x: f64, y: f64, paths: Vec<String>, url: Option<String> },
}

/// Whether Tauri's own drop handler must stay enabled on this platform.
pub const USE_TAURI_HANDLER: bool = !cfg!(target_os = "windows");

#[cfg(target_os = "windows")]
#[path = "drop_target_windows.rs"]
mod platform;

#[cfg(target_os = "windows")]
pub use platform::install;

/// On other platforms Tauri's handler delivers drops; nothing to install.
#[cfg(not(target_os = "windows"))]
pub fn install(_window: &tauri::WebviewWindow, _emit: impl Fn(DropEvent) + 'static) -> usize {
    0
}
