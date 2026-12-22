//! Closes a program running on this computer, as when its window is closed.

use crate::app_close::Outcome;
use std::io::{Error, ErrorKind};

/// Asks the program `path` starts (a program, its shortcut, an application)
/// to close.
#[cfg(target_os = "windows")]
pub fn close(path: &str) -> std::io::Result<Outcome> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let line = crate::app_close::windows_command(&crate::app_close::windows_script(path, false));
    let mut parts = line.split(' ');
    let program = parts.next().unwrap_or("powershell");
    let output = Command::new(program)
        .args(parts)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if output.status.success() {
        return Ok(Outcome::Closed);
    }
    let error = String::from_utf8_lossy(&output.stderr);
    if crate::app_close::not_running(&error) {
        return Ok(Outcome::NotRunning);
    }
    let reason = error.lines().map(str::trim).filter(|line| !line.is_empty()).next().unwrap_or("it did not close");
    Err(Error::new(ErrorKind::Other, reason.to_string()))
}

/// Asks the running application at `path` to quit. Going through the system's
/// list of running applications needs no permission to control them. That list
/// can lag behind, so each process is checked to be alive.
#[cfg(target_os = "macos")]
#[allow(unused_unsafe)]
pub fn close(path: &str) -> std::io::Result<Outcome> {
    use objc2_app_kit::NSWorkspace;
    let wanted = path.trim_end_matches('/');
    let mut asked = Vec::new();
    let mut refused = false;
    unsafe {
        for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
            let Some(url) = app.bundleURL() else { continue };
            let Some(running) = url.path() else { continue };
            let pid = app.processIdentifier();
            if running.to_string().trim_end_matches('/') != wanted || !alive(pid) {
                continue;
            }
            refused |= !app.terminate();
            asked.push(pid);
        }
    }
    if asked.is_empty() {
        return Ok(Outcome::NotRunning);
    }
    // A refused request may still have gone through: give it a moment.
    if refused {
        for _ in 0..30 {
            if !asked.iter().any(|&pid| alive(pid)) {
                return Ok(Outcome::Closed);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        return Err(Error::new(ErrorKind::Other, "it refused to quit"));
    }
    Ok(Outcome::Closed)
}

#[cfg(target_os = "macos")]
fn alive(pid: i32) -> bool {
    std::process::Command::new("/bin/kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
