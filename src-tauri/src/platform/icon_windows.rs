//! Reads application icons on Windows through the shell icon APIs.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS,
};
use windows::core::Interface;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

/// Largest icon size requested from executables; the keys display 44 pixels,
/// so this stays sharp on high-density screens.
const ICON_SIZE: i32 = 256;
const MAX_PATH_CHARS: usize = 260;

pub fn extract_png(source: &Path) -> std::io::Result<Vec<u8>> {
    // A shortcut names the file that holds its icon. Reading that file directly gives
    // a large icon without the shortcut arrow the shell paints over small ones.
    let (file, index) = shortcut_icon(source).unwrap_or_else(|| (source.to_path_buf(), 0));
    let path = wide_path(&file, MAX_PATH_CHARS);
    let icon = match unsafe { extract_icon(&path, index) } {
        Some(icon) => icon,
        // Documents and other files: the large icon of their file type.
        None => {
            if let Ok(png) = shell_image(source, true) {
                return Ok(png);
            }
            load_icon(&wide_path(source, MAX_PATH_CHARS), 0).ok_or_else(|| Error::new(ErrorKind::NotFound, "the file has no icon"))?
        }
    };
    let result = unsafe { icon_to_rgba(icon).and_then(|(width, height, pixels)| encode_png(width, height, &pixels)) };
    unsafe {
        let _ = DestroyIcon(icon);
    }
    result
}

fn wide_path(path: &Path, capacity: usize) -> Vec<u16> {
    let mut wide: Vec<u16> = path.to_string_lossy().encode_utf16().take(capacity - 1).collect();
    wide.push(0);
    wide
}

/// Reads a large icon stored inside an executable or icon library.
unsafe fn extract_icon(path: &[u16], index: i32) -> Option<HICON> {
    let mut icons = [HICON::default()];
    let mut buffer = [0u16; MAX_PATH_CHARS];
    buffer[..path.len()].copy_from_slice(path);
    let found = PrivateExtractIconsW(&buffer, index, ICON_SIZE, ICON_SIZE, Some(&mut icons), None, 0);
    (found > 0 && !icons[0].is_invalid()).then_some(icons[0])
}

/// Tries the large icon from the file itself and falls back to the shell, which
/// also resolves shortcuts.
fn load_icon(path: &[u16], index: i32) -> Option<HICON> {
    let mut icons = [HICON::default()];
    let mut buffer = [0u16; MAX_PATH_CHARS];
    buffer[..path.len()].copy_from_slice(path);

    let found = unsafe { PrivateExtractIconsW(&buffer, index, ICON_SIZE, ICON_SIZE, Some(&mut icons), None, 0) };
    if found > 0 && !icons[0].is_invalid() {
        return Some(icons[0]);
    }

    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        SHGetFileInfoW(
            PCWSTR(buffer.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if found == 0 || info.hIcon.is_invalid() { None } else { Some(info.hIcon) }
}

/// Returns the file and index of the icon a `.lnk` shortcut shows: its declared
/// icon location, or else its target. `None` for anything that is not a shortcut.
fn shortcut_icon(source: &Path) -> Option<(PathBuf, i32)> {
    let is_shortcut = source.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if !is_shortcut {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let path = wide_path(source, MAX_PATH_CHARS);
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(path.as_ptr()), STGM_READ).ok()?;

        let mut buffer = [0u16; MAX_PATH_CHARS];
        let mut index = 0i32;
        if link.GetIconLocation(&mut buffer, &mut index).is_ok() {
            if let Some(file) = expand(&buffer).filter(|file| file.exists()) {
                return Some((file, index));
            }
        }
        let mut buffer = [0u16; MAX_PATH_CHARS];
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
        expand(&buffer).filter(|file| file.exists()).map(|file| (file, 0))
    }
}

/// Converts a null-terminated wide path to a `PathBuf`, expanding `%VARIABLES%`.
fn expand(wide: &[u16]) -> Option<PathBuf> {
    let length = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    if length == 0 {
        return None;
    }
    let mut source = wide[..length].to_vec();
    source.push(0);
    let mut expanded = [0u16; MAX_PATH_CHARS];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut expanded)) } as usize;
    let text = if written == 0 || written > MAX_PATH_CHARS {
        String::from_utf16_lossy(&wide[..length])
    } else {
        String::from_utf16_lossy(&expanded[..written - 1])
    };
    Some(PathBuf::from(text))
}

