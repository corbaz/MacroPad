//! MacroPad core: tray, panel window, configuration and system actions.

mod config;
mod drop_resolve;
mod platform;

use config::{Action, Button, Config};
use platform::{AudioState, PlatformAudio, SystemAudio};
use serde::Serialize;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_positioner::{Position, WindowExt};

/// The build version, embedded from the VERSION file at compile time.
pub const VERSION: &str = include_str!("../../VERSION");

/// Emitted when an action fails. Payload: the error message.
pub const ERROR_EVENT: &str = "pad://error";

const APP_DIR: &str = "MacroPad";

#[derive(Serialize, Clone)]
struct Tab {
    id: &'static str,
    label: &'static str,
}

#[derive(Serialize, Clone)]
struct AppState {
    version: &'static str,
    tabs: Vec<Tab>,
    slots_per_tab: usize,
    buttons: Vec<Button>,
    audio: AudioState,
}

struct App {
    config_path: PathBuf,
    config: Config,
    audio: PlatformAudio,
}

type Shared = Arc<Mutex<App>>;

fn config_dir() -> io::Result<PathBuf> {
    let base = dirs::config_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "config folder not found"))?;
    Ok(base.join(APP_DIR))
}

/// Runs a function with the app state, reporting errors as strings for the UI.
fn with_app<T>(state: tauri::State<'_, Shared>, work: impl FnOnce(&mut App) -> Result<T, String>) -> Result<T, String> {
    let mut app = state.lock().map_err(|_| "internal state unavailable".to_string())?;
    work(&mut app)
}

fn state_of(app: &App) -> Result<AppState, String> {
    let audio = app.audio.state().map_err(|e| format!("audio state unavailable: {e}"))?;
    Ok(AppState {
        version: VERSION,
        tabs: config::TABS.iter().map(|(id, label)| Tab { id, label }).collect(),
        slots_per_tab: config::SLOTS_PER_TAB,
        buttons: app.config.buttons.clone(),
        audio,
    })
}

#[tauri::command]
fn get_state(state: tauri::State<'_, Shared>) -> Result<AppState, String> {
    with_app(state, |app| state_of(app))
}

#[tauri::command]
fn press_button(state: tauri::State<'_, Shared>, tab: String, slot: usize) -> Result<(), String> {
    with_app(state, |app| {
        let button = app
            .config
            .button(&tab, slot)
            .cloned()
            .ok_or_else(|| format!("no button is assigned to {tab}/{slot}"))?;
        match &button.action {
            Action::Launch { target } | Action::Url { url: target } => {
                platform::launcher::open(target).map_err(|e| format!("could not open {target}: {e}"))
            }
            Action::VolumeUp => {
                let steps = app.audio.state().map_err(|e| e.to_string())?.steps;
                app.audio.set_steps((steps + 1).min(platform::VOLUME_STEPS)).map_err(|e| e.to_string())
            }
            Action::VolumeDown => {
                let steps = app.audio.state().map_err(|e| e.to_string())?.steps;
                app.audio.set_steps(steps.saturating_sub(1)).map_err(|e| e.to_string())
            }
            Action::Mute => {
                let muted = app.audio.state().map_err(|e| e.to_string())?.muted;
                app.audio.set_muted(!muted).map_err(|e| e.to_string())
            }
            Action::Macro { name } => Err(format!("macro {name:?} is not configured yet")),
        }
    })
}

