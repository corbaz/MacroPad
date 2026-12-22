//! Keeps this computer's layout and the shared one in step. A background
//! thread looks for a local change every few seconds and pushes it; it reads
//! the repository once a minute, at start and whenever the panel opens, and
//! takes a newer layout made on the other computer.

use super::{apply_preview, diagnostics, fill_channel_names, fill_pictures_from_other_computer, store_icon, Shared};
use crate::config::Action;
use crate::sync::{self, SharedLayout, Step, SyncState};
use crate::sync_github::GitHub;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

/// File next to the configuration that remembers the last agreed layout.
const STATE_FILE: &str = "sync.json";
/// Copy of the configuration taken just before a shared layout replaces it.
pub const BACKUP_FILE: &str = "config.before-sync.toml";
/// Event telling the panel to reload, after a layout came in.
pub const STATE_CHANGED_EVENT: &str = "pad://state-changed";
/// Event carrying the new sync status for the footer.
const STATUS_EVENT: &str = "pad://sync-status";

/// How often a local change is looked for, and how often the repository is read.
const LOOK: Duration = Duration::from_secs(3);
const READ: Duration = Duration::from_secs(60);

static NOW: OnceLock<Sender<()>> = OnceLock::new();
static STATUS: Mutex<String> = Mutex::new(String::new());

/// Asks for a sync round now, as when the panel opens.
pub fn sync_now() {
    if let Some(sender) = NOW.get() {
        let _ = sender.send(());
    }
}

/// The last sync result, shown in the panel's footer: empty until the first
/// round, then "Synced" or the reason it failed.
pub fn status() -> String {
    STATUS.lock().map(|status| status.clone()).unwrap_or_default()
}

fn set_status(handle: &AppHandle, text: &str) {
    if let Ok(mut status) = STATUS.lock() {
        if *status == text {
            return;
        }
        *status = text.to_string();
    }
    let _ = handle.emit(STATUS_EVENT, text);
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as u64).unwrap_or(0)
}

/// Starts the sync thread for the configuration in `dir`.
pub fn start(handle: AppHandle, shared: Shared, dir: PathBuf) {
    let (sender, asked) = mpsc::channel();
    let _ = NOW.set(sender);
    std::thread::spawn(move || {
        let state_path = dir.join(STATE_FILE);
        let mut state = load_state(&state_path);
        let mut github: Option<GitHub> = None;
        let mut next_read = Instant::now();
        let mut failing = false;
        loop {
            let now_asked = asked.recv_timeout(LOOK).is_ok();
            // Several opens in a row ask for one round.
            while asked.try_recv().is_ok() {}
            let Some(local) = shared.lock().ok().map(|app| sync::share(&app.config, sync::this_os(), 0)) else { continue };
            let changed_here = state.layout.as_ref() != Some(&local);
            // Remember when the layout started to differ; an undone change forgets it.
            if changed_here != (state.changed_at > 0) {
                state.changed_at = if changed_here { now_ms() } else { 0 };
                save_state(&state_path, &state);
            }
            // After a failure, wait for the next read instead of retrying every few seconds.
            let due = now_asked || Instant::now() >= next_read || (changed_here && !failing);
            if !due {
                continue;
            }
            next_read = Instant::now() + READ;
            match round(&handle, &shared, &mut github, &mut state, local) {
                Ok(()) => {
                    failing = false;
                    set_status(&handle, "Synced");
                    save_state(&state_path, &state);
                }
                Err(error) => {
                    failing = true;
                    github = None;
                    diagnostics(&format!("sync: {error}"));
                    set_status(&handle, &format!("Not synced: {error}"));
                }
            }
        }
    });
}

