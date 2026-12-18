//! Extracts application icons and returns them as PNG bytes.

use std::path::Path;

/// Returns the icon of `source` as a PNG image. `source` is an executable, a
/// shortcut or an application bundle, depending on the platform.
pub fn extract_png(source: &Path) -> std::io::Result<Vec<u8>> {
    platform_extract_png(source)
}

/// The frame or page the file browser shows for a file, such as a video frame.
pub fn thumbnail_png(source: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(target_os = "windows")]
    return platform::thumbnail_png(source);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = source;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "thumbnails are not supported on this platform yet"))
    }
}

#[cfg(target_os = "windows")]
#[path = "icon_windows.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "icon_macos.rs"]
mod platform;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use std::path::Path;

    pub fn extract_png(_source: &Path) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "icons are not supported on this platform"))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
use platform::extract_png as platform_extract_png;

/// Name of the file an icon is stored in. It follows the image content, so a key
/// keeps its icon when it moves and a new icon never overwrites another one.
pub fn file_name(png: &[u8]) -> String {
    // FNV-1a: small, stable across builds, and enough to tell icons apart.
    let hash = png.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("icon-{hash:016x}.png")
}

/// Builds the `data:` URL the panel can display directly in an `<img>` element.
pub fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64_encode(png))
}

/// Minimal base64 encoder (standard alphabet, padded).
fn base64_encode(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let packed = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        output.push(ALPHABET[(packed >> 18) as usize & 63] as char);
        output.push(ALPHABET[(packed >> 12) as usize & 63] as char);
        output.push(if chunk.len() > 1 { ALPHABET[(packed >> 6) as usize & 63] as char } else { '=' });
        output.push(if chunk.len() > 2 { ALPHABET[packed as usize & 63] as char } else { '=' });
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn icon_file_names_follow_the_content() {
        assert_eq!(file_name(b"one"), file_name(b"one"));
        assert_ne!(file_name(b"one"), file_name(b"two"));
        assert!(file_name(b"one").ends_with(".png"));
    }

    #[test]
    fn data_url_declares_png() {
        assert!(data_url(b"foo").starts_with("data:image/png;base64,Zm9v"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn extracts_a_real_windows_icon() {
        let notepad = std::env::var("SystemRoot").map(|root| Path::new(&root).join("System32/notepad.exe")).unwrap();
        let png = extract_png(&notepad).unwrap();
        // A PNG file starts with its eight-byte signature.
        assert_eq!(&png[..4], b"\x89PNG");
        assert!(png.len() > 1000);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn extracts_a_real_macos_icon() {
        let png = extract_png(Path::new("/System/Applications/Calculator.app")).unwrap();
        assert_eq!(&png[..4], b"\x89PNG");
        assert!(png.len() > 1000);
    }
}

#[cfg(all(test, target_os = "windows"))]
mod shell_pictures {
    /// Set MACROPAD_VIDEO and MACROPAD_DOCUMENT to real files and run with `--ignored`.
    #[test]
    #[ignore]
    fn real_video_thumbnail_and_document_icon() {
        let video = std::env::var("MACROPAD_VIDEO").unwrap();
        let frame = image::load_from_memory(&super::thumbnail_png(std::path::Path::new(&video)).unwrap()).unwrap();
        println!("video frame {}x{}", frame.width(), frame.height());
        let document = std::env::var("MACROPAD_DOCUMENT").unwrap();
        let icon = image::load_from_memory(&super::extract_png(std::path::Path::new(&document)).unwrap()).unwrap();
        println!("document icon {}x{}", icon.width(), icon.height());
    }
}
