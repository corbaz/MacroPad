//! MacroPad core: tray, panel window, configuration and system actions.

mod app_close;
mod config;
mod drop_resolve;
mod dsp;
mod platform;
mod remote_file;
mod sync;
mod sync_github;
mod sync_worker;
mod web_preview;

use config::{Action, Button, Config, Theme};
use platform::{AudioDevice, AudioState, PlatformAudio, SystemAudio};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_positioner::{Position, WindowExt};

/// The build version, embedded from the VERSION file at compile time.
pub const VERSION: &str = include_str!("../../VERSION");

/// Checks the real audio output without opening the panel. See `--self-test`.
pub fn audio_self_test() -> String {
    match PlatformAudio::new() {
        Ok(audio) => platform::audio_self_check(&audio).unwrap_or_else(|error| format!("failed: {error}")),
        Err(error) => format!("failed: {error}"),
    }
}

/// Records every source a recording uses and reports what came in. See
/// `--check-recording`.
pub fn recording_check() -> String {
    // The test video goes to the temporary folder, not among the owner's recordings.
    platform::recording_check::run(&std::env::temp_dir())
}

/// Opens `program`, closes it as its key would and closes it again, reporting
/// each step. See `--check-close`.
pub fn close_check(program: &str) -> String {
    let wait = || std::thread::sleep(std::time::Duration::from_secs(4));
    let opened = platform::launcher::open(program).map_err(|e| e.to_string());
    wait();
    let first = platform::closer::close(program).map_err(|e| e.to_string());
    wait();
    let again = platform::closer::close(program).map_err(|e| e.to_string());
    format!("open: {opened:?}\nclose: {first:?}\nclose again: {again:?}")
}

const APP_DIR: &str = "MacroPad";

#[derive(Serialize, Clone)]
struct Tab {
    id: &'static str,
    /// The owner's name for the tab, else its default; empty for an unnamed custom tab.
    label: String,
    /// The name the tab gets back when the owner's name is cleared.
    default_label: &'static str,
    /// One of the owner-named tabs of the second row.
    custom: bool,
    /// Number of keys the tab holds.
    slots: usize,
}

#[derive(Serialize, Clone)]
struct AppState {
    version: &'static str,
    tabs: Vec<Tab>,
    theme: Theme,
    buttons: Vec<Button>,
    /// Icon of each button that has one, keyed by "<tab>/<slot>", as a data URL.
    icons: BTreeMap<String, String>,
    /// Favourite keys of every panel, in display order, for the Favorites tab.
    favorites: Vec<KeyRef>,
    /// Keys that cannot be cleared, as "<tab>/<slot>".
    protected: Vec<String>,
    /// Background picture of each button that has one, keyed like `icons`.
    backgrounds: BTreeMap<String, String>,
    audio: AudioState,
    enhancer: EnhancerState,
    /// Result of the last sync with the owner's other computer.
    sync: String,
    /// Keys whose program can be closed from the key, as "<tab>/<slot>".
    closable: Vec<String>,
}

#[derive(Serialize, Clone, serde::Deserialize)]
struct KeyRef {
    tab: String,
    slot: usize,
}

use config::FAVORITES_TAB;

struct App {
    config_path: PathBuf,
    icons_dir: PathBuf,
    config: Config,
    audio: PlatformAudio,
    /// The running enhancer, while it is on.
    enhancer: Option<platform::enhancer::Enhancer>,
    /// The microphone recording in progress, if any.
    recorder: Option<platform::recorder::Recorder>,
    /// The screen video being recorded, if any.
    screen: Option<platform::screen::ScreenRecorder>,
    /// A finished capture waiting for its name.
    pending: Option<PathBuf>,
}

/// Loads every stored icon as a data URL so the panel can display it directly.
fn load_pictures(app: &App, pick: impl Fn(&Button) -> Option<&String>) -> BTreeMap<String, String> {
    let mut icons = BTreeMap::new();
    for button in &app.config.buttons {
        let Some(file) = pick(button) else { continue };
        if let Ok(png) = std::fs::read(app.icons_dir.join(file)) {
            icons.insert(format!("{}/{}", button.tab, button.slot), platform::icon::data_url(&png));
        }
    }
    icons
}

/// Extracts the icon of a dropped application and stores it, returning its file name.
fn store_icon(app: &App, source: &Path) -> Option<String> {
    let png = platform::icon::extract_png(source).ok()?;
    store_png(app, &png)
}