fn load_state(path: &Path) -> SyncState {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_state(path: &Path, state: &SyncState) {
    if let Ok(json) = serde_json::to_vec_pretty(state) {
        let _ = std::fs::write(path, json);
    }
}

/// One sync round: read the repository, then push, take or leave the layout.
fn round(handle: &AppHandle, shared: &Shared, github: &mut Option<GitHub>, state: &mut SyncState, local: SharedLayout) -> Result<(), String> {
    if github.is_none() {
        *github = Some(GitHub::connect()?);
    }
    let Some(hub) = github.as_ref() else { return Err("GitHub is not connected".into()) };
    let stored = hub.read()?;
    if stored.as_ref().is_some_and(|s| s.layout.format > sync::FORMAT) {
        return Err("the shared layout comes from a newer MacroPad: update this one".into());
    }
    match sync::decide(state, &local, stored.as_ref().map(|s| (s.sha.as_str(), s.layout.updated))) {
        Step::Nothing => Ok(()),
        Step::Push => {
            // The time of the change, so the other computer compares like with like.
            let updated = if state.changed_at > 0 { state.changed_at } else { now_ms() };
            let layout = SharedLayout { updated, ..local.clone() };
            let sha = hub.write(&layout, stored.as_ref().map(|s| s.sha.as_str()))?;
            *state = SyncState { sha, updated, layout: Some(local), changed_at: 0 };
            Ok(())
        }
        Step::Adopt => {
            let Some(stored) = stored else { return Ok(()) };
            let here = {
                let mut app = shared.lock().map_err(|_| "internal state unavailable".to_string())?;
                // A key edited while the repository was being read: decide again next round.
                if sync::share(&app.config, sync::this_os(), 0) != local {
                    return Ok(());
                }
                let adopted = sync::adopt(&app.config, &stored.layout, sync::this_os());
                adopted.validate().map_err(|e| format!("the shared layout is not valid: {e}"))?;
                // The layout it replaces can be put back by hand.
                if let Some(dir) = app.config_path.parent() {
                    let _ = std::fs::copy(&app.config_path, dir.join(BACKUP_FILE));
                }
                adopted.save(&app.config_path).map_err(|e| e.to_string())?;
                app.config = adopted;
                sync::share(&app.config, sync::this_os(), 0)
            };
            *state = SyncState { sha: stored.sha, updated: stored.layout.updated, layout: Some(here), changed_at: 0 };
            let _ = handle.emit(STATE_CHANGED_EVENT, ());
            fill_pictures(shared);
            fill_channel_names(shared);
            fill_pictures_from_other_computer(shared);
            let _ = handle.emit(STATE_CHANGED_EVENT, ());
            Ok(())
        }
    }
}

/// Pictures stay on each computer, so keys that came without one get it here:
/// a web key its page preview, a program key the icon of its program.
fn fill_pictures(shared: &Shared) {
    let missing: Vec<(String, usize, Action)> = match shared.lock() {
        Ok(app) => app
            .config
            .buttons
            .iter()
            .filter(|b| b.icon.is_none() && b.background.is_none())
            .filter(|b| matches!(&b.action, Action::Url { .. }) || matches!(&b.action, Action::Launch { target } if !target.is_empty()))
            .map(|b| (b.tab.clone(), b.slot, b.action.clone()))
            .collect(),
        Err(_) => return,
    };
    for (tab, slot, action) in missing {
        // The download runs without holding the state.
        let preview = match &action {
            Action::Url { url } => crate::web_preview::for_url(url),
            _ => None,
        };
        let Ok(mut app) = shared.lock() else { return };
        // Skip a key that was changed meanwhile.
        if app.config.button(&tab, slot).map(|b| &b.action) != Some(&action) {
            continue;
        }
        match &action {
            Action::Url { .. } => {
                let _ = apply_preview(&mut app, &tab, slot, preview);
            }
            Action::Launch { target } => {
                if let (Some(icon), Some(mut button)) = (store_icon(&app, Path::new(target)), app.config.button(&tab, slot).cloned()) {
                    button.icon = Some(icon);
                    if app.config.set_button(button).is_ok() {
                        let _ = app.config.save(&app.config_path);
                    }
                }
            }
            _ => {}
        }
    }
}