#[tauri::command]
fn set_button(state: tauri::State<'_, Shared>, button: Button) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.set_button(button).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

#[tauri::command]
fn clear_button(state: tauri::State<'_, Shared>, tab: String, slot: usize) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.clear_button(&tab, slot);
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

#[tauri::command]
fn assign_drop(state: tauri::State<'_, Shared>, tab: String, slot: usize, paths: Vec<String>) -> Result<AppState, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    with_app(state, |app| {
        let dropped = drop_resolve::resolve(&paths).map_err(|e| e.to_string())?;
        let button = Button {
            tab,
            slot,
            title: dropped.title,
            icon: None,
            action: dropped.action,
        };
        app.config.set_button(button).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

#[tauri::command]
fn set_volume(state: tauri::State<'_, Shared>, steps: u8) -> Result<(), String> {
    with_app(state, |app| app.audio.set_steps(steps.min(platform::VOLUME_STEPS)).map_err(|e| e.to_string()))
}

#[tauri::command]
fn set_muted(state: tauri::State<'_, Shared>, muted: bool) -> Result<(), String> {
    with_app(state, |app| app.audio.set_muted(muted).map_err(|e| e.to_string()))
}

#[tauri::command]
fn set_output(state: tauri::State<'_, Shared>, id: String) -> Result<(), String> {
    with_app(state, |app| app.audio.set_default_output(&id).map_err(|e| e.to_string()))
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    hide(&app);
}

#[tauri::command]
fn open_config_folder(state: tauri::State<'_, Shared>) -> Result<(), String> {
    let path = state.lock().map_err(|_| "internal state unavailable".to_string())?.config_path.clone();
    let folder = path.parent().ok_or("config folder unavailable")?;
    platform::launcher::open(&folder.to_string_lossy()).map_err(|e| e.to_string())
}

fn show(app: &AppHandle) {
    diagnostics("show");
    let Some(window) = app.get_webview_window("main") else { return };
    PANEL_FOCUSED.store(false, Ordering::Relaxed);
    // Windows keeps the tray at the bottom right; macOS keeps it at the top right.
    let position = if cfg!(target_os = "macos") { Position::TrayRight } else { Position::TrayBottomRight };
    let _ = window.move_window(position);
    // An accessory app has no Dock icon; it must become regular to take keyboard focus.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let _ = window.show();
    let _ = window.set_focus();
}

/// Appends a line to the diagnostics file when MACROPAD_DIAGNOSTICS names one.
fn diagnostics(message: &str) {
    if let Some(path) = std::env::var_os("MACROPAD_DIAGNOSTICS") {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{message}");
        }
    }
}

/// Whether the panel has taken focus since it was last shown. Windows emit a
/// focus-loss event while they are being shown, and that one must not close
/// the panel; only losing a focus it really had does.
static PANEL_FOCUSED: AtomicBool = AtomicBool::new(false);

fn hide(app: &AppHandle) {
    diagnostics("hide");
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

fn toggle(app: &AppHandle) {
    let visible = app.get_webview_window("main").and_then(|w| w.is_visible().ok()).unwrap_or(false);
    if visible { hide(app) } else { show(app) }
}

/// Watches the audio state and notifies the UI when it changes.
fn watch_audio(app: AppHandle, shared: Shared) {
    std::thread::spawn(move || {
        let mut last: Option<AudioState> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let current = shared.lock().ok().and_then(|app| app.audio.state().ok());
            if let Some(current) = current.filter(|c| Some(c) != last.as_ref()) {
                last = Some(current.clone());
                let _ = app.emit(platform::AUDIO_CHANGED_EVENT, current);
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_positioner::init())
        .setup(|app| {
            let dir = config_dir()?;
            let config_path = dir.join(config::CONFIG_FILE);
            let config = Config::load(&config_path).map_err(io::Error::other)?;
            let audio = PlatformAudio::new().map_err(io::Error::other)?;
            let shared = Arc::new(Mutex::new(App { config_path, config, audio }));
            app.manage(shared.clone());

            let show_item = MenuItem::with_id(app, "show", "Show panel", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("application icon missing"))
                .tooltip(format!("MacroPad {VERSION}"))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        toggle(tray.app_handle());
                    }
                })
                .build(app)?;

            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("MacroPad")
                .inner_size(760.0, 664.0)
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .build()?;
            let handle = app.handle().clone();
            window.on_window_event(move |event| {
                match event {
                    // A panel that floats over the desktop closes when it loses focus.
                    // Drag and drop events are forwarded to the UI by Tauri itself.
                    WindowEvent::Focused(true) => {
                        diagnostics("focused");
                        PANEL_FOCUSED.store(true, Ordering::Relaxed)
                    }
                    WindowEvent::Focused(false) => {
                        diagnostics("unfocused");
                        // Focus may have moved into the panel's own content.
                        if PANEL_FOCUSED.swap(false, Ordering::Relaxed) && !platform::app_is_foreground() {
                            hide(&handle);
                        }
                    }
                    WindowEvent::Focused(false) => {
                        if PANEL_FOCUSED.swap(false, Ordering::Relaxed) {
                            hide(&handle);
                        }
                    }
                    _ => {}
                }
            });

            watch_audio(app.handle().clone(), shared);
            if std::env::var_os("MACROPAD_SHOW").is_some() {
                show(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            press_button,
            set_button,
            clear_button,
            assign_drop,
            set_volume,
            set_muted,
            set_output,
            hide_panel,
            open_config_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running MacroPad");
}
