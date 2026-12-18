//! Turns a file dropped from the desktop into a configured button.

use crate::config::Action;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Dropped {
    pub title: String,
    pub action: Action,
    /// Path of the file to extract the icon from, when it differs from the launch target.
    pub icon_source: Option<PathBuf>,
}

#[derive(Debug)]
pub enum DropError {
    /// The drop carried no file.
    Empty,
    /// The dropped file cannot be turned into a button.
    Unsupported(String),
    /// The file looked like a shortcut but could not be read.
    Read(String),
}

impl std::fmt::Display for DropError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DropError::Empty => write!(f, "nothing was dropped"),
            DropError::Unsupported(name) => write!(f, "{name} cannot be assigned to a button"),
            DropError::Read(name) => write!(f, "the shortcut {name} could not be read"),
        }
    }
}

/// Resolves the first dropped path into a launch or URL action.
pub fn resolve(paths: &[PathBuf]) -> Result<Dropped, DropError> {
    let path = paths.first().ok_or(DropError::Empty)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let fallback_title = || {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Open")
            .to_string()
    };
    let unsupported = || DropError::Unsupported(name.to_string());
    if !path.exists() {
        return Err(unsupported());
    }

    // macOS application bundle.
    if path.is_dir() && name.to_ascii_lowercase().ends_with(".app") {
        let title = mac_app_title(path).unwrap_or_else(fallback_title);
        return Ok(Dropped {
            title,
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: Some(path.to_path_buf()),
        });
    }

    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) {
        // Windows shortcut. The system opens it with its own arguments and working
        // folder, so the shortcut itself is the launch target and is never parsed.
        Some(ext) if ext == "lnk" => Ok(Dropped {
            title: fallback_title(),
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: Some(path.to_path_buf()),
        }),
        // Windows internet shortcut: a text file with a "URL=" line.
        Some(ext) if ext == "url" => {
            let raw = std::fs::read_to_string(path).map_err(|_| DropError::Read(name.to_string()))?;
            let url = raw
                .lines()
                .find_map(|line| line.strip_prefix("URL="))
                .map(|u| u.trim().to_string())
                .filter(|u| u.contains("://"))
                .ok_or_else(|| DropError::Read(name.to_string()))?;
            Ok(Dropped { title: fallback_title(), action: Action::Url { url }, icon_source: None })
        }
        // macOS internet shortcut: a plist holding a "URL" string.
        Some(ext) if ext == "webloc" => {
            let raw = std::fs::read_to_string(path).map_err(|_| DropError::Read(name.to_string()))?;
            let url = extract_xml_value(&raw, "URL")
                .filter(|u| u.contains("://"))
                .ok_or_else(|| DropError::Read(name.to_string()))?;
            Ok(Dropped { title: fallback_title(), action: Action::Url { url }, icon_source: None })
        }
        // Pictures open in the default viewer; the key shows them as its background.
        Some(ext) if PICTURES.contains(&ext.as_str()) => Ok(Dropped {
            title: fallback_title(),
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: None,
        }),
        Some(ext) if LAUNCHABLE.contains(&ext.as_str()) => Ok(Dropped {
            title: fallback_title(),
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: Some(path.to_path_buf()),
        }),
        // Documents, videos, scripts and anything else open with their default application.
        Some(_) => Ok(Dropped {
            title: fallback_title(),
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: Some(path.to_path_buf()),
        }),
        // Files or folders without an extension (macOS binaries, folders) are opened as they are.
        None => Ok(Dropped {
            title: fallback_title(),
            action: Action::Launch { target: path.to_string_lossy().to_string() },
            icon_source: Some(path.to_path_buf()),
        }),
    }
}

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

const LAUNCHABLE: [&str; 5] = ["exe", "bat", "cmd", "appref-ms", "msc"];

/// Reads the display name of a macOS application bundle.
fn mac_app_title(app: &Path) -> Option<String> {
    let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let key = ["CFBundleDisplayName", "CFBundleName"]
        .into_iter()
        .find_map(|key| extract_xml_value(&plist, key))?;
    Some(key)
}

/// Extracts the web address from text dragged out of a browser: a link, an
/// image, or a `text/uri-list`. Only `http` and `https` addresses count.
pub fn url_from_text(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .find(|line| line.starts_with("http://") || line.starts_with("https://"))
        .map(str::to_string)
}

