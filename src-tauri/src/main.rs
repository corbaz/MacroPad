// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("MacroPad {}", macropad_lib::VERSION);
        return;
    }
    // `--show` opens the panel on start instead of waiting for a tray click.
    if args.iter().any(|arg| arg == "--show") {
        std::env::set_var("MACROPAD_SHOW", "1");
    }
    // `--self-test <file>` checks the real audio output, writes a report and exits.
    // It exists because some sessions (SSH on macOS) cannot reach the audio hardware.
    if let Some(position) = args.iter().position(|arg| arg == "--self-test") {
        let report = macropad_lib::audio_self_test();
        if let Some(path) = args.get(position + 1) {
            let _ = std::fs::write(path, format!("{report}\n"));
        }
        println!("MacroPad {} audio self-test: {report}", macropad_lib::VERSION);
        if report.starts_with("ok:") { return; }
        std::process::exit(1);
    }
    // `--check-recording <file>` records the microphone, an output and a short
    // screen video from inside the app, writes a report and exits. On macOS it
    // must run as the app (`open MacroPad.app --args --check-recording <file>`)
    // so the app's own permissions apply.
    if let Some(position) = args.iter().position(|arg| arg == "--check-recording") {
        let report = macropad_lib::recording_check();
        if let Some(path) = args.get(position + 1) {
            let _ = std::fs::write(path, format!("{report}\n"));
        }
        println!("MacroPad {} recording check:\n{report}", macropad_lib::VERSION);
        return;
    }
    // `--check-close <program> <file>` opens a program, closes it as its key
    // would, tries again and writes what happened. On macOS it must run as the
    // app (`open MacroPad.app --args --check-close <program> <file>`).
    if let Some(position) = args.iter().position(|arg| arg == "--check-close") {
        let report = args.get(position + 1).map(|program| macropad_lib::close_check(program)).unwrap_or_else(|| "no program given".into());
        if let Some(path) = args.get(position + 2) {
            let _ = std::fs::write(path, format!("{report}\n"));
        }
        println!("MacroPad {} close check:\n{report}", macropad_lib::VERSION);
        return;
    }
    macropad_lib::run();
}
