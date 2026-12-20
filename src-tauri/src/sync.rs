//! The layout shared by the owner's computers: one JSON document kept in a
//! private GitHub repository. Each app writes it after a change and reads it
//! back to take the changes made on the other computer.
//!
//! The layout is shared; what belongs to one computer is not. A key that opens
//! a program keeps one program per operating system, and the enhancer's output
//! device and switch stay where they are.

use crate::config::{Action, Button, Config, Theme};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the shared document.
pub const FORMAT: u32 = 1;

/// The operating system of this computer, as the shared document names it.
pub fn this_os() -> &'static str {
    std::env::consts::OS
}

/// The document both computers read and write.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SharedLayout {
    pub format: u32,
    /// When the change was made, in milliseconds since 1970. The newest wins.
    pub updated: u64,
    /// The operating system of the computer that made the change.
    pub machine: String,
    pub theme: Theme,
    #[serde(default)]
    pub tab_names: BTreeMap<String, String>,
    pub keys: Vec<SharedKey>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SharedKey {
    pub tab: String,
    pub slot: usize,
    pub title: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub locked: bool,
    pub action: SharedAction,
}

/// What a key does. A program is given per operating system.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SharedAction {
    Launch { programs: BTreeMap<String, String> },
    Url { url: String },
    VolumeUp,
    VolumeDown,
    Mute,
    Macro { name: String },
}

/// What this computer last agreed with the repository, kept next to the
/// configuration: the stored version, its time and the layout as it was then.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SyncState {
    pub sha: String,
    pub updated: u64,
    /// The layout of this computer when it last pushed or took one, with
    /// `updated` at 0, to tell whether it changed since.
    pub layout: Option<SharedLayout>,
    /// When this computer's layout first differed from `layout`, 0 while it
    /// does not: a change made offline keeps the time it was made.
    #[serde(default)]
    pub changed_at: u64,
}

/// What a sync round does.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// Write this computer's layout to the repository.
    Push,
    /// Take the repository's layout.
    Adopt,
}

/// Decides a sync round: a change on one side only travels to the other; when
/// both sides changed, the change made last wins.
/// A computer that never synced takes the stored layout rather than writing
/// over it with its own.
pub fn decide(state: &SyncState, local: &SharedLayout, remote: Option<(&str, u64)>) -> Step {
    let Some((sha, updated)) = remote else { return Step::Push };
    if state.layout.is_none() {
        return Step::Adopt;
    }
    let local_changed = state.layout.as_ref() != Some(local);
    let remote_changed = sha != state.sha;
    match (local_changed, remote_changed) {
        (false, false) => Step::Nothing,
        (true, false) => Step::Push,
        (false, true) => Step::Adopt,
        (true, true) if state.changed_at >= updated => Step::Push,
        (true, true) => Step::Adopt,
    }
}

/// The shared document for this configuration, as made on `os` at `updated`.
pub fn share(config: &Config, os: &str, updated: u64) -> SharedLayout {
    SharedLayout {
        format: FORMAT,
        updated,
        machine: os.to_string(),
        theme: config.theme,
        tab_names: config.tab_names.clone(),
        keys: config.buttons.iter().map(|button| share_key(button, os)).collect(),
    }
}

fn share_key(button: &Button, os: &str) -> SharedKey {
    let action = match &button.action {
        Action::Launch { target } => {
            let mut programs = button.other_os.clone();
            programs.remove(os);
            if !target.trim().is_empty() {
                programs.insert(os.to_string(), target.clone());
            }
            SharedAction::Launch { programs }
        }
        Action::Url { url } => SharedAction::Url { url: url.clone() },
        Action::VolumeUp => SharedAction::VolumeUp,
        Action::VolumeDown => SharedAction::VolumeDown,
        Action::Mute => SharedAction::Mute,
        Action::Macro { name } => SharedAction::Macro { name: name.clone() },
    };
    SharedKey { tab: button.tab.clone(), slot: button.slot, title: button.title.clone(), favorite: button.favorite, locked: button.locked, action }
}

