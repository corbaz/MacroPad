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
    macropad_lib::run();
}