type Rgba = (u32, u32, Vec<u8>);

/// Unpacks an icon into straight (non-premultiplied) RGBA pixels.
unsafe fn icon_to_rgba(icon: HICON) -> std::io::Result<Rgba> {
    let mut info = ICONINFO::default();
    GetIconInfo(icon, &mut info).map_err(|_| Error::new(ErrorKind::Other, "could not read the icon"))?;
    // Monochrome icons have no colour bitmap; their mask carries the shape.
    let bitmap = if info.hbmColor.is_invalid() { info.hbmMask } else { info.hbmColor };

    let result = bitmap_to_rgba(bitmap);

    let _ = DeleteObject(info.hbmMask.into());
    let _ = DeleteObject(info.hbmColor.into());
    result
}

/// Reads a bitmap as straight RGBA pixels, top row first.
unsafe fn bitmap_to_rgba(bitmap: windows::Win32::Graphics::Gdi::HBITMAP) -> std::io::Result<Rgba> {
    {
        let mut header = BITMAP::default();
        let read = GetObjectW(
            bitmap.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut header as *mut BITMAP).cast()),
        );
        if read == 0 {
            return Err(Error::new(ErrorKind::Other, "could not read the icon pixels"));
        }
        let (width, height) = (header.bmWidth as u32, header.bmHeight as u32);

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // Negative height asks for top-down rows.
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default() // BI_RGB: uncompressed.
        };
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        // GetDIBits needs a device context; it does not draw anything.
        let dc = CreateCompatibleDC(None);
        let scanlines = GetDIBits(dc, bitmap, 0, height, Some(bgra.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if scanlines == 0 {
            return Err(Error::new(ErrorKind::Other, "could not read the icon pixels"));
        }

        let mut rgba = Vec::with_capacity(bgra.len());
        for pixel in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        Ok((width, height, rgba))
    }
}

/// Asks the shell for the picture it shows for a file: a thumbnail (a video
/// frame, a document page) or, with `icon_only`, the large file-type icon.
fn shell_image(path: &Path, icon_only: bool) -> std::io::Result<Vec<u8>> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
    };
    let failed = |e: windows::core::Error| Error::new(ErrorKind::Other, format!("no shell picture: {e}"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wide = wide_path(path, 32_768);
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(failed)?;
        let flags = SIIGBF_BIGGERSIZEOK | if icon_only { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY };
        let bitmap = factory.GetImage(SIZE { cx: ICON_SIZE, cy: ICON_SIZE }, flags).map_err(failed)?;
        let result = bitmap_to_rgba(bitmap);
        let _ = DeleteObject(bitmap.into());
        let (width, height, mut rgba) = result?;
        // Thumbnails without transparency come back with every alpha at zero.
        if rgba.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            rgba.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        }
        encode_png(width, height, &rgba)
    }
}

/// The frame or page the file browser shows for a file.
pub fn thumbnail_png(path: &Path) -> std::io::Result<Vec<u8>> {
    shell_image(path, false)
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> std::io::Result<Vec<u8>> {
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| Error::new(ErrorKind::Other, "icon has an unsupported size"))?;
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| Error::new(ErrorKind::Other, format!("could not encode the icon: {e}")))?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_has_a_valid_signature() {
        let png = encode_png(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0]).unwrap();
        assert_eq!(&png[..4], b"\x89PNG");
        assert!(png.len() > 50);
    }

    #[test]
    fn environment_variables_in_icon_paths_are_expanded() {
        let wide: Vec<u16> = "%SystemRoot%\\notepad.exe\0".encode_utf16().collect();
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand(&wide), Some(Path::new(&root).join("notepad.exe")));
        assert_eq!(expand(&[0]), None);
    }

    #[test]
    fn non_shortcuts_have_no_shortcut_icon() {
        assert_eq!(shortcut_icon(Path::new("C:\\Windows\\notepad.exe")), None);
    }

    #[test]
    fn paths_are_terminated_and_fit_the_buffer() {
        let wide = wide_path(Path::new("C:\\Apps\\Tool.exe"), MAX_PATH_CHARS);
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.len(), "C:\\Apps\\Tool.exe".encode_utf16().count() + 1);
    }
}