/// This computer's configuration with the shared layout taken in: keys, tab
/// names and theme come from `shared`; the enhancer stays as it is, since every
/// start resets its boost and curve. A key that keeps its action keeps its
/// pictures.
pub fn adopt(local: &Config, shared: &SharedLayout, os: &str) -> Config {
    let mut config = local.clone();
    config.theme = shared.theme;
    config.tab_names = shared.tab_names.clone();
    config.buttons = shared
        .keys
        .iter()
        .map(|key| {
            let (action, other_os) = match &key.action {
                SharedAction::Launch { programs } => {
                    let mut others = programs.clone();
                    let here = others.remove(os).unwrap_or_default();
                    (Action::Launch { target: here }, others)
                }
                SharedAction::Url { url } => (Action::Url { url: url.clone() }, BTreeMap::new()),
                SharedAction::VolumeUp => (Action::VolumeUp, BTreeMap::new()),
                SharedAction::VolumeDown => (Action::VolumeDown, BTreeMap::new()),
                SharedAction::Mute => (Action::Mute, BTreeMap::new()),
                SharedAction::Macro { name } => (Action::Macro { name: name.clone() }, BTreeMap::new()),
            };
            // Pictures live on each computer: a key that does the same keeps its own.
            let kept = local.button(&key.tab, key.slot).filter(|old| old.action == action);
            Button {
                tab: key.tab.clone(),
                slot: key.slot,
                title: key.title.clone(),
                icon: kept.and_then(|old| old.icon.clone()),
                background: kept.and_then(|old| old.background.clone()),
                favorite: key.favorite,
                locked: key.locked,
                other_os,
                action,
            }
        })
        .collect();
    config.buttons.sort_by_key(|b| (b.tab.clone(), b.slot));
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tab: &str, slot: usize, title: &str, action: Action) -> Button {
        Button { tab: tab.into(), slot, title: title.into(), icon: None, background: None, favorite: false, locked: false, other_os: BTreeMap::new(), action }
    }

    fn windows_layout() -> Config {
        let mut config = Config::default_config();
        let mut chrome = key("internet", 0, "Chrome", Action::Launch { target: r"C:\Program Files\Google\Chrome\chrome.exe".into() });
        chrome.icon = Some("chrome.png".into());
        chrome.favorite = true;
        config.set_button(chrome).unwrap();
        let mut youtube = key("internet", 1, "YouTube", Action::Url { url: "https://youtube.com".into() });
        youtube.background = Some("youtube-bg.png".into());
        config.set_button(youtube).unwrap();
        config.rename_tab("custom1", "Work").unwrap();
        config.theme = Theme::Light;
        config.enhancer.boost = 2.0;
        config.enhancer.preset = "rock".into();
        config.enhancer.enabled = true;
        config.enhancer.output = "{tv}".into();
        config.enhancer.output_name = "Beyond TV".into();
        config
    }

    #[test]
    fn the_shared_document_holds_the_layout_and_names_programs_by_system() {
        let shared = share(&windows_layout(), "windows", 1_000);
        assert_eq!((shared.format, shared.updated, shared.machine.as_str()), (FORMAT, 1_000, "windows"));
        assert_eq!(shared.theme, Theme::Light);
        assert_eq!(shared.tab_names.get("custom1").map(String::as_str), Some("Work"));
        let chrome = shared.keys.iter().find(|k| k.tab == "internet" && k.slot == 0).unwrap();
        assert!(chrome.favorite);
        assert_eq!(
            chrome.action,
            SharedAction::Launch { programs: BTreeMap::from([("windows".to_string(), r"C:\Program Files\Google\Chrome\chrome.exe".to_string())]) }
        );
        // The JSON names no device, no enhancer setting and no picture of this computer.
        let json = serde_json::to_string(&shared).unwrap();
        for private in ["{tv}", "Beyond TV", "chrome.png", "youtube-bg.png", "rock", "boost"] {
            assert!(!json.contains(private), "{private} must stay on this computer: {json}");
        }
    }

    #[test]
    fn the_mac_takes_the_layout_and_keeps_its_own_output() {
        let shared = share(&windows_layout(), "windows", 1_000);
        let mut mac = Config::default_config();
        mac.enhancer.enabled = false;
        mac.enhancer.output = "94".into();
        mac.enhancer.output_name = "Bocinas de MacBook Pro".into();
        let adopted = adopt(&mac, &shared, "macos");
        assert!(adopted.validate().is_ok());
        assert_eq!(adopted.tab_label("custom1"), "Work");
        assert_eq!(adopted.theme, Theme::Light);
        // The whole enhancer stays as this computer has it.
        assert_eq!(adopted.enhancer, mac.enhancer);
        assert_eq!((adopted.enhancer.enabled, adopted.enhancer.output.as_str()), (false, "94"));
        assert_eq!(adopted.enhancer.output_name, "Bocinas de MacBook Pro");
        // The Windows program is kept for Windows; the Mac has none yet.
        let chrome = adopted.button("internet", 0).unwrap();
        assert_eq!(chrome.action, Action::Launch { target: String::new() });
        assert_eq!(chrome.other_os.get("windows").map(String::as_str), Some(r"C:\Program Files\Google\Chrome\chrome.exe"));
        assert!(chrome.favorite);
        assert_eq!(adopted.button("internet", 1).unwrap().action, Action::Url { url: "https://youtube.com".into() });
    }

    #[test]
    fn each_system_keeps_its_program_through_a_round_trip() {
        let shared = share(&windows_layout(), "windows", 1_000);
        let mut mac = adopt(&Config::default_config(), &shared, "macos");
        // The owner sets the Mac program on the key.
        let mut chrome = mac.button("internet", 0).unwrap().clone();
        chrome.action = Action::Launch { target: "/Applications/Google Chrome.app".into() };
        mac.set_button(chrome).unwrap();
        let back = share(&mac, "macos", 2_000);
        let windows = adopt(&windows_layout(), &back, "windows");
        let chrome = windows.button("internet", 0).unwrap();
        assert_eq!(chrome.action, Action::Launch { target: r"C:\Program Files\Google\Chrome\chrome.exe".into() });
        assert_eq!(chrome.other_os.get("macos").map(String::as_str), Some("/Applications/Google Chrome.app"));
        // A key that kept its action keeps its pictures on this computer.
        assert_eq!(chrome.icon.as_deref(), Some("chrome.png"));
        assert_eq!(windows.button("internet", 1).unwrap().background.as_deref(), Some("youtube-bg.png"));
    }

    #[test]
    fn keys_removed_on_the_other_computer_go_away_here() {
        let mut windows = windows_layout();
        let shared_before = share(&windows, "windows", 1_000);
        let mac = adopt(&Config::default_config(), &shared_before, "macos");
        windows.clear_button("internet", 1).unwrap();
        let after = adopt(&mac, &share(&windows, "windows", 2_000), "macos");
        assert!(after.button("internet", 1).is_none());
        assert!(after.button("internet", 0).is_some());
    }

    #[test]
    fn an_old_change_made_offline_does_not_replace_a_newer_one_from_the_other_computer() {
        let layout = share(&windows_layout(), "windows", 0);
        let mut changed = layout.clone();
        changed.tab_names.insert("custom2".into(), "Music".into());
        // Edited here at 10:00 while offline; the Mac pushed at 11:00; back online at 12:00.
        let state = SyncState { sha: "v1".into(), updated: 100, layout: Some(layout), changed_at: 10 };
        assert_eq!(decide(&state, &changed, Some(("v2", 11))), Step::Adopt);
    }

    #[test]
    fn a_change_travels_from_the_side_that_made_it_and_the_newest_wins() {
        let layout = share(&windows_layout(), "windows", 0);
        let mut changed = layout.clone();
        changed.tab_names.insert("custom2".into(), "Music".into());
        // The local change was made at 500.
        let agreed = SyncState { sha: "v1".into(), updated: 100, layout: Some(layout.clone()), changed_at: 500 };
        // Nothing stored yet: this computer writes the first one.
        assert_eq!(decide(&SyncState::default(), &layout, None), Step::Push);
        // Same layout, same version: nothing to do.
        assert_eq!(decide(&agreed, &layout, Some(("v1", 100))), Step::Nothing);
        // Changed here only.
        assert_eq!(decide(&agreed, &changed, Some(("v1", 100))), Step::Push);
        // Changed on the other computer only.
        assert_eq!(decide(&agreed, &layout, Some(("v2", 300))), Step::Adopt);
        // Changed on both: the newest change wins, by when it was made.
        assert_eq!(decide(&agreed, &changed, Some(("v2", 300))), Step::Push);
        assert_eq!(decide(&agreed, &changed, Some(("v2", 900))), Step::Adopt);
        // A first start with a layout already stored takes it.
        assert_eq!(decide(&SyncState::default(), &layout, Some(("v1", 100))), Step::Adopt);
    }

    #[test]
    fn a_key_without_a_program_here_is_valid_only_with_one_elsewhere() {
        let mut config = Config::default_config();
        let mut elsewhere = key("system", 0, "Calculator", Action::Launch { target: String::new() });
        assert!(config.set_button(elsewhere.clone()).is_err(), "no program anywhere");
        elsewhere.other_os.insert("macos".into(), "/System/Applications/Calculator.app".into());
        assert!(config.set_button(elsewhere).is_ok());
    }

    #[test]
    fn a_new_program_keeps_the_ones_of_the_other_systems() {
        let mut config = Config::default_config();
        let mut made_on_mac = key("system", 0, "Calculator", Action::Launch { target: String::new() });
        made_on_mac.other_os.insert("macos".into(), "/System/Applications/Calculator.app".into());
        config.set_button(made_on_mac).unwrap();
        // Dropping or typing the Windows program does not lose the Mac one.
        config.set_button(key("system", 0, "Calculator", Action::Launch { target: "calc.exe".into() })).unwrap();
        let stored = config.button("system", 0).unwrap();
        assert_eq!(stored.other_os.get("macos").map(String::as_str), Some("/System/Applications/Calculator.app"));
        // Fixing its path here keeps it too.
        config.set_button(key("system", 0, "Calculator", Action::Launch { target: r"C:\Windows\calc.exe".into() })).unwrap();
        assert_eq!(config.button("system", 0).unwrap().other_os.len(), 1);
    }

    #[test]
    fn a_different_program_dropped_on_a_key_does_not_keep_the_old_one_of_the_other_system() {
        let mut config = Config::default_config();
        let mut chrome = key("internet", 0, "Chrome", Action::Launch { target: "chrome.exe".into() });
        chrome.other_os.insert("macos".into(), "/Applications/Google Chrome.app".into());
        config.set_button(chrome).unwrap();
        config.set_button(key("internet", 0, "Firefox", Action::Launch { target: "firefox.exe".into() })).unwrap();
        assert!(config.button("internet", 0).unwrap().other_os.is_empty());
    }
}
