//! Copies a file from the owner's other computer with `scp`, through the SSH
//! host alias the owner set up: `mac` on Windows, `windows` on the Mac.

use std::io::{Error, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};

/// The SSH host of the other computer, as named in `~/.ssh/config`.
#[cfg(windows)]
pub const OTHER_COMPUTER: &str = "mac";
#[cfg(not(windows))]
pub const OTHER_COMPUTER: &str = "windows";

/// The `scp` shipped with the system: an app opened from the Dock or the Start
/// menu does not get the shell's `PATH`.
#[cfg(windows)]
const SCP: &str = r"C:\Windows\System32\OpenSSH\scp.exe";
#[cfg(not(windows))]
const SCP: &str = "/usr/bin/scp";

/// Copies `remote` (a path on the other computer) to `local`.
pub fn fetch(remote: &str, local: &Path) -> std::io::Result<()> {
    if let Some(folder) = local.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let program = if Path::new(SCP).exists() { SCP } else { "scp" };
    let mut command = Command::new(program);
    command
        // Never wait for a password or a question nobody can see.
        .args(["-q", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5"])
        .arg(format!("{OTHER_COMPUTER}:{remote}"))
        .arg(local)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command
        .output()
        .map_err(|e| Error::new(ErrorKind::NotFound, format!("scp is not available: {e}")))?;
    if output.status.success() {
        return Ok(());
    }
    // The last line says why; warnings about the key exchange come first.
    let reason = String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with("**"))
        .last()
        .unwrap_or("the copy failed")
        .trim()
        .to_string();
    Err(Error::new(ErrorKind::Other, reason))
}
