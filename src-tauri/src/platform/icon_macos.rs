//! Reads application icons on macOS.
//!
//! Every application bundle stores its icon as an `.icns` file. The system
//! tool `sips` converts it to PNG, so no image library is needed.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn extract_png(source: &Path) -> std::io::Result<Vec<u8>> {
    let icns = bundle_icon(source).ok_or_else(|| Error::new(ErrorKind::NotFound, "the file has no icon"))?;
    let output = std::env::temp_dir().join(format!("macropad-icon-{}.png", std::process::id()));
    let status = Command::new("sips")
        .arg("-s")
        .arg("format")
        .arg("png")
        .arg(&icns)
        .arg("--out")
        .arg(&output)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let png = match status {
        Ok(status) if status.success() => std::fs::read(&output),
        _ => Err(Error::new(ErrorKind::Other, "the icon could not be converted")),
    };
    let _ = std::fs::remove_file(&output);
    png
}

/// Locates the `.icns` file an application bundle declares in its Info.plist.
fn bundle_icon(app: &Path) -> Option<PathBuf> {
    if !app.is_dir() {
        return None;
    }
    let contents = app.join("Contents");
    let plist = std::fs::read_to_string(contents.join("Info.plist")).ok()?;
    let name = plist_value(&plist, "CFBundleIconFile")?;
    let file = if name.to_ascii_lowercase().ends_with(".icns") { name } else { format!("{name}.icns") };
    let path = contents.join("Resources").join(&file);
    path.exists().then_some(path)
}

/// Returns the text of the `<string>` element that follows `<key>{name}</key>`.
fn plist_value(plist: &str, name: &str) -> Option<String> {
    let marker = format!("<key>{name}</key>");
    let after = plist.split_once(&marker)?.1;
    let value = after.split_once("<string>")?.1;
    Some(value.split_once("</string>")?.0.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_icon_name_from_a_plist() {
        let plist = "<plist><dict><key>CFBundleName</key><string>Calc</string><key>CFBundleIconFile</key><string>Calculator</string></dict></plist>";
        assert_eq!(plist_value(plist, "CFBundleIconFile").as_deref(), Some("Calculator"));
        assert_eq!(plist_value(plist, "CFBundleIconName"), None);
    }
}
