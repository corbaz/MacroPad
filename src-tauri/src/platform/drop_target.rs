//! Receives things dragged onto the panel: files and shortcuts from the desktop,
//! and links or images from a web browser.
//!
//! On Windows the drop handler built into Tauri accepts files only, so links are
//! refused before the panel sees them. There the panel registers its own drop
//! target. On macOS Tauri's handler stays in charge; it also reports only files,
//! so a drop without files reads the web address from the drag pasteboard.

use serde::Serialize;

/// Name of the event emitted to the UI for every step of a drag.
pub const DROP_EVENT: &str = "pad://drop";

/// One step of a drag over the panel, in physical pixels from the window corner.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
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

#[cfg(target_os = "macos")]
#[path = "drop_target_macos.rs"]
mod platform;

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use platform::install;

/// Elsewhere Tauri's handler delivers file drops only; nothing to install.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn install(_window: &tauri::WebviewWindow, _emit: impl Fn(DropEvent) + Send + Sync + 'static) -> usize {
    0
}
