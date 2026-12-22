//! Closing the program a key opens, on the computer that runs it: this one, or
//! the owner's other computer over SSH. A program is told to close, as when its
//! window is closed, so it can still ask to save its work.

use crate::remote_file::file_name;

/// What a close script reports when the program is not running.
pub const NOT_RUNNING: &str = "MACROPAD_NOT_RUNNING";

/// Files that start a program that can later be closed: a Windows program or
/// its shortcut, a Mac application.
const PROGRAMS: [&str; 3] = ["exe", "lnk", "app"];

/// What closing found.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Closed,
    NotRunning,
}

/// Whether a key opening `path` can close it again.
pub fn closable(path: &str) -> bool {
    let name = file_name(path.trim_end_matches(['/', '\\']));
    name.rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && PROGRAMS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Reads what a close script reported on its error stream.
pub fn not_running(error: &str) -> bool {
    error.contains(NOT_RUNNING)
}

/// PowerShell that closes the program `path` starts on Windows; a shortcut is
/// followed to its program. From an SSH session (`remote`) the program's
/// windows cannot be reached, so a scheduled task in the owner's session
/// closes it and is then removed.
pub fn windows_script(path: &str, remote: bool) -> String {
    let literal = path.replace('\'', "''");
    let close = if remote {
        "$action = New-ScheduledTaskAction -Execute 'taskkill.exe' -Argument \"/IM `\"$name.exe`\"\"\n\
         $owner = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive\n\
         Register-ScheduledTask -TaskName MacroPadClose -Action $action -Principal $owner -Force | Out-Null\n\
         Start-ScheduledTask -TaskName MacroPadClose\n\
         Start-Sleep -Seconds 2\n\
         Unregister-ScheduledTask -TaskName MacroPadClose -Confirm:$false"
    } else {
        "taskkill /IM \"$name.exe\" | Out-Null"
    };
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $ProgressPreference = 'SilentlyContinue'\n\
         try {{\n\
         $target = '{literal}'\n\
         if ($target -like '*.lnk') {{ $target = (New-Object -ComObject WScript.Shell).CreateShortcut($target).TargetPath }}\n\
         $name = [IO.Path]::GetFileNameWithoutExtension($target)\n\
         if (-not $name -or -not (Get-Process -Name $name -ErrorAction SilentlyContinue)) {{ [Console]::Error.WriteLine('{NOT_RUNNING}'); exit 1 }}\n\
         {close}\n\
         }} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}\n"
    )
}

/// The command line that runs a PowerShell script without quoting troubles.
pub fn windows_command(script: &str) -> String {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    format!("powershell -NoProfile -NonInteractive -EncodedCommand {}", crate::sync_github::base64_encode(&utf16))
}

/// The shell command that asks a Mac application to quit, if it is running.
pub fn mac_command(path: &str) -> String {
    let app = format!("application \"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""));
    [
        format!("if {app} is running then"),
        format!("tell {app} to quit"),
        "else".to_string(),
        format!("error \"{NOT_RUNNING}\""),
        "end if".to_string(),
    ]
    .iter()
    .map(|line| format!("-e '{}'", line.replace('\'', "'\\''")))
    .fold("osascript".to_string(), |command, part| format!("{command} {part}"))
}

/// What the computer running `os` is told over SSH to close `path`.
pub fn remote_command(os: &str, path: &str) -> String {
    match os {
        "windows" => windows_command(&windows_script(path, true)),
        _ => mac_command(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starts a real program, closes it and finds it closed; run by hand with
    /// MACROPAD_CLOSE_HERE (a program of this computer) or MACROPAD_PEER_OS and
    /// MACROPAD_PEER_PROGRAM (one of the other computer).
    #[test]
    #[ignore]
    fn closes_a_real_program_here_or_on_the_other_computer() {
        use crate::platform::{closer, launcher, peer};
        let wait = || std::thread::sleep(std::time::Duration::from_secs(4));
        if let Ok(program) = std::env::var("MACROPAD_CLOSE_HERE") {
            launcher::open(&program).unwrap();
            wait();
            assert_eq!(closer::close(&program).unwrap(), Outcome::Closed);
            wait();
            assert_eq!(closer::close(&program).unwrap(), Outcome::NotRunning);
        }
        if let (Ok(os), Ok(program)) = (std::env::var("MACROPAD_PEER_OS"), std::env::var("MACROPAD_PEER_PROGRAM")) {
            peer::run(&crate::remote_file::launch_command(&os, &program).unwrap()).unwrap();
            wait();
            peer::run(&remote_command(&os, &program)).unwrap();
            wait();
            let again = peer::run(&remote_command(&os, &program)).unwrap_err().to_string();
            assert!(not_running(&again), "{again}");
        }
    }

    #[test]
    fn programs_and_their_shortcuts_can_be_closed_but_not_documents() {
        assert!(closable(r"C:\Windows\System32\notepad.exe"));
        assert!(closable(r"C:\Users\Sancho\Desktop\Docker Desktop.lnk"));
        assert!(closable("/Applications/Safari.app"));
        assert!(closable("/Applications/Safari.app/"));
        assert!(!closable(r"C:\Users\Sancho\Pictures\foto.png"));
        assert!(!closable(r"D:\"));
        assert!(!closable("https://example.com"));
        assert!(!closable(""));
    }

    #[test]
    fn windows_closes_the_program_a_shortcut_points_at() {
        let here = windows_script(r"C:\Users\O'Neil\Docker Desktop.lnk", false);
        assert!(here.contains(r"$target = 'C:\Users\O''Neil\Docker Desktop.lnk'"), "{here}");
        assert!(here.contains("CreateShortcut($target).TargetPath"), "{here}");
        assert!(here.contains(NOT_RUNNING), "{here}");
        assert!(here.contains("taskkill /IM \"$name.exe\""), "{here}");
        assert!(!here.contains("ScheduledTask"), "{here}");
        let there = windows_script(r"C:\Windows\notepad.exe", true);
        assert!(there.contains("-UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive"), "{there}");
        assert!(there.contains("} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"), "{there}");
        assert!(there.contains("Unregister-ScheduledTask -TaskName MacroPadClose"), "{there}");
    }

    #[test]
    fn a_powershell_script_travels_encoded() {
        // "a" in UTF-16LE is 61 00, which is YQA= in base64.
        assert_eq!(windows_command("a"), "powershell -NoProfile -NonInteractive -EncodedCommand YQA=");
    }

    #[test]
    fn a_mac_application_is_asked_to_quit_only_when_it_runs() {
        assert_eq!(
            mac_command("/Applications/Rock 'n' Roll.app"),
            "osascript -e 'if application \"/Applications/Rock '\\''n'\\'' Roll.app\" is running then' \
             -e 'tell application \"/Applications/Rock '\\''n'\\'' Roll.app\" to quit' -e 'else' \
             -e 'error \"MACROPAD_NOT_RUNNING\"' -e 'end if'"
        );
        assert!(not_running("execution error: MACROPAD_NOT_RUNNING (-2700)"));
        assert!(!not_running("Connection refused"));
    }
}
