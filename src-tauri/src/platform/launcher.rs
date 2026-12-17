//! Opens applications, files and URLs with the default system handler.

use std::process::Command;

/// Starts `target` without waiting for it. `target` may be an executable, a
/// shortcut, a folder or a URL.
pub fn open(target: &str) -> std::io::Result<()> {
    let mut command = platform_command(target);
    // The launched application must not inherit this process's streams: it
    // would keep them open and block anything waiting on them.
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command.spawn().map(|_| ())
}

#[cfg(target_os = "windows")]
fn platform_command(target: &str) -> Command {
    // `start` resolves shortcuts, folders and URLs the same way Explorer does.
    // The empty first argument is the console title, which must always be present.
    let mut command = Command::new("cmd");
    command.args(["/C", "start", "", target]);
    command
}

#[cfg(target_os = "macos")]
fn platform_command(target: &str) -> Command {
    let mut command = Command::new("open");
    command.arg(target);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_opens_through_the_shell() {
        let command = platform_command(r"C:\Program Files\My App\app.exe");
        let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().to_string()).collect();
        assert_eq!(args, vec!["/C", "start", "", r"C:\Program Files\My App\app.exe"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_opens_with_the_open_command() {
        let command = platform_command("/Applications/Safari.app");
        assert_eq!(command.get_program().to_string_lossy(), "open");
    }
}
