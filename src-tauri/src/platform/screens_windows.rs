//! The screens of a Windows desktop, with the monitor names Windows shows in
//! its display settings.

use super::screen::{Area, Screen};
use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// Monitor names by GDI device name (`\\.\DISPLAY1`).
fn monitor_names() -> Vec<(String, String)> {
    let mut names = Vec::new();
    unsafe {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count).is_err() {
            return names;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut path_count, paths.as_mut_ptr(), &mut mode_count, modes.as_mut_ptr(), None).is_err() {
            return names;
        }
        for path in &paths[..path_count as usize] {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            source.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            source.header.adapterId = path.sourceInfo.adapterId;
            source.header.id = path.sourceInfo.id;
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            target.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            target.header.adapterId = path.targetInfo.adapterId;
            target.header.id = path.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0 {
                names.push((text(&source.viewGdiDeviceName), text(&target.monitorFriendlyDeviceName)));
            }
        }
    }
    names
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let found = &mut *(data.0 as *mut Vec<(String, RECT, bool)>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
        // MONITORINFOF_PRIMARY
        found.push((text(&info.szDevice), info.monitorInfo.rcMonitor, info.monitorInfo.dwFlags & 1 == 1));
    }
    true.into()
}

pub fn list() -> Vec<Screen> {
    let mut found: Vec<(String, RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut found as *mut _ as isize));
    }
    let names = monitor_names();
    found
        .into_iter()
        .map(|(device, rect, primary)| Screen {
            name: names.iter().find(|(gdi, _)| *gdi == device).map(|(_, name)| name.clone()).unwrap_or_default(),
            area: Area { x: rect.left, y: rect.top, width: (rect.right - rect.left) as u32, height: (rect.bottom - rect.top) as u32 },
            primary,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_the_real_screens() {
        let screens = super::list();
        println!("{screens:?}");
        assert!(!screens.is_empty());
        assert!(screens.iter().all(|screen| screen.area.width > 0 && screen.area.height > 0));
        assert_eq!(screens.iter().filter(|screen| screen.primary).count(), 1);
    }
}

/// Whether "Show window contents while dragging" is off, so Windows moves a
/// dragged window only when it is dropped.
pub fn drag_shows_outline() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDRAGFULLWINDOWS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut full: BOOL = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, Some(&mut full as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && !full.as_bool()
}
