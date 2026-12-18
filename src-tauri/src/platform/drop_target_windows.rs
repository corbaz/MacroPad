//! OLE drop target for the panel window on Windows.

use super::DropEvent;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::core::{implement, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, CF_UNICODETEXT,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;

type Emit = Rc<dyn Fn(DropEvent)>;

thread_local! {
    /// The targets live as long as the window; OLE only holds borrowed references.
    static TARGETS: RefCell<Vec<IDropTarget>> = const { RefCell::new(Vec::new()) };
}

/// Registers the panel's drop target on the window and on every child window
/// WebView2 created. Returns how many windows accept drops now.
pub fn install(window: &tauri::WebviewWindow, emit: impl Fn(DropEvent) + 'static) -> usize {
    // Tauri hands out its own `windows` crate version of the handle; the raw value is the same.
    let Ok(tauri_hwnd) = window.hwnd() else { return 0 };
    let hwnd = HWND(tauri_hwnd.0 as _);
    let emit: Emit = Rc::new(emit);
    let mut windows = vec![hwnd];
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(collect), LPARAM(std::ptr::addr_of_mut!(windows) as isize));
    }
    let mut count = 0;
    for target_window in windows {
        let target: IDropTarget = DropTarget { hwnd: target_window, emit: emit.clone(), accepted: Cell::new(false) }.into();
        unsafe {
            // WebView2 registers its own target; it must be removed first.
            let _ = RevokeDragDrop(target_window);
            if RegisterDragDrop(target_window, &target).is_ok() {
                TARGETS.with(|targets| targets.borrow_mut().push(target));
                count += 1;
            }
        }
    }
    count
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let windows = &mut *(lparam.0 as *mut Vec<HWND>);
    windows.push(hwnd);
    true.into()
}

#[implement(IDropTarget)]
struct DropTarget {
    hwnd: HWND,
    emit: Emit,
    /// Whether the drag in progress carries something a key can use.
    accepted: Cell<bool>,
}

impl DropTarget {
    fn position(&self, point: &POINTL) -> (f64, f64) {
        let mut client = POINT { x: point.x, y: point.y };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut client);
        }
        (f64::from(client.x), f64::from(client.y))
    }
}

/// Reads the dropped files, or else the dropped web address.
fn read(data: &IDataObject) -> (Vec<String>, Option<String>) {
    let paths = unsafe { files(data) };
    if !paths.is_empty() {
        return (paths, None);
    }
    let url_format = unsafe { RegisterClipboardFormatW(windows::core::w!("UniformResourceLocatorW")) } as u16;
    let url = [url_format, CF_UNICODETEXT.0]
        .into_iter()
        .filter_map(|format| unsafe { text(data, format) })
        .find_map(|text| crate::drop_resolve::url_from_text(&text));
    (Vec::new(), url)
}

fn format(format: u16) -> FORMATETC {
    FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

unsafe fn files(data: &IDataObject) -> Vec<String> {
    let Ok(mut medium) = data.GetData(&format(CF_HDROP.0)) else { return Vec::new() };
    let hdrop = HDROP(medium.u.hGlobal.0 as _);
    let count = DragQueryFileW(hdrop, u32::MAX, None);
    let mut paths = Vec::new();
    for index in 0..count {
        let length = DragQueryFileW(hdrop, index, None) as usize;
        let mut buffer = vec![0u16; length + 1];
        DragQueryFileW(hdrop, index, Some(&mut buffer));
        paths.push(String::from_utf16_lossy(&buffer[..length]));
    }
    ReleaseStgMedium(&mut medium);
    paths
}

unsafe fn text(data: &IDataObject, clipboard_format: u16) -> Option<String> {
    let mut medium = data.GetData(&format(clipboard_format)).ok()?;
    let global = medium.u.hGlobal;
    let pointer = GlobalLock(global) as *const u16;
    let result = (!pointer.is_null()).then(|| PCWSTR(pointer).to_string().unwrap_or_default());
    let _ = GlobalUnlock(global);
    ReleaseStgMedium(&mut medium);
    result
}

/// Copy for files, link for addresses: whichever the source allows.
fn effect(allowed: DROPEFFECT) -> DROPEFFECT {
    if allowed.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: windows::core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect_out: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let usable = data.as_ref().map(read).is_some_and(|(paths, url)| !paths.is_empty() || url.is_some());
        self.accepted.set(usable);
        unsafe {
            *effect_out = if usable { effect(*effect_out) } else { DROPEFFECT_NONE };
        }
        if usable {
            let (x, y) = self.position(point);
            (self.emit)(DropEvent::Over { x, y });
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, point: &POINTL, effect_out: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            *effect_out = if self.accepted.get() { effect(*effect_out) } else { DROPEFFECT_NONE };
        }
        if self.accepted.get() {
            let (x, y) = self.position(point);
            (self.emit)(DropEvent::Over { x, y });
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.accepted.replace(false) {
            (self.emit)(DropEvent::Leave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: windows::core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect_out: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if !self.accepted.replace(false) {
            return Ok(());
        }
        let (paths, url) = data.as_ref().map(read).unwrap_or_default();
        unsafe {
            *effect_out = effect(*effect_out);
        }
        let (x, y) = self.position(point);
        (self.emit)(DropEvent::Drop { x, y, paths, url });
        Ok(())
    }
}
