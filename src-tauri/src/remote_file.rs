//! A key made on the owner's other computer may point at a file kept there.
//! A document (a picture, a PDF, an Office file) is copied over SSH and opened
//! with this computer's own viewer; a program of the other system is started
//! on that computer.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Files that run rather than open: they belong to the system they were made for.
const PROGRAM_EXTENSIONS: [&str; 15] = [
    "exe",
    "msi",
    "bat",
    "cmd",
    "com",
    "scr",
    "lnk",
    "ps1",
    "vbs",
    "appref-ms",
    "app",
    "pkg",
    "dmg",
    "sh",
    "command",
];

/// What a key without a program on this computer can do with the other one's.
#[derive(Debug, PartialEq)]
pub enum Elsewhere {
    /// A document kept on the computer running `os`, at `path`.
    Document { os: String, path: String },
    /// A program (or a folder) of the computer running `os`.
    Program { os: String, path: String },
    /// Nothing is known for any other computer.
    Nothing,
}

/// Reads a key's paths of the other systems (`Button::other_os`).
pub fn elsewhere(other_os: &BTreeMap<String, String>) -> Elsewhere {
    let Some((os, path)) = other_os.iter().find(|(_, path)| !path.trim().is_empty()) else {
        return Elsewhere::Nothing;
    };
    let (os, path) = (os.clone(), path.clone());
    if is_document(&path) {
        Elsewhere::Document { os, path }
    } else {
        Elsewhere::Program { os, path }
    }
}

/// The last part of a path of either system.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// A file with an extension that is not a program. A name without one is
/// taken for a folder or a program.
pub fn is_document(path: &str) -> bool {
    let name = file_name(path);
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            !PROGRAM_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        }
        _ => false,
    }
}

/// The path as `scp` asks the other computer for it: Windows paths with
/// forward slashes, which its SSH server understands.
pub fn remote_path(path: &str) -> String {
    path.replace('\\', "/")
}

/// Where the copy goes: a folder of its own per original path, so two files of
/// the same name do not overwrite each other, keeping the name the viewer shows.
pub fn local_copy(dir: &Path, path: &str) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    dir.join(format!("{:016x}", hasher.finish()))
        .join(file_name(path))
}

/// The app's folder on the computer running `os`, from the owner's home there,
/// as `scp` reaches it: its configuration and its `icons/`.
pub fn app_dir_on(os: &str) -> &'static str {
    match os {
        "windows" => "AppData/Roaming/MacroPad",
        _ => "Library/Application Support/MacroPad",
    }
}

/// What the computer running `os` is told over SSH to start `path` on its
/// screen. `None` for a path that cannot be passed safely.
///
/// A program started from an SSH session on Windows runs where nobody sees it,
/// so a scheduled task starts it in the owner's session and is then removed;
/// its start time has already passed, so it never runs on its own.
pub fn launch_command(os: &str, path: &str) -> Option<String> {
    match os {
        "windows" => {
            // Windows paths never hold quotes; percent signs would expand.
            if path.contains(['"', '%']) || path.trim().is_empty() {
                return None;
            }
            Some(format!(
                "schtasks /create /tn MacroPadOpen /tr \"cmd /c start \\\"\\\" \\\"{path}\\\"\" /sc once /st 00:00 /it /f >nul && \
                 schtasks /run /tn MacroPadOpen >nul && ping -n 3 127.0.0.1 >nul & schtasks /delete /tn MacroPadOpen /f >nul"
            ))
        }
        _ => (!path.trim().is_empty()).then(|| format!("open '{}'", path.replace('\'', "'\\''"))),
    }
}