/// Returns the text of the `<key>` element that follows `<key>{name}</key>`.
fn extract_xml_value(xml: &str, name: &str) -> Option<String> {
    let marker = format!("<key>{name}</key>");
    let start = xml.find(&marker)? + marker.len();
    let open = format!("<string>");
    let value_start = xml[start..].find(&open)? + start + open.len();
    let value_end = xml[value_start..].find("</string>")? + value_start;
    Some(xml[value_start..value_end].trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("macropad-drop-{}-{}", tag, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn links_dragged_from_a_browser_become_web_addresses() {
        assert_eq!(url_from_text("https://www.clarin.com/politica/"), Some("https://www.clarin.com/politica/".to_string()));
        // Browsers may send several lines (uri-list); the first address wins and comments are skipped.
        assert_eq!(url_from_text("# comment\r\nhttps://a.com/img.png\r\nhttps://b.com"), Some("https://a.com/img.png".to_string()));
        assert_eq!(url_from_text("  http://example.com  "), Some("http://example.com".to_string()));
        assert_eq!(url_from_text("just some text"), None);
        assert_eq!(url_from_text("file:///C:/notes.txt"), None);
        assert_eq!(url_from_text(""), None);
    }

    #[test]
    fn empty_drop_is_rejected() {
        assert!(matches!(resolve(&[]), Err(DropError::Empty)));
    }

    #[test]
    fn windows_shortcut_launches_itself_without_being_parsed() {
        // Shortcut files vary widely; the system opens them, so their bytes are never parsed.
        // These bytes made the former parser panic and abort the whole app.
        let dir = temp_dir("lnk");
        let path = dir.join("Google Chrome.lnk");
        let mut bytes = vec![0x4C, 0, 0, 0];
        bytes.extend_from_slice(&[0xFF; 573]);
        std::fs::write(&path, bytes).unwrap();
        let dropped = resolve(&[path.clone()]).unwrap();
        assert_eq!(dropped.title, "Google Chrome");
        assert!(matches!(dropped.action, Action::Launch { ref target } if target == &path.to_string_lossy()));
        assert_eq!(dropped.icon_source, Some(path));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn executable_launches_itself() {
        let dir = temp_dir("exe");
        let path = dir.join("My Tool.exe");
        std::fs::write(&path, b"MZ").unwrap();
        let dropped = resolve(&[path.clone()]).unwrap();
        assert_eq!(dropped.title, "My Tool");
        assert!(matches!(dropped.action, Action::Launch { ref target } if target == &path.to_string_lossy()));
        assert_eq!(dropped.icon_source, Some(path));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn windows_internet_shortcut_becomes_a_url() {
        let dir = temp_dir("url");
        let path = dir.join("News.url");
        std::fs::write(&path, b"[InternetShortcut]\r\nURL=https://example.com/news\r\n").unwrap();
        let dropped = resolve(&[path]).unwrap();
        assert_eq!(dropped.title, "News");
        assert_eq!(dropped.action, Action::Url { url: "https://example.com/news".to_string() });
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn mac_internet_shortcut_becomes_a_url() {
        let dir = temp_dir("webloc");
        let path = dir.join("Docs.webloc");
        std::fs::write(
            &path,
            "<?xml version=\"1.0\"?><plist><dict><key>URL</key><string>https://example.com/docs</string></dict></plist>",
        )
        .unwrap();
        let dropped = resolve(&[path]).unwrap();
        assert_eq!(dropped.action, Action::Url { url: "https://example.com/docs".to_string() });
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn mac_app_bundle_takes_its_display_name() {
        let dir = temp_dir("app");
        let app = dir.join("Some App.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleName</key><string>Some</string><key>CFBundleDisplayName</key><string>Pretty Name</string></dict></plist>",
        )
        .unwrap();
        let dropped = resolve(&[app.clone()]).unwrap();
        assert_eq!(dropped.title, "Pretty Name");
        assert!(matches!(dropped.action, Action::Launch { ref target } if target == &app.to_string_lossy()));
        assert_eq!(dropped.icon_source, Some(app.clone()));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn any_existing_file_opens_with_its_default_application() {
        let dir = temp_dir("docs");
        for name in ["Budget.xlsx", "Report.docx", "Manual.pdf", "Talk.pptx", "Trip.mp4", "notes.txt", "run.bat"] {
            let path = dir.join(name);
            std::fs::write(&path, b"x").unwrap();
            let dropped = resolve(&[path.clone()]).unwrap();
            assert_eq!(dropped.title, name.rsplit_once('.').unwrap().0);
            assert_eq!(dropped.action, Action::Launch { target: path.to_string_lossy().to_string() });
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_missing_file_is_rejected() {
        let path = std::env::temp_dir().join("macropad-does-not-exist.pdf");
        assert!(matches!(resolve(&[path]), Err(DropError::Unsupported(_))));
    }

    #[test]
    fn only_the_first_dropped_file_is_used() {
        let dir = temp_dir("first");
        let first = dir.join("First.exe");
        let second = dir.join("Second.exe");
        std::fs::write(&first, b"MZ").unwrap();
        std::fs::write(&second, b"MZ").unwrap();
        assert_eq!(resolve(&[first, second]).unwrap().title, "First");
        std::fs::remove_dir_all(dir).ok();
    }
}
