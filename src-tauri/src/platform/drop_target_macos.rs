//! macOS drops: Tauri's handler reports the position and any files; a link or
//! image dragged from a browser carries no file, so its address is read from
//! the system drag pasteboard, which still holds the dragged item. WebKit gives
//! positions in points, so they are scaled to the physical pixels the panel uses.

use super::DropEvent;
use objc2_app_kit::{NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypeString, NSPasteboardTypeURL};
use tauri::{DragDropEvent, WindowEvent};

/// Forwards Tauri's drag events on the panel as [`DropEvent`]s. Returns 1, the
/// one window that accepts drops.
pub fn install(window: &tauri::WebviewWindow, emit: impl Fn(DropEvent) + Send + Sync + 'static) -> usize {
    let panel = window.clone();
    window.on_window_event(move |event| {
        let WindowEvent::DragDrop(drag) = event else { return };
        // WebKit reports the drag in points; the panel expects physical pixels.
        let scale = panel.scale_factor().unwrap_or(1.0);
        match drag {
            DragDropEvent::Enter { position, .. } | DragDropEvent::Over { position } => {
                emit(DropEvent::Over { x: position.x * scale, y: position.y * scale })
            }
            DragDropEvent::Drop { paths, position } => {
                let url = if paths.is_empty() { dragged_url() } else { None };
                let paths = paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
                emit(DropEvent::Drop { x: position.x * scale, y: position.y * scale, paths, url });
            }
            DragDropEvent::Leave => emit(DropEvent::Leave),
            _ => {}
        }
    });
    1
}

/// The web address being dragged, if the drag carries one.
fn dragged_url() -> Option<String> {
    #[allow(unused_unsafe)]
    let text = unsafe {
        let board = NSPasteboard::pasteboardWithName(NSPasteboardNameDrag);
        board.stringForType(NSPasteboardTypeURL).or_else(|| board.stringForType(NSPasteboardTypeString))
    }?;
    web_address(&text.to_string())
}

/// Keeps only http and https addresses; plain dragged text is not a link.
fn web_address(text: &str) -> Option<String> {
    let text = text.trim();
    (text.starts_with("http://") || text.starts_with("https://")).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::web_address;

    #[test]
    fn only_web_addresses_count_as_dragged_links() {
        assert_eq!(web_address(" https://example.com/a \n").as_deref(), Some("https://example.com/a"));
        assert_eq!(web_address("http://x.org").as_deref(), Some("http://x.org"));
        assert_eq!(web_address("file:///Users/me/a.txt"), None);
        assert_eq!(web_address("just some text"), None);
    }
}