/// How the owner calls the computer that runs `os`.
pub fn computer_name(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "the Mac",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(os: &str, path: &str) -> BTreeMap<String, String> {
        BTreeMap::from([(os.to_string(), path.to_string())])
    }

    #[test]
    fn documents_of_the_other_computer_open_and_its_programs_do_not() {
        let picture = r"C:\Users\Sancho\Pictures\foto de prueba.PNG";
        assert_eq!(
            elsewhere(&paths("windows", picture)),
            Elsewhere::Document {
                os: "windows".into(),
                path: picture.into()
            }
        );
        for document in [
            "/Users/jucorbaz/Documents/informe.docx",
            "/Users/j/x.pptx",
            "/Users/j/x.xlsx",
            "/Users/j/a b.pdf",
            "/Users/j/foto.jpg",
        ] {
            assert!(
                matches!(
                    elsewhere(&paths("macos", document)),
                    Elsewhere::Document { .. }
                ),
                "{document}"
            );
        }
        for program in [
            r"C:\Windows\System32\notepad.exe",
            r"C:\Users\S\Desktop\Steam.lnk",
            "/Applications/Safari.app",
            r"C:\Users\S\Documents",
            "/Users/j/.profile",
        ] {
            assert!(
                matches!(
                    elsewhere(&paths("windows", program)),
                    Elsewhere::Program { .. }
                ),
                "{program}"
            );
        }
        assert_eq!(elsewhere(&BTreeMap::new()), Elsewhere::Nothing);
        assert_eq!(elsewhere(&paths("windows", "  ")), Elsewhere::Nothing);
    }

    #[test]
    fn the_copy_keeps_the_file_name_in_a_folder_of_its_own() {
        let dir = Path::new("tmp");
        let windows = local_copy(dir, r"C:\Users\Sancho\Pictures\foto de prueba.png");
        assert_eq!(windows.file_name().unwrap(), "foto de prueba.png");
        let mac = local_copy(dir, "/Users/jucorbaz/Pictures/foto de prueba.png");
        assert_eq!(mac.file_name().unwrap(), "foto de prueba.png");
        assert_ne!(windows.parent(), mac.parent());
        assert_eq!(local_copy(dir, "/a/b.pdf"), local_copy(dir, "/a/b.pdf"));
    }

    /// Copies a real file from the other computer; run by hand with
    /// MACROPAD_PEER_FILE (its path there) and MACROPAD_PEER_TEXT (its content).
    #[test]
    #[ignore]
    fn copies_a_real_file_from_the_other_computer() {
        let path = std::env::var("MACROPAD_PEER_FILE").unwrap();
        let dir = std::env::temp_dir().join(format!("macropad-peer-{}", std::process::id()));
        let local = local_copy(&dir, &path);
        crate::platform::peer::fetch(&remote_path(&path), &local).unwrap();
        assert_eq!(std::fs::read_to_string(&local).unwrap().trim(), std::env::var("MACROPAD_PEER_TEXT").unwrap());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn windows_paths_are_asked_for_with_forward_slashes() {
        assert_eq!(
            remote_path(r"C:\Users\Sancho\foto de prueba.png"),
            "C:/Users/Sancho/foto de prueba.png"
        );
        assert_eq!(
            remote_path("/Users/jucorbaz/a.pdf"),
            "/Users/jucorbaz/a.pdf"
        );
    }

    /// Starts a real program on the other computer; run by hand with
    /// MACROPAD_PEER_OS (its system) and MACROPAD_PEER_PROGRAM (its path there).
    #[test]
    #[ignore]
    fn starts_a_real_program_on_the_other_computer() {
        let os = std::env::var("MACROPAD_PEER_OS").unwrap();
        let program = std::env::var("MACROPAD_PEER_PROGRAM").unwrap();
        crate::platform::peer::run(&launch_command(&os, &program).unwrap()).unwrap();
    }

    #[test]
    fn a_program_is_started_on_its_own_computer() {
        let windows = launch_command("windows", r"C:\Program Files\My App\app.exe").unwrap();
        assert!(windows.starts_with("schtasks /create /tn MacroPadOpen "), "{windows}");
        assert!(windows.contains(r#"/tr "cmd /c start \"\" \"C:\Program Files\My App\app.exe\"""#), "{windows}");
        assert!(windows.contains("/it"), "{windows}");
        assert!(windows.ends_with("schtasks /delete /tn MacroPadOpen /f >nul"), "{windows}");
        assert_eq!(launch_command("windows", r#"C:\a"b.exe"#), None);
        assert_eq!(launch_command("windows", r"C:\%TEMP%\x.exe"), None);
        assert_eq!(launch_command("macos", "/Applications/Rock 'n' Roll.app").unwrap(), r"open '/Applications/Rock '\''n'\'' Roll.app'");
        assert_eq!(launch_command("macos", " "), None);
    }

    #[test]
    fn the_app_folder_of_the_other_computer_is_reached_from_its_home() {
        assert_eq!(app_dir_on("windows"), "AppData/Roaming/MacroPad");
        assert_eq!(app_dir_on("macos"), "Library/Application Support/MacroPad");
    }
}
