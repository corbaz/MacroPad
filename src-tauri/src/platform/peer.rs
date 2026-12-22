//! Reaches the owner's other computer over SSH, through the host alias the
//! owner set up: `mac` on Windows, `windows` on the Mac. Copies files from it
//! with `scp` and runs commands on it with `ssh`.

use std::io::{Error, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};

/// The SSH host of the other computer, as named in `~/.ssh/config`.
#[cfg(windows)]
pub const OTHER_COMPUTER: &str = "mac";
#[cfg(not(windows))]
pub const OTHER_COMPUTER: &str = "windows";

/// The tools shipped with the system: an app opened from the Dock or the Start
/// menu does not get the shell's `PATH`.
#[cfg(windows)]
const SCP: &str = r"C:\Windows\System32\OpenSSH\scp.exe";
#[cfg(not(windows))]
const SCP: &str = "/usr/bin/scp";
#[cfg(windows)]
const SSH: &str = r"C:\Windows\System32\OpenSSH\ssh.exe";
#[cfg(not(windows))]
const SSH: &str = "/usr/bin/ssh";

/// Never wait for a password or a question nobody can see.
const QUIET: [&str; 4] = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=5"];

/// Copies `remote` (a path on the other computer) to `local`.
pub fn fetch(remote: &str, local: &Path) -> std::io::Result<()> {
    if let Some(folder) = local.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut command = tool(SCP, "scp");
    command.arg("-q").args(QUIET).arg(format!("{OTHER_COMPUTER}:{remote}")).arg(local);
    finish(command, "the copy failed")
}

/// Runs `line` in the other computer's shell.
pub fn run(line: &str) -> std::io::Result<()> {
    let mut command = tool(SSH, "ssh");
    command.args(QUIET).arg(OTHER_COMPUTER).arg(line);
    finish(command, "the other computer refused")
}

fn tool(installed: &str, fallback: &str) -> Command {
    let mut command = Command::new(if Path::new(installed).exists() { installed } else { fallback });
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn finish(mut command: Command, failed: &str) -> std::io::Result<()> {
    let output = command.output().map_err(|e| Error::new(ErrorKind::NotFound, format!("SSH is not available: {e}")))?;
    if output.status.success() {
        return Ok(());
    }
    // The last line says why; warnings about the key exchange come first.
    let reason = String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with("**"))
        .last()
        .unwrap_or(failed)
        .trim()
        .to_string();
    Err(Error::new(ErrorKind::Other, reason))
}
