//! The token of the GitHub CLI (`gh`), so the app reaches the owner's GitHub
//! without storing a secret of its own.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Where `gh` is installed when it is not on the `PATH`: an app opened from
/// the Dock or the Start menu does not get the shell's `PATH`.
#[cfg(windows)]
const INSTALLED: &[&str] = &[r"C:\Program Files\GitHub CLI\gh.exe", r"C:\Program Files (x86)\GitHub CLI\gh.exe"];
#[cfg(target_os = "macos")]
const INSTALLED: &[&str] = &["/opt/homebrew/bin/gh", "/usr/local/bin/gh"];
#[cfg(not(any(windows, target_os = "macos")))]
const INSTALLED: &[&str] = &["/usr/bin/gh", "/usr/local/bin/gh"];

fn gh() -> PathBuf {
    INSTALLED.iter().map(PathBuf::from).find(|path| path.exists()).unwrap_or_else(|| PathBuf::from("gh"))
}

/// The GitHub token `gh` is logged in with.
pub fn token() -> Result<String, String> {
    let mut command = Command::new(gh());
    command.args(["auth", "token"]).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|_| "the GitHub CLI (gh) is not installed".to_string())?;
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || token.is_empty() {
        return Err("the GitHub CLI is not logged in: run `gh auth login`".into());
    }
    Ok(token)
}