/// Saves a PNG in the icons folder under its content hash.
fn store_png(app: &App, png: &[u8]) -> Option<String> {
    let name = platform::icon::file_name(&png);
    std::fs::create_dir_all(&app.icons_dir).ok()?;
    std::fs::write(app.icons_dir.join(&name), png).ok()?;
    Some(name)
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

/// The panel's tabs with the owner's names: Favorites follows Home and shows
/// keys of the other panels; the custom tabs come last, as the second row.
fn tab_list(config: &Config) -> Vec<Tab> {
    let tab = |id: &'static str, default_label: &'static str, slots: usize| Tab {
        id,
        label: config.tab_label(id),
        default_label,
        custom: config::is_custom_tab(id),
        slots,
    };
    let mut tabs: Vec<Tab> = config::TABS.iter().map(|(id, label)| tab(id, label, config::slots_for(id))).collect();
    tabs.insert(1, tab(FAVORITES_TAB, "Favorites", config::GRID_SLOTS));
    // Config comes last of all, after the custom panels.
    if let Some(at) = tabs.iter().position(|t| t.id == "config") {
        let config = tabs.remove(at);
        tabs.push(config);
    }
    tabs
}

fn state_of(app: &App) -> Result<AppState, String> {
    let audio = app.audio.state().map_err(|e| format!("audio state unavailable: {e}"))?;
    Ok(AppState {
        version: VERSION,
        tabs: tab_list(&app.config),
        favorites: app.config.favorites().map(|b| KeyRef { tab: b.tab.clone(), slot: b.slot }).collect(),
        protected: app
            .config
            .buttons
            .iter()
            .filter(|b| app.config.is_protected(&b.tab, b.slot))
            .map(|b| format!("{}/{}", b.tab, b.slot))
            .collect(),
        theme: app.config.theme,
        buttons: app.config.buttons.clone(),
        icons: load_pictures(app, |b| b.icon.as_ref()),
        backgrounds: load_pictures(app, |b| b.background.as_ref()),
        enhancer: EnhancerState {
            settings: app.config.enhancer.clone(),
            available: audio.outputs.iter().any(|device| device.name.starts_with(platform::enhancer::CABLE_PLAYBACK)),
            presets: crate::dsp::PRESETS.iter().map(|preset| preset.name).collect(),
            boosts: crate::dsp::BOOST_STEPS.to_vec(),
        },
        audio,
        sync: sync_worker::status(),
        closable: app.config.buttons.iter().filter(|b| closable_program(b).is_some()).map(|b| format!("{}/{}", b.tab, b.slot)).collect(),
    })
}

#[tauri::command]
fn get_state(state: tauri::State<'_, Shared>) -> Result<AppState, String> {
    with_app(state, |app| state_of(app))
}

/// Runs a key. A key made on the other computer whose document is kept there
/// brings a copy of it and opens it here; its program is started over there.
/// That work runs without holding the app state, so the panel stays usable.
/// Returns a note for the owner when something happened on the other computer.
/// A key that opened a window here (a program, a file, a link) puts the panel
/// away so that window shows; a failure keeps it up to show the warning.
#[tauri::command]
async fn press_button(handle: AppHandle, state: tauri::State<'_, Shared>, tab: String, slot: usize) -> Result<Option<String>, String> {
    let shared = state.inner().clone();
    let (here, elsewhere) = {
        let mut app = shared.lock().map_err(|_| "internal state unavailable".to_string())?;
        let here = app.config.button(&tab, slot).is_some_and(|b| opens_a_window_here(&b.action));
        (here, press(&mut app, &tab, slot)?)
    };
    let Some((title, elsewhere)) = elsewhere else {
        if here {
            hide(&handle);
        }
        return Ok(None);
    };
    let document = matches!(elsewhere, remote_file::Elsewhere::Document { .. });
    let result = tauri::async_runtime::spawn_blocking(move || match elsewhere {
        remote_file::Elsewhere::Document { os, path } => {
            let local = remote_file::local_copy(&std::env::temp_dir().join("MacroPad").join("from the other computer"), &path);
            platform::peer::fetch(&remote_file::remote_path(&path), &local)
                .map_err(|e| format!("could not bring \"{title}\" from {}: {e}", remote_file::computer_name(&os)))?;
            platform::launcher::open(&local.to_string_lossy()).map_err(|e| format!("could not open {}: {e}", local.display()))?;
            Ok(None)
        }
        remote_file::Elsewhere::Program { os, path } => {
            let there = remote_file::computer_name(&os);
            let line = remote_file::launch_command(&os, &path).ok_or_else(|| format!("\"{title}\" cannot be started on {there}: {path}"))?;
            platform::peer::run(&line).map_err(|e| format!("could not open \"{title}\" on {there}: {e}"))?;
            Ok(Some(format!("Opened \"{title}\" on {there}")))
        }
        remote_file::Elsewhere::Nothing => Ok(None),
    })
    .await
    .map_err(|e| e.to_string())?;
    // A document brought from the other computer opened here too.
    if document && result.is_ok() {
        hide(&handle);
    }
    result
}

/// Whether a key opens a window on this computer: a program, file or folder of
/// its own, or a link. Sound keys and programs of the other computer do not.
fn opens_a_window_here(action: &Action) -> bool {
    match action {
        Action::Launch { target } => !target.trim().is_empty(),
        Action::Url { .. } => true,
        _ => false,
    }
}

/// The program a key opens that it can also close: the other system and the
/// path there for a program of the other computer, or no system for one here.
fn closable_program(button: &Button) -> Option<(Option<String>, String)> {
    match &button.action {
        Action::Launch { target } if target.trim().is_empty() => match remote_file::elsewhere(&button.other_os) {
            remote_file::Elsewhere::Program { os, path } if app_close::closable(&path) => Some((Some(os), path)),
            _ => None,
        },
        Action::Launch { target } if app_close::closable(target) => Some((None, target.clone())),
        _ => None,
    }
}

/// Closes the program a key opens, on the computer that runs it, and says what
/// happened.
#[tauri::command]
async fn close_app(state: tauri::State<'_, Shared>, tab: String, slot: usize) -> Result<String, String> {
    let (title, program) = {
        let app = state.lock().map_err(|_| "internal state unavailable".to_string())?;
        let button = app.config.button(&tab, slot).ok_or_else(|| format!("no button is assigned to {tab}/{slot}"))?;
        let program = closable_program(button).ok_or_else(|| format!("\"{}\" does not open a program", button.title))?;
        (button.title.clone(), program)
    };
    tauri::async_runtime::spawn_blocking(move || match program {
        (None, path) => match platform::closer::close(&path) {
            Ok(app_close::Outcome::Closed) => Ok(format!("Closed \"{title}\"")),
            Ok(app_close::Outcome::NotRunning) => Ok(format!("\"{title}\" is not open")),
            Err(e) => Err(format!("could not close \"{title}\": {e}")),
        },
        (Some(os), path) => {
            let there = remote_file::computer_name(&os);
            match platform::peer::run(&app_close::remote_command(&os, &path)) {
                Ok(()) => Ok(format!("Closed \"{title}\" on {there}")),
                Err(e) if app_close::not_running(&e.to_string()) => Ok(format!("\"{title}\" is not open on {there}")),
                Err(e) => Err(format!("could not close \"{title}\" on {there}: {e}")),
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Does what a key does here. Returns the title and the document or program
/// of a key whose work happens on the other computer.
fn press(app: &mut App, tab: &str, slot: usize) -> Result<Option<(String, remote_file::Elsewhere)>, String> {
    let button = app
        .config
        .button(tab, slot)
        .cloned()
        .ok_or_else(|| format!("no button is assigned to {tab}/{slot}"))?;
    let done = match &button.action {
        Action::Launch { target } if target.trim().is_empty() => match remote_file::elsewhere(&button.other_os) {
            elsewhere @ (remote_file::Elsewhere::Document { .. } | remote_file::Elsewhere::Program { .. }) => {
                return Ok(Some((button.title, elsewhere)));
            }
            remote_file::Elsewhere::Nothing => {
                Err(format!("\"{}\" has no program on this computer yet: drop one on the key or edit it", button.title))
            }
        },
        Action::Launch { target } | Action::Url { url: target } => {
            platform::launcher::open(target).map_err(|e| format!("could not open {target}: {e}"))
        }
        Action::VolumeUp => platform::step_volume(&app.audio, 1).map_err(|e| e.to_string()),
        Action::VolumeDown => platform::step_volume(&app.audio, -1).map_err(|e| e.to_string()),
        Action::Mute => {
            let muted = app.audio.state().map_err(|e| e.to_string())?.muted;
            app.audio.set_muted(!muted).map_err(|e| e.to_string())
        }
        Action::Macro { name } => Err(format!("macro {name:?} is not configured yet")),
    };
    done.map(|()| None)
}

#[tauri::command]
fn set_button(state: tauri::State<'_, Shared>, button: Button) -> Result<AppState, String> {
    with_app(state, |app| edit_key(app, button))
}

/// Saves a key from the editor, which sends no star or lock: the key keeps the
/// ones it had, which only `set_flags` changes.
fn edit_key(app: &mut App, mut button: Button) -> Result<AppState, String> {
    if let Some(previous) = app.config.button(&button.tab, button.slot) {
        button.favorite = previous.favorite;
        button.locked = previous.locked;
    }
    save_key(app, button)
}

/// Saves a key edited by hand. Fills in what the form may leave out: `https://`
/// on a bare web address, a title, and the icon of a newly chosen application.
fn save_key(app: &mut App, mut button: Button) -> Result<AppState, String> {
    button.action = button.action.normalized();
    if button.title.trim().is_empty() {
        button.title = button.action.default_title();
    }
    let previous = app.config.button(&button.tab, button.slot);
    // An unchanged action keeps its pictures; a new one starts without background.
    button.background = previous.filter(|old| old.action == button.action).and_then(|old| old.background.clone());
    button.icon = match (&button.action, previous) {
        // Same action as before: the key keeps its icon.
        (action, Some(old)) if *action == old.action => old.icon.clone(),
        (Action::Launch { target }, _) => store_icon(app, Path::new(target)),
        _ => None,
    };
    app.config.set_button(button).map_err(|e| e.to_string())?;
    app.config.save(&app.config_path).map_err(|e| e.to_string())?;
    state_of(app)
}

#[tauri::command]
fn clear_button(state: tauri::State<'_, Shared>, tab: String, slot: usize) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.clear_button(&tab, slot).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

/// Programs a key with a link or image dragged from a web browser, then fetches
/// its picture: a video thumbnail or the image as background, else the favicon.
#[tauri::command]
async fn assign_url(state: tauri::State<'_, Shared>, tab: String, slot: usize, url: String) -> Result<AppState, String> {
    let url = drop_resolve::url_from_text(&url).ok_or_else(|| "only web links can be dropped here".to_string())?;
    let shared = state.inner().clone();
    let action = Action::Url { url: url.clone() };
    {
        let mut app = shared.lock().map_err(|_| "internal state unavailable".to_string())?;
        save_key(&mut app, Button { tab: tab.clone(), slot, title: String::new(), icon: None, background: None, favorite: false, locked: false, other_os: Default::default(), action: action.clone() })?;
    }
    // The download runs without holding the state, so the panel stays usable.
    let (preview, name) = tauri::async_runtime::spawn_blocking(move || (web_preview::for_url(&url), web_preview::youtube_channel_name(&url)))
        .await
        .unwrap_or((None, None));
    let mut app = shared.lock().map_err(|_| "internal state unavailable".to_string())?;
    // Skip the picture if the key was changed meanwhile.
    if app.config.button(&tab, slot).map(|b| &b.action) != Some(&action) {
        return state_of(&app);
    }
    apply_channel_name(&mut app, &tab, slot, name);
    apply_preview(&mut app, &tab, slot, preview)
}

/// Names a key after the YouTube channel it opens, unless the owner already
/// gave it a title of their own: only the default one, the site name, is
/// replaced.
fn apply_channel_name(app: &mut App, tab: &str, slot: usize, name: Option<String>) {
    let Some(name) = name else { return };
    let Some(mut button) = app.config.button(tab, slot).cloned() else { return };
    if button.title != button.action.default_title() {
        return;
    }
    button.title = name;
    if app.config.set_button(button).is_ok() {
        let _ = app.config.save(&app.config_path);
    }
}

/// A key of this configuration made on the other computer, without a picture
/// here: its tab, slot, the other system and its program or file there.
fn keys_without_pictures_from_elsewhere(config: &Config) -> Vec<(String, usize, String, String)> {
    config
        .buttons
        .iter()
        .filter(|b| b.icon.is_none() && b.background.is_none())
        .filter(|b| matches!(&b.action, Action::Launch { target } if target.trim().is_empty()))
        .filter_map(|b| b.other_os.iter().find(|(_, path)| !path.trim().is_empty()).map(|(os, path)| (b.tab.clone(), b.slot, os.clone(), path.clone())))
        .collect()
}

/// The pictures (icon, background) the other computer's configuration gives
/// the key that opens `path`: the one in the same place first, else any key
/// with that program or file.
fn their_pictures(theirs: &Config, tab: &str, slot: usize, path: &str) -> (Option<String>, Option<String>) {
    let opens = |b: &&Button| matches!(&b.action, Action::Launch { target } if target == path);
    let key = theirs.button(tab, slot).filter(opens).or_else(|| theirs.buttons.iter().find(opens));
    key.map(|b| (b.icon.clone(), b.background.clone())).unwrap_or_default()
}

/// Keys made on the other computer show the pictures it made for them: the
/// program's icon, a picture's thumbnail. They are read from its configuration
/// and `icons/` over SSH. Runs off the window thread; returns whether a key
/// changed. With the other computer off, nothing changes.
fn fill_pictures_from_other_computer(shared: &Shared) -> bool {
    let Some(wanted) = shared.lock().ok().map(|app| keys_without_pictures_from_elsewhere(&app.config)) else { return false };
    let dir = std::env::temp_dir().join("MacroPad").join(format!("pictures-{}", std::process::id()));
    let mut changed = false;
    let mut systems: Vec<String> = wanted.iter().map(|(_, _, os, _)| os.clone()).collect();
    systems.sort();
    systems.dedup();
    for os in systems {
        let folder = remote_file::app_dir_on(&os);
        let copy = dir.join(format!("config-{os}.toml"));
        if platform::peer::fetch(&format!("{folder}/{}", config::CONFIG_FILE), &copy).is_err() {
            continue;
        }
        let Ok(theirs) = Config::load(&copy) else { continue };
        let bring = |name: Option<String>| {
            let name = name?;
            let local = dir.join(&name);
            platform::peer::fetch(&format!("{folder}/icons/{name}"), &local).ok()?;
            std::fs::read(&local).ok()
        };
        for (tab, slot, _, path) in wanted.iter().filter(|(_, _, key_os, _)| *key_os == os) {
            let (icon, background) = their_pictures(&theirs, tab, *slot, path);
            let (icon, background) = (bring(icon), bring(background));
            if icon.is_none() && background.is_none() {
                continue;
            }
            let Ok(mut app) = shared.lock() else { break };
            let Some(mut button) = app.config.button(tab, *slot).cloned() else { continue };
            // Skip a key that was changed meanwhile.
            let same = button.icon.is_none()
                && button.background.is_none()
                && matches!(&button.action, Action::Launch { target } if target.trim().is_empty())
                && button.other_os.get(&os) == Some(path);
            if !same {
                continue;
            }
            button.icon = icon.and_then(|png| store_png(&app, &png));
            button.background = background.and_then(|png| store_png(&app, &png));
            if app.config.set_button(button).is_ok() {
                let _ = app.config.save(&app.config_path);
                changed = true;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    changed
}

/// Keys of YouTube channels still titled with the site name get the channel's
/// name. Runs off the window thread; returns whether a key changed.
fn fill_channel_names(shared: &Shared) -> bool {
    let unnamed: Vec<(String, usize, Action, String)> = match shared.lock() {
        Ok(app) => app
            .config
            .buttons
            .iter()
            .filter_map(|b| match &b.action {
                Action::Url { url } if web_preview::is_youtube_channel(url) && b.title == b.action.default_title() => {
                    Some((b.tab.clone(), b.slot, b.action.clone(), url.clone()))
                }
                _ => None,
            })
            .collect(),
        Err(_) => return false,
    };
    let mut changed = false;
    for (tab, slot, action, url) in unnamed {
        // The download runs without holding the state.
        let Some(name) = web_preview::youtube_channel_name(&url) else { continue };
        let Ok(mut app) = shared.lock() else { return changed };
        // Skip a key that was changed meanwhile.
        if app.config.button(&tab, slot).map(|b| &b.action) != Some(&action) {
            continue;
        }
        apply_channel_name(&mut app, &tab, slot, Some(name));
        changed = true;
    }
    changed
}

/// Stores a key's picture: as its background or as its icon.
fn apply_preview(app: &mut App, tab: &str, slot: usize, preview: Option<web_preview::Preview>) -> Result<AppState, String> {
    let Some(preview) = preview else { return state_of(app) };
    let Some(mut button) = app.config.button(tab, slot).cloned() else { return state_of(app) };
    match preview {
        web_preview::Preview::Background(png) => {
            button.background = store_png(app, &png);
            button.icon = None;
        }
        web_preview::Preview::Icon(png) => {
            button.icon = store_png(app, &png);
            button.background = None;
        }
        web_preview::Preview::Badged { background, icon } => {
            button.background = store_png(app, &background);
            button.icon = store_png(app, &icon);
        }
    }
    app.config.set_button(button).map_err(|e| e.to_string())?;
    app.config.save(&app.config_path).map_err(|e| e.to_string())?;
    state_of(app)
}

/// Moves a key to another position of its tab, shifting the keys in between.
#[tauri::command]
fn move_button(state: tauri::State<'_, Shared>, tab: String, from: usize, to: usize) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.move_button(&tab, from, to).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

#[tauri::command]
fn set_balance(state: tauri::State<'_, Shared>, balance: i8) -> Result<AudioState, String> {
    with_app(state, |app| {
        app.audio.set_balance(balance).map_err(|e| e.to_string())?;
        app.audio.state().map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn set_mic_volume(state: tauri::State<'_, Shared>, steps: u8) -> Result<AudioState, String> {
    with_app(state, |app| {
        app.audio.set_mic_steps(steps.min(platform::VOLUME_STEPS)).map_err(|e| e.to_string())?;
        app.audio.state().map_err(|e| e.to_string())
    })
}

/// Marks a key as favourite and/or locked.
#[tauri::command]
fn set_flags(state: tauri::State<'_, Shared>, tab: String, slot: usize, favorite: bool, locked: bool) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.set_flags(&tab, slot, favorite, locked).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

#[derive(Serialize)]
struct Cleared {
    state: AppState,
    cleared: usize,
}

/// Clears several keys at once; protected keys are skipped.
#[tauri::command]
fn clear_buttons(state: tauri::State<'_, Shared>, keys: Vec<KeyRef>) -> Result<Cleared, String> {
    with_app(state, |app| {
        let keys: Vec<(String, usize)> = keys.into_iter().map(|key| (key.tab, key.slot)).collect();
        let cleared = app.config.clear_buttons(&keys);
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        Ok(Cleared { state: state_of(app)?, cleared })
    })
}

/// Copies or moves a key to the first free key of another panel.
#[derive(Serialize)]
struct Transferred {
    state: AppState,
    slot: usize,
}

#[tauri::command]
fn transfer_button(state: tauri::State<'_, Shared>, tab: String, slot: usize, to: String, keep: bool) -> Result<Transferred, String> {
    with_app(state, |app| {
        let free = app.config.transfer_button(&tab, slot, &to, keep).map_err(|e| e.to_string())?;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        Ok(Transferred { state: state_of(app)?, slot: free })
    })
}

#[tauri::command]
fn assign_drop(state: tauri::State<'_, Shared>, tab: String, slot: usize, paths: Vec<String>) -> Result<AppState, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    with_app(state, |app| assign_dropped(app, tab, slot, &paths))
}

/// Programs a key from files dropped on it: resolves the launch target, stores
/// the application icon and saves the configuration.
fn assign_dropped(app: &mut App, tab: String, slot: usize, paths: &[PathBuf]) -> Result<AppState, String> {
    let dropped = drop_resolve::resolve(paths).map_err(|e| e.to_string())?;
    // A missing icon is not an error: the key falls back to showing initials.
    let icon = dropped
        .icon_source
        .as_ref()
        .and_then(|source| store_icon(app, source));
    let background = paths
        .first()
        .and_then(|path| web_preview::for_file(path))
        .and_then(|preview| match preview {
            web_preview::Preview::Background(png) => store_png(app, &png),
            web_preview::Preview::Icon(_) => None,
            web_preview::Preview::Badged { background, .. } => store_png(app, &background),
        });
    let button = Button { tab, slot, title: dropped.title, icon, background, favorite: false, locked: false, other_os: Default::default(), action: dropped.action };
    app.config.set_button(button).map_err(|e| e.to_string())?;
    app.config.save(&app.config_path).map_err(|e| e.to_string())?;
    state_of(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_app(tag: &str) -> App {
        let dir = std::env::temp_dir().join(format!("macropad-assign-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        App {
            config_path: dir.join("config.toml"),
            icons_dir: dir.join("icons"),
            config: Config::default_config(),
            audio: PlatformAudio::new().expect("audio service"),
            enhancer: None,
            recorder: None,
            screen: None,
            pending: None,
        }
    }

    #[test]
    fn a_capture_is_saved_under_its_name_and_programs_the_key() {
        let mut app = temp_app("recording");
        let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let mp3 = platform::recorder::encode_mp3(&tone, 48_000, 1).unwrap();
        let save = |app: &App, name: &str| {
            let pending = pending_path(app, "mp3").unwrap();
            std::fs::write(&pending, &mp3).unwrap();
            store_capture(&pending, name).unwrap()
        };
        let first = save(&app, "Cumpleaños");
        let second = save(&app, "Cumpleaños");
        let odd = save(&app, " a/b:c? ");
        let blank = save(&app, "   ");
        assert!(first.ends_with("recordings/Cumpleaños.mp3"), "{first:?}");
        assert!(second.ends_with("recordings/Cumpleaños 2.mp3"), "{second:?}");
        assert!(odd.ends_with("recordings/abc.mp3"), "{odd:?}");
        assert!(blank.ends_with("recordings/Recording.mp3"), "{blank:?}");
        assert!(!pending_path(&app, "mp3").unwrap().exists());
        let state = assign_dropped(&mut app, "internet".into(), 3, &[first.clone()]).unwrap();
        let button = state.buttons.iter().find(|b| b.tab == "internet" && b.slot == 3).unwrap();
        assert_eq!(button.title, "Cumpleaños");
        assert_eq!(button.action, Action::Launch { target: first.to_string_lossy().into_owned() });
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dropping_a_program_programs_the_key_with_its_icon() {
        let mut app = temp_app("exe");
        let notepad = std::env::var("SystemRoot").map(|root| Path::new(&root).join("System32/notepad.exe")).unwrap();
        let result = assign_dropped(&mut app, "internet".to_string(), 0, &[notepad]).unwrap();

        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 0).unwrap();
        assert_eq!(stored.title, "notepad");
        let icon = stored.icon.clone().expect("the key has an icon");
        let png = std::fs::read(app.icons_dir.join(&icon)).unwrap();
        assert_eq!(icon, platform::icon::file_name(&png));
        assert_eq!(&png[..4], b"\x89PNG");
        assert!(result.icons["internet/0"].starts_with("data:image/png;base64,"));

        // The key survives a restart: the saved file loads back with the same content.
        let reloaded = Config::load(&app.config_path).unwrap();
        assert_eq!(reloaded, app.config);
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    fn key(tab: &str, slot: usize, title: &str, action: Action) -> Button {
        Button { tab: tab.to_string(), slot, title: title.to_string(), icon: None, background: None, favorite: false, locked: false, other_os: Default::default(), action }
    }

    #[test]
    fn a_web_address_without_scheme_gets_https_and_a_title() {
        let mut app = temp_app("url");
        let result = save_key(&mut app, key("internet", 3, "", Action::Url { url: "clarin.com".to_string() })).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 3).unwrap();
        assert_eq!(stored.action, Action::Url { url: "https://clarin.com".to_string() });
        assert_eq!(stored.title, "clarin.com");
        assert_eq!(stored.icon, None);
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[test]
    fn volume_keys_need_no_target_and_take_a_default_title() {
        let mut app = temp_app("vol");
        let result = save_key(&mut app, key("system", 0, " ", Action::Mute)).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "system" && b.slot == 0).unwrap();
        assert_eq!(stored.title, "Mute");
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn saving_a_new_application_replaces_the_icon_and_resaving_keeps_it() {
        let mut app = temp_app("relaunch");
        let root = std::env::var("SystemRoot").unwrap();
        let notepad = Path::new(&root).join("System32/notepad.exe").to_string_lossy().to_string();
        let launch = Action::Launch { target: notepad };
        let first = save_key(&mut app, key("system", 1, "Notes", launch.clone())).unwrap();
        let icon = first.buttons.iter().find(|b| b.slot == 1 && b.tab == "system").unwrap().icon.clone();
        assert!(icon.is_some(), "a launched application gets its icon");

        // Renaming the key keeps the icon.
        let renamed = save_key(&mut app, key("system", 1, "Notepad", launch)).unwrap();
        assert_eq!(renamed.buttons.iter().find(|b| b.slot == 1 && b.tab == "system").unwrap().icon, icon);

        // Pointing the key somewhere else drops the old application's icon.
        let web = save_key(&mut app, key("system", 1, "Web", Action::Url { url: "https://clarin.com".to_string() })).unwrap();
        assert_eq!(web.buttons.iter().find(|b| b.slot == 1 && b.tab == "system").unwrap().icon, None);
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    fn png_bytes() -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(40, 30).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn dropping_an_image_file_uses_it_as_the_key_background() {
        let mut app = temp_app("photo");
        let folder = app.icons_dir.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&folder).unwrap();
        let photo = folder.join("Beach.png");
        std::fs::write(&photo, png_bytes()).unwrap();
        let result = assign_dropped(&mut app, "internet".to_string(), 4, &[photo.clone()]).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 4).unwrap();
        assert_eq!(stored.title, "Beach");
        assert_eq!(stored.action, Action::Launch { target: photo.to_string_lossy().to_string() });
        let background = stored.background.clone().expect("the photo is the background");
        assert!(app.icons_dir.join(&background).exists());
        assert!(result.backgrounds["internet/4"].starts_with("data:image/png;base64,"));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn web_previews_set_the_background_or_the_icon() {
        let mut app = temp_app("preview");
        let url = Action::Url { url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string() };
        save_key(&mut app, key("internet", 5, "Video", url.clone())).unwrap();
        let result = apply_preview(&mut app, "internet", 5, Some(web_preview::Preview::Background(png_bytes()))).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 5).unwrap();
        assert!(stored.background.is_some() && stored.icon.is_none());

        let result = apply_preview(&mut app, "internet", 5, Some(web_preview::Preview::Icon(png_bytes()))).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 5).unwrap();
        assert!(stored.icon.is_some() && stored.background.is_none());

        // Saving the same address again keeps the picture; another address drops it.
        let same = save_key(&mut app, key("internet", 5, "Renamed", url)).unwrap();
        assert!(same.buttons.iter().find(|b| b.slot == 5 && b.tab == "internet").unwrap().icon.is_some());
        let other = save_key(&mut app, key("internet", 5, "Other", Action::Url { url: "https://a.com".to_string() })).unwrap();
        let stored = other.buttons.iter().find(|b| b.slot == 5 && b.tab == "internet").unwrap();
        assert!(stored.icon.is_none() && stored.background.is_none());
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[test]
    fn the_tab_bar_has_five_built_in_tabs_then_six_custom_ones_then_config() {
        let mut config = Config::default_config();
        config.rename_tab("custom2", "Work").unwrap();
        config.rename_tab("system", "Tools").unwrap();
        let tabs = tab_list(&config);
        let ids: Vec<&str> = tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["home", "favorites", "internet", "system", "macros", "custom1", "custom2", "custom3", "custom4", "custom5", "custom6", "config"]);
        assert!(tabs[..5].iter().all(|t| !t.custom) && tabs[5..11].iter().all(|t| t.custom && t.slots == 25) && !tabs[11].custom);
        assert_eq!((tabs[3].label.as_str(), tabs[3].default_label), ("Tools", "System"));
        assert_eq!((tabs[6].label.as_str(), tabs[5].label.as_str()), ("Work", ""));
    }

    #[test]
    fn editing_a_key_keeps_its_star_and_lock() {
        let mut app = temp_app("flags");
        let url = Action::Url { url: "https://a.com".to_string() };
        save_key(&mut app, key("internet", 2, "A", url.clone())).unwrap();
        app.config.set_flags("internet", 2, true, true).unwrap();
        // The editor sends the key without its flags.
        let result = edit_key(&mut app, key("internet", 2, "Renamed", Action::Url { url: "https://b.com".to_string() })).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 2).unwrap();
        assert_eq!((stored.title.as_str(), stored.favorite, stored.locked), ("Renamed", true, true));
        // A new key starts without them.
        let result = edit_key(&mut app, key("internet", 3, "New", url)).unwrap();
        let stored = result.buttons.iter().find(|b| b.tab == "internet" && b.slot == 3).unwrap();
        assert!(!stored.favorite && !stored.locked);
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[test]
    fn renaming_a_tab_is_saved_and_reported() {
        let mut app = temp_app("rename");
        let result = rename(&mut app, "custom1", "Música").unwrap();
        assert_eq!(result.tabs.iter().find(|t| t.id == "custom1").unwrap().label, "Música");
        assert_eq!(Config::load(&app.config_path).unwrap().tab_label("custom1"), "Música");
        assert!(rename(&mut app, "config", "X").is_err());
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    fn device(id: &str, name: &str, is_default: bool) -> AudioDevice {
        AudioDevice { id: id.to_string(), name: name.to_string(), is_default }
    }

    #[test]
    fn the_enhancer_routes_through_the_cable_to_the_real_output() {
        // "CABLE Input (VB-Audio Virtual Cable)" on Windows, "BlackHole 2ch" on macOS.
        let cable_name = format!("{} (virtual cable)", platform::enhancer::CABLE_PLAYBACK);
        let outputs = [
            device("cable", &cable_name, false),
            device("headset", "Altavoces (G432 Gaming Headset)", true),
            device("tv", "Beyond TV", false),
        ];
        let mut settings = crate::dsp::Settings { enabled: true, ..Default::default() };
        // No stored output: the current default is used.
        assert_eq!(route(&outputs, &settings).unwrap(), Route { cable: "cable".into(), output: outputs[1].clone() });
        settings.output = "tv".into();
        assert_eq!(route(&outputs, &settings).unwrap().output.id, "tv");
        // The cable itself is never the destination.
        let only_cable = [device("cable", &cable_name, true)];
        assert!(route(&only_cable, &crate::dsp::Settings::default()).is_err());
        assert!(route(&outputs[1..], &settings).is_err());
    }

    #[test]
    fn the_real_output_is_found_by_name_when_its_id_changed() {
        // macOS numbers its devices anew after a restart: the stored id is gone
        // and the cable is the system default.
        let cable_name = format!("{} (virtual cable)", platform::enhancer::CABLE_PLAYBACK);
        let outputs = [device("77", &cable_name, true), device("90", "Teams Audio", false), device("91", "MacBook Speakers", false)];
        let settings = crate::dsp::Settings { enabled: true, output: "1024".into(), output_name: "MacBook Speakers".into(), ..Default::default() };
        assert_eq!(route(&outputs, &settings).unwrap().output.id, "91");
        assert_eq!(real_output(&outputs, &settings).unwrap().id, "91");

        // An id now used by another device does not win over the stored name.
        let reused = crate::dsp::Settings { output: "90".into(), ..settings.clone() };
        assert_eq!(route(&outputs, &reused).unwrap().output.id, "91");

        // Nothing known: the first real output, never silence on the cable.
        let unknown = crate::dsp::Settings { output: "1024".into(), output_name: String::new(), ..settings };
        assert_eq!(route(&outputs, &unknown).unwrap().output.id, "90");
        assert!(real_output(&outputs[..1], &unknown).is_none());
    }

    #[test]
    fn changing_the_preset_keeps_the_output_chosen_in_the_list() {
        // The owner moved the enhanced sound from the earphones to the headset;
        // the panel still holds the earphones' name when it sends Techno.
        let stored = crate::dsp::Settings {
            enabled: true,
            output: "g432".into(),
            output_name: "Altavoces (G432 Gaming Headset)".into(),
            preset: "party".into(),
            ..Default::default()
        };
        let sent = crate::dsp::Settings { output_name: "Auriculares (Redmi AirDots_L)".into(), preset: "techno".into(), ..stored.clone() };
        let applied = requested_enhancer(&stored, sent);
        assert_eq!((applied.output.as_str(), applied.output_name.as_str()), ("g432", "Altavoces (G432 Gaming Headset)"));
        assert_eq!(applied.preset, "techno");

        let outputs = [
            device("cable", &format!("{} (virtual cable)", platform::enhancer::CABLE_PLAYBACK), true),
            device("g432", "Altavoces (G432 Gaming Headset)", false),
            device("redmi", "Auriculares (Redmi AirDots_L)", false),
        ];
        assert_eq!(route(&outputs, &applied).unwrap().output.id, "g432");

        // Turning it on still takes the output the panel names.
        let off = crate::dsp::Settings { enabled: false, ..stored };
        let on = crate::dsp::Settings { enabled: true, output: "redmi".into(), output_name: "Auriculares (Redmi AirDots_L)".into(), ..off.clone() };
        assert_eq!(requested_enhancer(&off, on).output, "redmi");
    }

    #[test]
    fn a_youtube_channel_key_takes_the_channel_name_unless_the_owner_named_it() {
        let mut app = temp_app("channel");
        let url = "https://www.youtube.com/@GentlemanProgrammingVods/featured";
        let key = |slot: usize, title: &str| Button {
            tab: "internet".into(),
            slot,
            title: title.into(),
            icon: None,
            background: None,
            favorite: false,
            locked: false,
            other_os: Default::default(),
            action: Action::Url { url: url.into() },
        };
        app.config.set_button(key(5, "youtube.com")).unwrap();
        app.config.set_button(key(6, "Mis VODs")).unwrap();
        apply_channel_name(&mut app, "internet", 5, Some("Gentleman Programming Vods".into()));
        apply_channel_name(&mut app, "internet", 6, Some("Gentleman Programming Vods".into()));
        apply_channel_name(&mut app, "internet", 7, Some("Nobody".into()));
        assert_eq!(app.config.button("internet", 5).unwrap().title, "Gentleman Programming Vods");
        assert_eq!(app.config.button("internet", 6).unwrap().title, "Mis VODs");
        assert!(app.config.button("internet", 7).is_none());
        // The new title is saved, not only shown.
        assert_eq!(Config::load(&app.config_path).unwrap().button("internet", 5).unwrap().title, "Gentleman Programming Vods");
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[test]
    fn a_document_of_the_other_computer_is_fetched_and_its_program_runs_there() {
        let mut app = temp_app("elsewhere");
        let key = |slot: usize, title: &str, path: &str| Button {
            tab: "system".into(),
            slot,
            title: title.into(),
            icon: None,
            background: None,
            favorite: false,
            locked: false,
            other_os: [("windows".to_string(), path.to_string())].into(),
            action: Action::Launch { target: String::new() },
        };
        let picture = r"C:\Users\Sancho\Pictures\foto.png";
        app.config.set_button(key(3, "Foto", picture)).unwrap();
        app.config.set_button(key(4, "Notepad", r"C:\Windows\System32\notepad.exe")).unwrap();
        let windows = "windows".to_string();
        assert_eq!(
            press(&mut app, "system", 3).unwrap(),
            Some(("Foto".to_string(), remote_file::Elsewhere::Document { os: windows.clone(), path: picture.to_string() }))
        );
        assert_eq!(
            press(&mut app, "system", 4).unwrap(),
            Some(("Notepad".to_string(), remote_file::Elsewhere::Program { os: windows, path: r"C:\Windows\System32\notepad.exe".to_string() }))
        );
        std::fs::remove_dir_all(app.icons_dir.parent().unwrap()).ok();
    }

    #[test]
    fn keys_made_on_the_other_computer_take_the_pictures_it_made() {
        let key = |slot: usize, target: &str, other: Option<&str>, icon: Option<&str>, background: Option<&str>| Button {
            tab: "system".into(),
            slot,
            title: format!("Key {slot}"),
            icon: icon.map(str::to_string),
            background: background.map(str::to_string),
            favorite: false,
            locked: false,
            other_os: other.map(|path| [("windows".to_string(), path.to_string())].into()).unwrap_or_default(),
            action: Action::Launch { target: target.into() },
        };
        let mut here = Config::default_config();
        here.buttons.retain(|b| b.tab != "system");
        let paint = r"C:\Windows\System32\mspaint.exe";
        let photo = r"C:\Users\Sancho\Pictures\foto.png";
        here.buttons.push(key(0, "", Some(paint), None, None));
        here.buttons.push(key(1, "", Some(photo), None, None));
        // Has its own picture, or a program here: left alone.
        here.buttons.push(key(2, "", Some(paint), Some("mine.png"), None));
        here.buttons.push(key(3, "/Applications/Safari.app", Some(paint), None, None));
        let wanted = keys_without_pictures_from_elsewhere(&here);
        assert_eq!(
            wanted,
            vec![("system".to_string(), 0, "windows".to_string(), paint.to_string()), ("system".to_string(), 1, "windows".to_string(), photo.to_string())]
        );

        let mut theirs = Config::default_config();
        theirs.buttons.retain(|b| b.tab != "system");
        theirs.buttons.push(key(0, paint, None, Some("icon-paint.png"), None));
        // The picture key moved on the other computer: found by its file.
        theirs.buttons.push(key(7, photo, None, Some("icon-badge.png"), Some("icon-thumb.png")));
        assert_eq!(their_pictures(&theirs, "system", 0, paint), (Some("icon-paint.png".into()), None));
        assert_eq!(their_pictures(&theirs, "system", 1, photo), (Some("icon-badge.png".into()), Some("icon-thumb.png".into())));
        assert_eq!(their_pictures(&theirs, "system", 4, r"C:\nothing.exe"), (None, None));
    }

    #[test]
    fn a_key_closes_its_program_where_it_runs() {
        let key = |target: &str, other: Option<&str>| Button {
            tab: "system".into(),
            slot: 0,
            title: "Key".into(),
            icon: None,
            background: None,
            favorite: false,
            locked: false,
            other_os: other.map(|path| [("windows".to_string(), path.to_string())].into()).unwrap_or_default(),
            action: Action::Launch { target: target.into() },
        };
        let notepad = r"C:\Windows\notepad.exe";
        assert_eq!(closable_program(&key(notepad, None)), Some((None, notepad.to_string())));
        assert_eq!(closable_program(&key("/Applications/Safari.app", Some(notepad))), Some((None, "/Applications/Safari.app".to_string())));
        assert_eq!(closable_program(&key("", Some(notepad))), Some((Some("windows".to_string()), notepad.to_string())));
        // A document or a folder has no program of its own to close.
        assert_eq!(closable_program(&key("", Some(r"C:\fotos\a.png"))), None);
        assert_eq!(closable_program(&key(r"D:\", None)), None);
        let url = Button { action: Action::Url { url: "https://example.com".into() }, ..key("", None) };
        assert_eq!(closable_program(&url), None);
    }

    #[test]
    fn keys_that_open_a_window_here_put_the_panel_away() {
        assert!(opens_a_window_here(&Action::Launch { target: r"C:\Windows\notepad.exe".into() }));
        assert!(opens_a_window_here(&Action::Url { url: "https://example.com".into() }));
        // A program of the other computer opens over there.
        assert!(!opens_a_window_here(&Action::Launch { target: " ".into() }));
        assert!(!opens_a_window_here(&Action::VolumeUp));
        assert!(!opens_a_window_here(&Action::Mute));
    }

    #[test]
    fn dropping_an_unsupported_file_leaves_the_key_alone() {
        let mut app = temp_app("bad");
        let folder = app.icons_dir.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("gone.txt");
        let before = app.config.clone();
        assert!(assign_dropped(&mut app, "internet".to_string(), 0, &[file]).is_err());
        assert_eq!(app.config, before);
        std::fs::remove_dir_all(&folder).ok();
    }
}

#[tauri::command]
fn set_volume(state: tauri::State<'_, Shared>, steps: u8) -> Result<(), String> {
    with_app(state, |app| platform::set_volume(&app.audio, steps).map_err(|e| e.to_string()))
}

#[tauri::command]
fn set_muted(state: tauri::State<'_, Shared>, muted: bool) -> Result<(), String> {
    with_app(state, |app| app.audio.set_muted(muted).map_err(|e| e.to_string()))
}

#[tauri::command]
fn set_output(state: tauri::State<'_, Shared>, id: String) -> Result<(), String> {
    with_app(state, |app| {
        // While the enhancer runs, the system plays into the cable: the chosen
        // device becomes where the processed sound goes instead.
        if app.config.enhancer.enabled {
            let settings = crate::dsp::Settings { output: id, output_name: String::new(), ..app.config.enhancer.clone() };
            apply_enhancer(app, settings)?;
            // The volume controls the enhanced output now: unmute it too.
            return app.audio.set_muted(false).map_err(|e| e.to_string());
        }
        platform::choose_output(&app.audio, &id).map_err(|e| e.to_string())
    })
}

/// The output whose sound is heard: the enhancer's output while it runs,
/// else the default output.
fn heard_output(app: &App) -> Option<platform::AudioDevice> {
    let outputs = app.audio.state().map(|audio| audio.outputs).unwrap_or_default();
    if app.config.enhancer.enabled {
        outputs.into_iter().find(|d| d.id == app.config.enhancer.output)
    } else {
        outputs.into_iter().find(|d| d.is_default)
    }
}

/// Starts recording the microphone mixed with the sound that is heard, for an
/// empty key.
#[tauri::command]
fn start_recording(state: tauri::State<'_, Shared>) -> Result<(), String> {
    platform::permissions::microphone()?;
    with_app(state, |app| {
        if app.recorder.is_some() || app.screen.is_some() {
            return Err("a recording is already running".into());
        }
        let heard: Vec<platform::AudioDevice> = heard_output(app).into_iter().collect();
        let outputs: Vec<(&str, &str)> = heard.iter().map(|d| (d.id.as_str(), d.name.as_str())).collect();
        app.recorder = Some(platform::recorder::Recorder::start(&outputs).map_err(|e| e.to_string())?);
        Ok(())
    })
}

/// Puts text on the clipboard: the path or address a key opens.
#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)).map_err(|e| format!("could not copy: {e}"))
}

/// The screens a video can record, main one first.
#[tauri::command]
fn list_screens() -> Vec<platform::screen::Screen> {
    platform::screen::screens()
}

/// Starts recording a video of every screen, or of the screen at `screen` in
/// `list_screens`, for an empty key. The sound is the microphone mixed with
/// what is heard, plus the output of that screen when it is another device.
#[tauri::command]
fn start_screen_recording(state: tauri::State<'_, Shared>, screen: Option<usize>) -> Result<(), String> {
    platform::permissions::microphone()?;
    with_app(state, |app| {
        if app.recorder.is_some() || app.screen.is_some() {
            return Err("a recording is already running".into());
        }
        let path = pending_path(app, "mp4").map_err(|e| e.to_string())?;
        let chosen = screen.and_then(|index| platform::screen::screens().into_iter().nth(index));
        let outputs = app.audio.state().map(|audio| audio.outputs).unwrap_or_default();
        // What is heard is always recorded; the chosen screen's own output (a
        // TV playing over its cable) is added when it is another device.
        let mut sources: Vec<platform::AudioDevice> = heard_output(app).into_iter().collect();
        if let Some(own) = chosen.as_ref().and_then(|screen| platform::screen::output_of(screen, &outputs)) {
            if sources.iter().all(|d| d.id != own.id) {
                sources.push(own.clone());
            }
        }
        let sound: Vec<(&str, &str)> = sources.iter().map(|d| (d.id.as_str(), d.name.as_str())).collect();
        let area = chosen.map(|screen| screen.area);
        app.screen = Some(platform::screen::ScreenRecorder::start(&path, area, &sound).map_err(|e| e.to_string())?);
        app.pending = Some(path);
        Ok(())
    })
}

/// Ends the running recording. The file waits for its name in `save_capture`.
#[tauri::command]
async fn stop_recording(state: tauri::State<'_, Shared>) -> Result<(), String> {
    let (recorder, screen) = {
        let mut app = state.lock().map_err(|_| "state unavailable")?;
        (app.recorder.take(), app.screen.take())
    };
    if let Some(screen) = screen {
        return tauri::async_runtime::spawn_blocking(move || screen.stop()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string());
    }
    let recorder = recorder.ok_or("nothing is being recorded")?;
    let mp3 = tauri::async_runtime::spawn_blocking(move || recorder.stop()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let mut app = state.lock().map_err(|_| "state unavailable")?;
    let path = pending_path(&app, "mp3").map_err(|e| e.to_string())?;
    std::fs::write(&path, mp3).map_err(|e| e.to_string())?;
    app.pending = Some(path);
    Ok(())
}

/// Lets the user select a part of the screen, with the panel out of the way.
/// Returns false when the selection was cancelled.
#[tauri::command]
async fn capture_region(app_handle: tauri::AppHandle, state: tauri::State<'_, Shared>) -> Result<bool, String> {
    let path = {
        let app = state.lock().map_err(|_| "state unavailable")?;
        pending_path(&app, "png").map_err(|e| e.to_string())?
    };
    let window = app_handle.get_webview_window("main");
    if let Some(window) = &window {
        let _ = window.hide();
    }
    let target = path.clone();
    let taken = tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        platform::screen::capture_region(&target)
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Some(window) = &window {
        let _ = window.show();
        let _ = window.set_focus();
    }
    if !taken.map_err(|e| e.to_string())? {
        return Ok(false);
    }
    state.lock().map_err(|_| "state unavailable")?.pending = Some(path);
    Ok(true)
}

/// Names the finished capture and programs the key to open it.
#[tauri::command]
fn save_capture(state: tauri::State<'_, Shared>, tab: String, slot: usize, name: String) -> Result<AppState, String> {
    with_app(state, |app| {
        let pending = app.pending.take().ok_or("there is no capture to save")?;
        let path = store_capture(&pending, &name).map_err(|e| e.to_string())?;
        assign_dropped(app, tab, slot, &[path])
    })
}

/// Throws away a capture the user chose not to keep.
#[tauri::command]
fn discard_capture(state: tauri::State<'_, Shared>) -> Result<(), String> {
    with_app(state, |app| {
        if let Some(pending) = app.pending.take() {
            let _ = std::fs::remove_file(pending);
        }
        Ok(())
    })
}

/// Where a capture waits for its name, in the captures folder.
fn pending_path(app: &App, extension: &str) -> std::io::Result<PathBuf> {
    let dir = app.config_path.parent().unwrap_or(Path::new(".")).join("recordings");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!(".pending.{extension}")))
}

/// Gives a waiting capture its name, keeping its extension. Characters files
/// cannot hold are dropped, and a taken name gets a number: `Birthday 2.mp4`.
fn store_capture(pending: &Path, name: &str) -> std::io::Result<PathBuf> {
    let extension = pending.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    let clean: String = name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c) && !c.is_control()).collect();
    let clean = clean.trim().trim_end_matches('.');
    let base = if clean.is_empty() { "Recording" } else { clean };
    let dir = pending.parent().unwrap_or(Path::new("."));
    let path = std::iter::once(dir.join(format!("{base}.{extension}")))
        .chain((2..).map(|n| dir.join(format!("{base} {n}.{extension}"))))
        .find(|path| !path.exists())
        .expect("a free name");
    std::fs::rename(pending, &path)?;
    Ok(path)
}

/// Volume every start begins with.
const START_VOLUME_STEPS: u8 = 4;
/// Microphone volume every start begins with.
const START_MIC_STEPS: u8 = 9;

/// What the panel shows about the enhancer.
#[derive(Serialize, Clone)]
struct EnhancerState {
    settings: crate::dsp::Settings,
    /// Whether the virtual cable is installed, which the enhancer needs.
    available: bool,
    presets: Vec<&'static str>,
    boosts: Vec<f32>,
}

/// Where the enhancer takes and sends the sound.
#[derive(Debug, PartialEq)]
struct Route {
    /// The cable's playback device, made the system default while enhancing.
    cable: String,
    /// The real device the processed sound plays on.
    output: AudioDevice,
}

/// Picks the route: the cable, and the stored output, or else the current
/// default when it is a real device.
fn route(outputs: &[AudioDevice], settings: &crate::dsp::Settings) -> Result<Route, String> {
    let is_cable = |device: &AudioDevice| device.name.starts_with(platform::enhancer::CABLE_PLAYBACK);
    let cable = outputs
        .iter()
        .find(|device| is_cable(device))
        .ok_or_else(|| format!("the virtual cable ({}) is not installed", platform::enhancer::CABLE_PRODUCT))?;
    let output = real_output(outputs, settings).ok_or_else(|| "choose the output the enhanced sound should play on".to_string())?;
    Ok(Route { cable: cable.id.clone(), output: output.clone() })
}

/// The real device the enhanced sound plays on: the stored one, found by id
/// (when its name still matches) or else by name, since macOS numbers its
/// devices anew after a restart; then the default output; then the first real
/// output, so the sound never stays trapped in the cable.
fn real_output<'a>(outputs: &'a [AudioDevice], settings: &crate::dsp::Settings) -> Option<&'a AudioDevice> {
    let real = || outputs.iter().filter(|device| !device.name.starts_with(platform::enhancer::CABLE_PLAYBACK));
    let named = |device: &&AudioDevice| !settings.output_name.is_empty() && device.name == settings.output_name;
    real()
        .find(|device| device.id == settings.output && (settings.output_name.is_empty() || named(device)))
        .or_else(|| real().find(named))
        .or_else(|| real().find(|device| device.is_default))
        .or_else(|| real().next())
}

/// Turns the enhancer on, off or updates it, routing the system sound through
/// the cable while it is on and back to the real output when it is off.
fn apply_enhancer(app: &mut App, settings: crate::dsp::Settings) -> Result<AppState, String> {
    let mut settings = settings.normalized();
    let outputs = app.audio.state().map_err(|e| e.to_string())?.outputs;
    if settings.enabled {
        let route = route(&outputs, &settings)?;
        // Restart when the sound must go to another device than the running one.
        let restart = app.enhancer.is_none() || app.config.enhancer.output != route.output.id;
        settings.output = route.output.id.clone();
        settings.output_name = route.output.name.clone();
        if restart {
            app.enhancer = None;
            app.enhancer = Some(
                platform::enhancer::Enhancer::start(settings.clone(), &route.output.id, &route.output.name).map_err(|e| e.to_string())?,
            );
        } else if let Some(enhancer) = &app.enhancer {
            enhancer.update(settings.clone());
        }
        if app.audio.state().map(|audio| audio.outputs.iter().any(|d| d.id == route.cable && d.is_default)).unwrap_or(false) == false {
            // Move the system volume to the real output, then send the
            // system sound into the cable at full level: the boost works on
            // the whole signal and the volume knob scales the result.
            app.audio.control_output(None);
            let steps = app.audio.state().map(|audio| audio.steps).unwrap_or(5);
            app.audio.control_output(Some(&route.output.id));
            let _ = app.audio.set_steps(steps);
            app.audio.set_default_output(&route.cable).map_err(|e| e.to_string())?;
            app.audio.control_output(None);
            let _ = app.audio.set_steps(platform::VOLUME_STEPS);
            let _ = app.audio.set_muted(false);
        }
        app.audio.control_output(Some(&route.output.id));
    } else if app.enhancer.take().is_some() || app.config.enhancer.enabled {
        app.audio.control_output(None);
        // Give the system its real output back.
        if let Some(output) = real_output(&outputs, &settings) {
            app.audio.set_default_output(&output.id).map_err(|e| e.to_string())?;
        }
    }
    app.config.enhancer = settings;
    app.config.save(&app.config_path).map_err(|e| e.to_string())?;
    state_of(app)
}

#[tauri::command]
fn set_enhancer(state: tauri::State<'_, Shared>, settings: crate::dsp::Settings) -> Result<AppState, String> {
    with_app(state, |app| {
        let settings = requested_enhancer(&app.config.enhancer, settings);
        apply_enhancer(app, settings)
    })
}

/// The panel sends its whole copy of the settings with every change, and its
/// output may be stale: choosing an output goes through `set_output`. While
/// the enhancer runs, a preset, boost or balance change keeps the stored
/// output; turning it on takes the one the panel names.
fn requested_enhancer(stored: &crate::dsp::Settings, sent: crate::dsp::Settings) -> crate::dsp::Settings {
    if stored.enabled && sent.enabled {
        crate::dsp::Settings { output: stored.output.clone(), output_name: stored.output_name.clone(), ..sent }
    } else {
        sent
    }
}

/// Stops the enhancer and returns the system sound to the real output, leaving
/// the stored choice on so the next start resumes it.
fn release_enhancer(app: &mut App) {
    app.audio.control_output(None);
    if app.enhancer.take().is_some() && !app.config.enhancer.output.is_empty() {
        let _ = app.audio.set_default_output(&app.config.enhancer.output);
    }
}

/// Plays a test chime on one output without making it the default.
#[tauri::command]
async fn test_output(id: String, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || platform::sound_test::play_on_output(&id, &name))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Records a few seconds from one microphone and plays them back, without
/// making it the default.
#[tauri::command]
async fn test_input(id: String, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        platform::connect_microphone(&id)?;
        platform::sound_test::record_and_play_back(&id, &name)
    })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Makes the given microphone the system default. A headset microphone the
/// system left disconnected is connected first, off the window thread and
/// without holding the app state, since that takes a second or two.
#[tauri::command]
async fn set_input(state: tauri::State<'_, Shared>, id: String) -> Result<(), String> {
    let wanted = id.clone();
    tauri::async_runtime::spawn_blocking(move || platform::connect_microphone(&wanted))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    with_app(state, |app| app.audio.set_default_input(&id).map_err(|e| e.to_string()))
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    hide(&app);
}

/// Names a tab; an empty name gives it its default name back.
#[tauri::command]
fn rename_tab(state: tauri::State<'_, Shared>, tab: String, name: String) -> Result<AppState, String> {
    with_app(state, |app| rename(app, &tab, &name))
}

fn rename(app: &mut App, tab: &str, name: &str) -> Result<AppState, String> {
    app.config.rename_tab(tab, name).map_err(|e| e.to_string())?;
    app.config.save(&app.config_path).map_err(|e| e.to_string())?;
    state_of(app)
}

/// Switches between the dark and light colour schemes and remembers the choice.
#[tauri::command]
fn set_theme(state: tauri::State<'_, Shared>, theme: Theme) -> Result<AppState, String> {
    with_app(state, |app| {
        app.config.theme = theme;
        app.config.save(&app.config_path).map_err(|e| e.to_string())?;
        state_of(app)
    })
}

/// Closes the panel and ends the process, like Quit in the tray menu.
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn open_config_folder(state: tauri::State<'_, Shared>) -> Result<(), String> {
    let path = state.lock().map_err(|_| "internal state unavailable".to_string())?.config_path.clone();
    let folder = path.parent().ok_or("config folder unavailable")?;
    platform::launcher::open(&folder.to_string_lossy()).map_err(|e| e.to_string())
}

fn show(app: &AppHandle) {
    diagnostics("show");
    // Opening the panel brings in what changed on the other computer.
    sync_worker::sync_now();
    let Some(window) = app.get_webview_window("main") else { return };
    // The first time, the panel opens in the centre of its screen: the TV on
    // Windows, the main screen on macOS. After that it reopens wherever the
    // owner left it, which may be another monitor.
    if !PANEL_PLACED.swap(true, Ordering::Relaxed) {
        place_panel(&window);
    }
    // An accessory app has no Dock icon; it must become regular to take keyboard focus.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let _ = window.show();
    let _ = window.set_focus();
}

/// Centres the panel on the screen it opens on. Where the screens cannot be
/// listed (macOS), the main monitor is used.
fn place_panel(window: &tauri::WebviewWindow) {
    use platform::screen::{centred, panel_screen, screens, Area, PANEL_ON_TV};
    let listed = screens();
    let area = panel_screen(&listed, PANEL_ON_TV).map(|screen| screen.area).or_else(|| {
        let monitor = window.primary_monitor().ok().flatten()?;
        let (position, size) = (monitor.position(), monitor.size());
        Some(Area { x: position.x, y: position.y, width: size.width, height: size.height })
    });
    match (area, window.outer_size()) {
        (Some(area), Ok(size)) => {
            let (x, y) = centred(&area, size.width, size.height);
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        }
        _ => {
            let _ = window.move_window(Position::Center);
        }
    }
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

/// Whether the panel has been placed on screen once already.
static PANEL_PLACED: AtomicBool = AtomicBool::new(false);

/// Where the panel and the pointer were when a drag from the move button began.
static PANEL_DRAG: Mutex<Option<((i32, i32), (f64, f64))>> = Mutex::new(None);

/// Whether the panel must move itself while dragged: the system would only
/// draw an outline, which a frameless panel does not show.
#[tauri::command]
fn panel_moves_itself() -> bool {
    platform::screen::drag_shows_outline()
}

#[tauri::command]
fn panel_drag_start(window: tauri::WebviewWindow) -> Result<(), String> {
    let pointer = window.cursor_position().map_err(|e| e.to_string())?;
    let position = window.outer_position().map_err(|e| e.to_string())?;
    *PANEL_DRAG.lock().map_err(|_| "internal state unavailable".to_string())? = Some(((position.x, position.y), (pointer.x, pointer.y)));
    Ok(())
}

/// Moves the panel after the pointer, from where the drag began.
#[tauri::command]
fn panel_drag_move(window: tauri::WebviewWindow) -> Result<(), String> {
    let Some((start, pointer_start)) = *PANEL_DRAG.lock().map_err(|_| "internal state unavailable".to_string())? else { return Ok(()) };
    let pointer = window.cursor_position().map_err(|e| e.to_string())?;
    let (x, y) = platform::screen::dragged_to(start, pointer_start, (pointer.x, pointer.y));
    window.set_position(tauri::PhysicalPosition::new(x, y)).map_err(|e| e.to_string())
}

#[tauri::command]
fn panel_drag_end() {
    if let Ok(mut drag) = PANEL_DRAG.lock() {
        *drag = None;
    }
}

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
            let icons_dir = dir.join("icons");
            let shared = Arc::new(Mutex::new(App { config_path, icons_dir, config, audio, enhancer: None, recorder: None, screen: None, pending: None }));
            app.manage(shared.clone());
            // Every start begins from the same sound: volume 4, boost 300 %
            // with the Party curve, balance in the middle, microphone 9. Then
            // the enhancer resumes if it was on.
            if let Ok(mut state) = shared.lock() {
                state.config.enhancer = state.config.enhancer.clone().at_start();
                let _ = state.audio.set_mic_steps(START_MIC_STEPS);
                if state.config.enhancer.enabled {
                    let settings = state.config.enhancer.clone();
                    if let Err(error) = apply_enhancer(&mut state, settings) {
                        diagnostics(&format!("enhancer did not resume: {error}"));
                    }
                }
                let _ = platform::set_volume(&state.audio, START_VOLUME_STEPS);
                if !state.config.enhancer.enabled {
                    let _ = state.audio.set_balance(0);
                }
            }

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

            let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("MacroPad")
                .inner_size(780.0, 860.0)
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false);
            if !platform::drop_target::USE_TAURI_HANDLER {
                builder = builder.disable_drag_drop_handler();
            }
            let window = builder.build()?;
            // Our own drop target also accepts links and images dragged from a browser.
            let drops = app.handle().clone();
            let registered = platform::drop_target::install(&window, move |event| {
                let _ = drops.emit(platform::drop_target::DROP_EVENT, event);
            });
            diagnostics(&format!("drop targets: {registered}"));
            // The panel stays open when it loses focus: dragging a shortcut from the
            // desktop takes focus away, and the panel must still be there to receive it.
            // It hides only through its minimize button or the tray icon.

            watch_audio(app.handle().clone(), shared.clone());
            let (names_handle, names_shared) = (app.handle().clone(), shared.clone());
            std::thread::spawn(move || {
                let pictures = fill_pictures_from_other_computer(&names_shared);
                if fill_channel_names(&names_shared) | pictures {
                    let _ = names_handle.emit(sync_worker::STATE_CHANGED_EVENT, ());
                }
            });
            sync_worker::start(app.handle().clone(), shared, dir);
            if std::env::var_os("MACROPAD_SHOW").is_some() {
                show(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            panel_moves_itself,
            panel_drag_start,
            panel_drag_move,
            panel_drag_end,
            press_button,
            close_app,
            set_button,
            clear_button,
            assign_drop,
            assign_url,
            move_button,
            transfer_button,
            set_balance,
            set_enhancer,
            start_recording,
            stop_recording,
            start_screen_recording,
            list_screens,
            copy_text,
            capture_region,
            save_capture,
            discard_capture,
            set_flags,
            rename_tab,
            clear_buttons,
            set_mic_volume,
            set_volume,
            set_muted,
            set_output,
            set_input,
            test_output,
            test_input,
            hide_panel,
            quit_app,
            set_theme,
            open_config_folder
        ])
        .build(tauri::generate_context!())
        .expect("error while building MacroPad")
        .run(|handle, event| {
            // Clicking the Dock icon (or opening the app again) brings the panel back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show(handle);
            }
            // However the app closes, the system sound must not stay in the cable.
            if let tauri::RunEvent::Exit = event {
                if let Some(shared) = handle.try_state::<Shared>() {
                    if let Ok(mut app) = shared.lock() {
                        release_enhancer(&mut app);
                    }
                }
            }
        });
}
