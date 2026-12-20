//! Button configuration: the model persisted as TOML and the rules that keep it valid.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Id and default name of every tab, in display order. The custom tabs, the
/// second row of the panel, have no name until the owner gives them one.
pub const TABS: [(&str, &str); 11] = [
    ("home", "Home"),
    ("internet", "Internet"),
    ("system", "System"),
    ("macros", "Macros"),
    ("config", "Config"),
    ("custom1", ""),
    ("custom2", ""),
    ("custom3", ""),
    ("custom4", ""),
    ("custom5", ""),
    ("custom6", ""),
];

/// Id of the tab that gathers the favourite keys of every panel. It holds no
/// keys of its own, so it is not in `TABS`, and it always keeps its name.
pub const FAVORITES_TAB: &str = "favorites";

/// Longest tab name, in characters, so the name fits its tab.
pub const TAB_NAME_MAX: usize = 16;

/// Whether the tab is one of the owner-named tabs of the second row.
pub fn is_custom_tab(id: &str) -> bool {
    id.starts_with("custom")
}

/// Whether the tab may be renamed: every tab but Config, which stays findable,
/// and Favorites, which is not in `TABS`.
fn is_renamable(id: &str) -> bool {
    TABS.iter().any(|(tab, _)| *tab == id && *tab != "config")
}

/// Columns of the Home keys, above the audio knobs.
pub const HOME_COLUMNS: usize = 5;

/// Keys on the Home tab: five columns by two rows.
pub const HOME_SLOTS: usize = HOME_COLUMNS * 2;

/// The first keys of Home are the audio keys, which can never be cleared.
pub const HOME_AUDIO_KEYS: usize = 3;

/// Columns of the key grid on every other tab.
pub const GRID_COLUMNS: usize = 5;

/// Keys on every other tab: a grid of five columns by five rows.
pub const GRID_SLOTS: usize = GRID_COLUMNS * GRID_COLUMNS;

/// Version of the configuration file. Version 1 laid the key tabs out on four
/// columns and version 2 on five; version 3 gives Home five columns too.
pub const SCHEMA: u32 = 3;

/// Columns of the key grid in configuration version 1.
const SCHEMA_1_COLUMNS: usize = 4;

/// Columns of Home up to configuration version 2.
const SCHEMA_2_HOME_COLUMNS: usize = 3;

/// Number of keys the given tab holds.
pub fn slots_for(tab: &str) -> usize {
    if tab == "home" { HOME_SLOTS } else { GRID_SLOTS }
}

/// Colour scheme of the panel.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

pub const CONFIG_FILE: &str = "config.toml";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Launch { target: String },
    Url { url: String },
    VolumeUp,
    VolumeDown,
    Mute,
    Macro { name: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Button {
    pub tab: String,
    pub slot: usize,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Picture covering the whole key: a video thumbnail or an image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Shown on the Favorites tab as well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    /// A locked key cannot be cleared until it is unlocked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// The program this key opens on the owner's other computers, by
    /// operating system (`windows`, `macos`). Kept so a shared layout does not
    /// lose them; a key made elsewhere may have no program on this computer.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub other_os: std::collections::BTreeMap<String, String>,
    pub action: Action,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub schema: u32,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub buttons: Vec<Button>,
    /// Audio enhancer: boost, equaliser preset, balance and output.
    #[serde(default)]
    pub enhancer: crate::dsp::Settings,
    /// Names the owner gave to tabs, by tab id. A tab without one keeps its default.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tab_names: std::collections::BTreeMap<String, String>,
}

#[derive(Debug)]
pub enum ConfigError {
    Io(String),
    Parse(String),
    Invalid(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(msg) => write!(f, "could not access the configuration file: {msg}"),
            ConfigError::Parse(msg) => write!(f, "the configuration file is not valid TOML: {msg}"),
            ConfigError::Invalid(msg) => write!(f, "the configuration is invalid: {msg}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn new() -> Self {
        Config {
            schema: SCHEMA,
            theme: Theme::Dark,
            buttons: Vec::new(),
            enhancer: Default::default(),
            tab_names: Default::default(),
        }
    }

    /// The name a tab shows: the owner's name, else its default (empty for an
    /// unnamed custom tab).
    pub fn tab_label(&self, id: &str) -> String {
        if id == FAVORITES_TAB {
            return "Favorites".to_string();
        }
        if let Some(name) = self.tab_names.get(id) {
            return name.clone();
        }
        TABS.iter().find(|(tab, _)| *tab == id).map_or(String::new(), |(_, label)| label.to_string())
    }

    /// Names a tab. An empty name gives it its default name back.
    pub fn rename_tab(&mut self, id: &str, name: &str) -> Result<(), ConfigError> {
        if !is_renamable(id) {
            return Err(ConfigError::Invalid(format!("the tab {id:?} cannot be renamed")));
        }
        let name = name.trim();
        if name.chars().count() > TAB_NAME_MAX {
            return Err(ConfigError::Invalid(format!("a tab name can have at most {TAB_NAME_MAX} characters")));
        }
        if name.is_empty() {
            self.tab_names.remove(id);
        } else {
            self.tab_names.insert(id.to_string(), name.to_string());
        }
        Ok(())
    }

    /// The default configuration: audio keys on the Home tab, the rest empty.
    pub fn default_config() -> Self {
        let mut config = Config::new();
        for (slot, action) in [Action::VolumeDown, Action::VolumeUp, Action::Mute]
            .into_iter()
            .enumerate()
        {
            config.buttons.push(Button {
                tab: "home".to_string(),
                slot,
                title: action.default_title(),
                icon: None,
                background: None,
                favorite: false,
                locked: false,
                other_os: Default::default(),
                action,
            });
        }
        config
    }

    /// Loads the configuration, returning the default one when the file does not exist yet.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        if !path.exists() {
            return Ok(Config::default_config());
        }
        let raw = fs::read_to_string(path).map_err(|e| ConfigError::Io(e.to_string()))?;
        let mut config: Config = toml::from_str(&raw).map_err(|e| ConfigError::Parse(e.to_string()))?;
        // An earlier build let Favorites be renamed; it keeps its name now.
        config.tab_names.remove(FAVORITES_TAB);
        config.upgrade();
        config.validate()?;
        Ok(config)
    }

    /// Brings a configuration written by an earlier build up to `SCHEMA`. The
    /// grids grew wider, so every key keeps its row and column: the key tabs
    /// went from four columns to five, then Home from three to five.
    fn upgrade(&mut self) {
        let widen = |slot: usize, from: usize, to: usize| (slot / from) * to + slot % from;
        if self.schema == 1 {
            for button in self.buttons.iter_mut().filter(|b| b.tab != "home") {
                button.slot = widen(button.slot, SCHEMA_1_COLUMNS, GRID_COLUMNS);
            }
            self.schema = 2;
        }
        if self.schema == 2 {
            for button in self.buttons.iter_mut().filter(|b| b.tab == "home") {
                button.slot = widen(button.slot, SCHEMA_2_HOME_COLUMNS, HOME_COLUMNS);
            }
            self.schema = 3;
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| ConfigError::Io(e.to_string()))?;
        }
        let raw = toml::to_string_pretty(self).map_err(|e| ConfigError::Io(e.to_string()))?;
        fs::write(path, raw).map_err(|e| ConfigError::Io(e.to_string()))
    }

    pub fn button(&self, tab: &str, slot: usize) -> Option<&Button> {
        self.buttons.iter().find(|b| b.tab == tab && b.slot == slot)
    }

    /// Inserts or replaces a button. The button is validated before being stored.
    /// The same program chosen again, or given its first path here, keeps the
    /// paths it has on the owner's other computers; a different program does not.
    pub fn set_button(&mut self, mut button: Button) -> Result<(), ConfigError> {
        if let (Action::Launch { .. }, Some(previous)) = (&button.action, self.button(&button.tab, button.slot)) {
            if let Action::Launch { target } = &previous.action {
                let same_program = target.trim().is_empty() || previous.title.trim().eq_ignore_ascii_case(button.title.trim());
                if button.other_os.is_empty() && same_program {
                    button.other_os = previous.other_os.clone();
                }
            }
        }
        let mut candidate = self.clone();
        candidate
            .buttons
            .retain(|b| !(b.tab == button.tab && b.slot == button.slot));
        candidate.buttons.push(button);
        candidate.validate()?;
        candidate.buttons.sort_by_key(|b| (b.tab.clone(), b.slot));
        *self = candidate;
        Ok(())
    }

    /// Moves the key at `from` to `to` on the same tab. The keys in between shift
    /// one place towards `from`, so the grid is reordered rather than swapped.
    pub fn move_button(&mut self, tab: &str, from: usize, to: usize) -> Result<(), ConfigError> {
        if !TABS.iter().any(|(id, _)| *id == tab) {
            return Err(ConfigError::Invalid(format!("unknown tab {tab:?}")));
        }
        let slots = slots_for(tab);
        if from >= slots || to >= slots {
            return Err(ConfigError::Invalid(format!("slot out of range 0..{slots}")));
        }
        if self.button(tab, from).is_none() {
            return Err(ConfigError::Invalid(format!("no key at {tab}/{from}")));
        }
        // Lay the tab out as a list of positions, move one entry, and number them again.
        let mut layout: Vec<Option<Button>> = vec![None; slots];
        for button in self.buttons.iter().filter(|b| b.tab == tab) {
            layout[button.slot] = Some(button.clone());
        }
        let moved = layout.remove(from);
        layout.insert(to, moved);

        let mut candidate = self.clone();
        candidate.buttons.retain(|b| b.tab != tab);
        for (slot, button) in layout.into_iter().enumerate() {
            if let Some(mut button) = button {
                button.slot = slot;
                candidate.buttons.push(button);
            }
        }
        candidate.validate()?;
        candidate.buttons.sort_by_key(|b| (b.tab.clone(), b.slot));
        *self = candidate;
        Ok(())
    }

    /// Copies (`keep` true) or moves the key at `from_tab`/`slot` to the first free
    /// key of `to_tab`, returning that key's position.
    pub fn transfer_button(&mut self, from_tab: &str, slot: usize, to_tab: &str, keep: bool) -> Result<usize, ConfigError> {
        if from_tab == to_tab {
            return Err(ConfigError::Invalid("the key is already on that panel".to_string()));
        }
        if !TABS.iter().any(|(id, _)| *id == to_tab) {
            return Err(ConfigError::Invalid(format!("unknown tab {to_tab:?}")));
        }
        let source = self
            .button(from_tab, slot)
            .cloned()
            .ok_or_else(|| ConfigError::Invalid(format!("no key at {from_tab}/{slot}")))?;
        let free = (0..slots_for(to_tab))
            .find(|candidate| self.button(to_tab, *candidate).is_none())
            .ok_or_else(|| ConfigError::Invalid(format!("every key on {to_tab} is in use")))?;

        let mut candidate = self.clone();
        if !keep {
            candidate.clear_button(from_tab, slot)?;
        }
        candidate.set_button(Button { tab: to_tab.to_string(), slot: free, ..source })?;
        *self = candidate;
        Ok(free)
    }

    /// Whether a key must stay: the three audio keys that open Home, and locked keys.
    pub fn is_protected(&self, tab: &str, slot: usize) -> bool {
        (tab == "home" && slot < HOME_AUDIO_KEYS) || self.button(tab, slot).is_some_and(|b| b.locked)
    }

    pub fn clear_button(&mut self, tab: &str, slot: usize) -> Result<(), ConfigError> {
        if self.is_protected(tab, slot) {
            return Err(ConfigError::Invalid("this key is protected; unlock it first".to_string()));
        }
        self.buttons.retain(|b| !(b.tab == tab && b.slot == slot));
        Ok(())
    }

    /// Clears every listed key that is not protected, returning how many were cleared.
    pub fn clear_buttons(&mut self, keys: &[(String, usize)]) -> usize {
        keys.iter().filter(|(tab, slot)| self.button(tab, *slot).is_some() && self.clear_button(tab, *slot).is_ok()).count()
    }

    /// Marks a key as favourite and/or locked.
    pub fn set_flags(&mut self, tab: &str, slot: usize, favorite: bool, locked: bool) -> Result<(), ConfigError> {
        let button = self
            .buttons
            .iter_mut()
            .find(|b| b.tab == tab && b.slot == slot)
            .ok_or_else(|| ConfigError::Invalid(format!("no key at {tab}/{slot}")))?;
        button.favorite = favorite;
        button.locked = locked;
        Ok(())
    }

    /// Favourite keys of every panel, in tab order and then key order.
    pub fn favorites(&self) -> impl Iterator<Item = &Button> {
        let rank = |tab: &str| TABS.iter().position(|(id, _)| *id == tab).unwrap_or(usize::MAX);
        let mut list: Vec<&Button> = self.buttons.iter().filter(|b| b.favorite).collect();
        list.sort_by_key(|b| (rank(&b.tab), b.slot));
        list.into_iter()
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.schema != SCHEMA {
            return Err(ConfigError::Invalid(format!(
                "unsupported schema {} (expected {SCHEMA})",
                self.schema
            )));
        }
        for (id, name) in &self.tab_names {
            let name = name.trim();
            if !is_renamable(id) || name.is_empty() || name.chars().count() > TAB_NAME_MAX {
                return Err(ConfigError::Invalid(format!("tab name {name:?} for {id:?} is not allowed")));
            }
        }
        let mut seen = Vec::new();
        for button in &self.buttons {
            let invalid = |msg: String| ConfigError::Invalid(format!("button {:?}: {msg}", button.title));
            if !TABS.iter().any(|(id, _)| *id == button.tab) {
                return Err(invalid(format!("unknown tab {:?}", button.tab)));
            }
            let slots = slots_for(&button.tab);
            if button.slot >= slots {
                return Err(invalid(format!("slot {} is out of range 0..{slots}", button.slot)));
            }
            if button.title.trim().is_empty() {
                return Err(invalid("title must not be empty".to_string()));
            }
            let key = (button.tab.clone(), button.slot);
            if seen.contains(&key) {
                return Err(invalid(format!("slot {} is assigned twice", button.slot)));
            }
            seen.push(key);
            match &button.action {
                // A key made on another computer may have no program here yet.
                Action::Launch { target } if target.trim().is_empty() && button.other_os.is_empty() => {
                    return Err(invalid("launch target must not be empty".to_string()));
                }
                Action::Url { url } if !url.contains("://") => {
                    return Err(invalid(format!("invalid url {url:?}")));
                }
                Action::Macro { name } if name.trim().is_empty() => {
                    return Err(invalid("macro name must not be empty".to_string()));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Action {
    /// Completes what a person typing by hand usually leaves out: a web address
    /// without `https://` gets it, and surrounding spaces are dropped.
    pub fn normalized(self) -> Action {
        match self {
            Action::Url { url } => {
                let url = url.trim().to_string();
                let url = if url.contains("://") || url.is_empty() { url } else { format!("https://{url}") };
                Action::Url { url }
            }
            Action::Launch { target } => Action::Launch { target: target.trim().trim_matches('"').to_string() },
            other => other,
        }
    }

    pub fn default_title(&self) -> String {
        match self {
            Action::Url { url } => {
                let host = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                let host = host.split('/').next().unwrap_or(host);
                host.strip_prefix("www.").unwrap_or(host).to_string()
            }
            Action::Launch { target } => std::path::Path::new(target)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Open")
                .to_string(),
            Action::VolumeUp => "Volume +".to_string(),
            Action::VolumeDown => "Volume -".to_string(),
            Action::Mute => "Mute".to_string(),
            Action::Macro { .. } => "Macro".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(tab: &str, slot: usize, action: Action) -> Button {
        Button {
            tab: tab.to_string(),
            slot,
            title: action.default_title(),
            icon: None,
            background: None,
            favorite: false,
            locked: false,
            other_os: Default::default(),
            action,
        }
    }

    #[test]
    fn default_config_is_valid_and_has_audio_keys() {
        let config = Config::default_config();
        assert!(config.validate().is_ok());
        assert_eq!(config.button("home", 0).map(|b| &b.action), Some(&Action::VolumeDown));
        assert_eq!(config.button("home", 1).map(|b| &b.action), Some(&Action::VolumeUp));
        assert_eq!(config.button("home", 2).map(|b| &b.action), Some(&Action::Mute));
        assert!(config.button("internet", 0).is_none());
    }

    #[test]
    fn round_trips_through_toml() {
        let mut config = Config::default_config();
        config
            .set_button(button(
                "internet",
                0,
                Action::Launch {
                    target: "C:/Program Files/Google/Chrome/Application/chrome.exe".to_string(),
                },
            ))
            .unwrap();
        config
            .set_button(button("internet", 1, Action::Url { url: "https://example.com".to_string() }))
            .unwrap();

        let raw = toml::to_string_pretty(&config).unwrap();
        assert!(raw.contains("type = \"launch\""), "{raw}");
        let parsed: Config = toml::from_str(&raw).unwrap();
        assert_eq!(parsed, config);
    }

    #[test]
    fn missing_file_yields_default_config() {
        let path = std::env::temp_dir().join("macropad-test-missing/config.toml");
        let config = Config::load(&path).unwrap();
        assert_eq!(config, Config::default_config());
    }

    #[test]
    fn load_reads_what_save_wrote() {
        let dir = std::env::temp_dir().join(format!("macropad-test-{}", std::process::id()));
        let path = dir.join("nested/config.toml");
        let mut config = Config::default_config();
        config
            .set_button(button("system", 5, Action::Launch { target: "/System/Applications/Calculator.app".to_string() }))
            .unwrap();
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn set_button_replaces_existing_slot() {
        let mut config = Config::default_config();
        config
            .set_button(button("internet", 0, Action::Launch { target: "a.exe".to_string() }))
            .unwrap();
        config
            .set_button(Button {
                tab: "internet".to_string(),
                slot: 0,
                title: "Firefox".to_string(),
                icon: None,
                background: None,
                favorite: false,
                locked: false,
                other_os: Default::default(),
                action: Action::Launch { target: "b.exe".to_string() },
            })
            .unwrap();
        let stored = config.button("internet", 0).unwrap();
        assert_eq!(stored.title, "Firefox");
        assert_eq!(config.buttons.iter().filter(|b| b.tab == "internet").count(), 1);
    }

    #[test]
    fn rejects_invalid_buttons() {
        let mut config = Config::default_config();
        let out_of_range = config.set_button(button("internet", GRID_SLOTS, Action::Mute));
        assert!(matches!(out_of_range, Err(ConfigError::Invalid(_))));

        let unknown_tab = config.set_button(button("nope", 0, Action::Mute));
        assert!(unknown_tab.is_err());

        let empty_target = config.set_button(button("internet", 0, Action::Launch { target: " ".to_string() }));
        assert!(empty_target.is_err());

        let bad_url = config.set_button(button("internet", 0, Action::Url { url: "example.com".to_string() }));
        assert!(bad_url.is_err());

        // A rejected button must not alter the configuration.
        assert_eq!(config, Config::default_config());
    }

    #[test]
    fn home_has_ten_keys_and_every_other_tab_a_five_by_five_grid() {
        assert_eq!(slots_for("home"), 10);
        assert_eq!(slots_for("internet"), 25);
        assert_eq!(slots_for("system"), 25);
        let mut config = Config::default_config();
        assert!(config.set_button(button("internet", 24, Action::Mute)).is_ok());
        assert!(config.set_button(button("system", 24, Action::Mute)).is_ok());
        assert!(config.set_button(button("internet", 25, Action::Mute)).is_err());
        assert!(config.set_button(button("home", 9, Action::Mute)).is_ok());
        assert!(config.set_button(button("home", 10, Action::Mute)).is_err());
    }

    #[test]
    fn six_custom_tabs_follow_the_built_in_ones_with_a_full_grid() {
        let custom: Vec<&str> = TABS.iter().map(|(id, _)| *id).filter(|id| is_custom_tab(id)).collect();
        assert_eq!(custom, ["custom1", "custom2", "custom3", "custom4", "custom5", "custom6"]);
        assert_eq!(TABS.iter().position(|(id, _)| *id == "custom1"), Some(5), "after the built-in tabs");
        let mut config = Config::default_config();
        assert!(config.set_button(button("custom6", 24, Action::Mute)).is_ok());
        assert!(config.set_button(button("custom6", 25, Action::Mute)).is_err());
        // Unnamed custom tabs have no label; built-in tabs keep theirs.
        assert_eq!(config.tab_label("custom1"), "");
        assert_eq!(config.tab_label("internet"), "Internet");
        assert_eq!(config.tab_label(FAVORITES_TAB), "Favorites");
    }

    #[test]
    fn tabs_can_be_renamed_and_the_names_are_saved() {
        let mut config = Config::default_config();
        config.rename_tab("custom1", "  Work  ").unwrap();
        config.rename_tab("internet", "Web").unwrap();
        assert_eq!(config.tab_label("custom1"), "Work");
        assert_eq!(config.tab_label("internet"), "Web");
        assert!(config.rename_tab(FAVORITES_TAB, "Stars").is_err(), "Favorites keeps its name");
        assert_eq!(config.tab_label(FAVORITES_TAB), "Favorites");

        let raw = toml::to_string_pretty(&config).unwrap();
        let loaded: Config = toml::from_str(&raw).unwrap();
        assert!(loaded.validate().is_ok());
        assert_eq!(loaded.tab_label("custom1"), "Work");

        // An empty name gives the tab its default name back.
        config.rename_tab("internet", "   ").unwrap();
        assert_eq!(config.tab_label("internet"), "Internet");

        assert!(config.rename_tab("config", "Setup").is_err(), "Config keeps its name");
        assert!(config.rename_tab("nowhere", "X").is_err());
        assert!(config.rename_tab("custom2", &"x".repeat(TAB_NAME_MAX + 1)).is_err());
        assert!(config.rename_tab("custom2", &"ñ".repeat(TAB_NAME_MAX)).is_ok(), "counted in characters");
    }

    #[test]
    fn a_config_without_tab_names_still_loads_and_saves_without_them() {
        let config = Config::default_config();
        let raw = toml::to_string_pretty(&config).unwrap();
        assert!(!raw.contains("tab_names"));
        let loaded: Config = toml::from_str("schema = 3\n").unwrap();
        assert!(loaded.validate().is_ok());
        assert!(toml::from_str::<Config>("schema = 1\n[tab_names]\nnowhere = \"X\"\n").unwrap().validate().is_err());
    }

    #[test]
    fn a_name_given_to_favorites_by_an_earlier_build_is_dropped_on_load() {
        let dir = std::env::temp_dir().join(format!("macropad-favorites-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "schema = 1\n[tab_names]\nfavorites = \"Stars\"\ncustom1 = \"Work\"\n").unwrap();
        let config = Config::load(&path).expect("the config still loads");
        assert_eq!(config.tab_label(FAVORITES_TAB), "Favorites");
        assert_eq!(config.tab_label("custom1"), "Work");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn keys_saved_on_the_four_column_grid_keep_their_row_and_column() {
        let dir = std::env::temp_dir().join(format!("macropad-five-columns-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let key = |tab: &str, slot: usize| format!("[[buttons]]\ntab = \"{tab}\"\nslot = {slot}\ntitle = \"{tab} {slot}\"\n[buttons.action]\ntype = \"mute\"\n");
        let old = format!("schema = 1\n{}{}{}{}", key("internet", 3), key("internet", 5), key("custom2", 15), key("home", 4));
        std::fs::write(&path, old).unwrap();
        let config = Config::load(&path).expect("an earlier config still loads");
        assert_eq!(config.schema, SCHEMA);
        // Row 0 column 3, row 1 column 1 and row 3 column 3 on five columns.
        assert_eq!(config.button("internet", 3).unwrap().title, "internet 3");
        assert_eq!(config.button("internet", 6).unwrap().title, "internet 5");
        assert_eq!(config.button("custom2", 18).unwrap().title, "custom2 15");
        // Home went from three columns to five: row 1 column 1.
        assert_eq!(config.button("home", 6).unwrap().title, "home 4");
        // Saved and loaded again, nothing moves a second time.
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn keys_saved_on_the_three_column_home_keep_their_row_and_column() {
        let dir = std::env::temp_dir().join(format!("macropad-home-five-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let key = |tab: &str, slot: usize| format!("[[buttons]]\ntab = \"{tab}\"\nslot = {slot}\ntitle = \"{tab} {slot}\"\n[buttons.action]\ntype = \"mute\"\n");
        let old = format!("schema = 2\n{}{}{}{}", key("home", 0), key("home", 2), key("home", 3), key("internet", 7));
        std::fs::write(&path, old).unwrap();
        let config = Config::load(&path).expect("a config of the 3 x 2 Home still loads");
        assert_eq!(config.schema, SCHEMA);
        // The audio keys of the first row stay first; the second row moves to slot 5.
        assert_eq!(config.button("home", 0).unwrap().title, "home 0");
        assert_eq!(config.button("home", 2).unwrap().title, "home 2");
        assert_eq!(config.button("home", 5).unwrap().title, "home 3");
        // The other tabs were already five wide.
        assert_eq!(config.button("internet", 7).unwrap().title, "internet 7");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn theme_defaults_to_dark_and_round_trips() {
        let old_file: Config = toml::from_str("schema = 1\n").unwrap();
        assert_eq!(old_file.theme, Theme::Dark);
        assert_eq!(Config::default_config().theme, Theme::Dark);

        let mut config = Config::default_config();
        config.theme = Theme::Light;
        let raw = toml::to_string_pretty(&config).unwrap();
        assert!(raw.contains("theme = \"light\""));
        assert_eq!(toml::from_str::<Config>(&raw).unwrap(), config);

        assert!(toml::from_str::<Config>("schema = 1\ntheme = \"blue\"\n").is_err());
    }

    fn titles(config: &Config, tab: &str) -> Vec<(usize, String)> {
        config.buttons.iter().filter(|b| b.tab == tab).map(|b| (b.slot, b.title.clone())).collect()
    }

    fn three_browsers() -> Config {
        let mut config = Config::default_config();
        for (slot, title) in ["Firefox", "Canary", "Chrome"].iter().enumerate() {
            let mut key = button("internet", slot, Action::Launch { target: format!("{title}.exe") });
            key.title = title.to_string();
            config.set_button(key).unwrap();
        }
        config
    }

    #[test]
    fn moving_a_key_back_shifts_the_ones_in_between_forward() {
        let mut config = three_browsers();
        config.move_button("internet", 2, 0).unwrap();
        assert_eq!(
            titles(&config, "internet"),
            vec![(0, "Chrome".to_string()), (1, "Firefox".to_string()), (2, "Canary".to_string())]
        );
    }

    #[test]
    fn moving_a_key_forward_shifts_the_ones_in_between_back() {
        let mut config = three_browsers();
        config.move_button("internet", 0, 2).unwrap();
        assert_eq!(
            titles(&config, "internet"),
            vec![(0, "Canary".to_string()), (1, "Chrome".to_string()), (2, "Firefox".to_string())]
        );
    }

    #[test]
    fn moving_a_key_onto_an_empty_slot_leaves_the_rest_in_place() {
        let mut config = three_browsers();
        config.move_button("internet", 0, 6).unwrap();
        assert_eq!(
            titles(&config, "internet"),
            vec![(0, "Canary".to_string()), (1, "Chrome".to_string()), (6, "Firefox".to_string())]
        );
        // Other tabs are untouched.
        assert_eq!(titles(&config, "home"), titles(&Config::default_config(), "home"));
    }

    #[test]
    fn invalid_moves_are_rejected_without_changes() {
        let mut config = three_browsers();
        let before = config.clone();
        assert!(config.move_button("internet", 0, GRID_SLOTS).is_err());
        assert!(config.move_button("internet", 9, 0).is_err());
        assert!(config.move_button("nope", 0, 1).is_err());
        assert_eq!(config, before);
        config.move_button("internet", 1, 1).unwrap();
        assert_eq!(config, before);
    }

    #[test]
    fn copying_a_key_to_another_tab_uses_its_first_free_key() {
        let mut config = three_browsers();
        config.set_button(button("system", 0, Action::Mute)).unwrap();
        let slot = config.transfer_button("internet", 2, "system", true).unwrap();
        assert_eq!(slot, 1);
        assert_eq!(config.button("system", 1).unwrap().title, "Chrome");
        assert_eq!(config.button("internet", 2).unwrap().title, "Chrome");
    }

    #[test]
    fn moving_a_key_to_another_tab_frees_its_old_place() {
        let mut config = three_browsers();
        let slot = config.transfer_button("internet", 0, "system", false).unwrap();
        assert_eq!(slot, 0);
        assert_eq!(config.button("system", 0).unwrap().title, "Firefox");
        assert!(config.button("internet", 0).is_none());
        assert_eq!(config.button("internet", 1).unwrap().title, "Canary");
    }

    #[test]
    fn transfers_fail_cleanly_when_impossible() {
        let mut config = three_browsers();
        for slot in 0..HOME_SLOTS {
            config.set_button(button("home", slot, Action::Mute)).unwrap();
        }
        let before = config.clone();
        assert!(config.transfer_button("internet", 0, "home", true).is_err());
        assert!(config.transfer_button("internet", 9, "system", true).is_err());
        assert!(config.transfer_button("internet", 0, "internet", true).is_err());
        assert!(config.transfer_button("internet", 0, "nope", false).is_err());
        assert_eq!(config, before);
    }

    #[test]
    fn locked_keys_and_the_home_audio_keys_cannot_be_cleared() {
        let mut config = three_browsers();
        config.set_flags("internet", 1, false, true).unwrap();
        assert!(config.is_protected("home", 0) && config.is_protected("home", 2));
        assert!(!config.is_protected("home", 3));
        assert!(config.is_protected("internet", 1));
        assert!(config.clear_button("home", 1).is_err());
        assert!(config.clear_button("internet", 1).is_err());
        assert!(config.clear_button("internet", 0).is_ok());
        assert!(config.button("home", 1).is_some() && config.button("internet", 1).is_some());
        assert!(config.button("internet", 0).is_none());
    }

    #[test]
    fn clearing_many_keys_skips_the_protected_ones() {
        let mut config = three_browsers();
        config.set_flags("internet", 2, false, true).unwrap();
        let cleared = config.clear_buttons(&[("internet".into(), 0), ("internet".into(), 2), ("home".into(), 0), ("internet".into(), 1)]);
        assert_eq!(cleared, 2);
        assert!(config.button("internet", 0).is_none() && config.button("internet", 1).is_none());
        assert!(config.button("internet", 2).is_some() && config.button("home", 0).is_some());
    }

    #[test]
    fn favorites_are_listed_across_panels_in_tab_order() {
        let mut config = three_browsers();
        config.set_flags("internet", 2, true, false).unwrap();
        config.set_flags("home", 1, true, false).unwrap();
        config.set_flags("internet", 0, true, false).unwrap();
        let favorites: Vec<(String, usize)> = config.favorites().map(|b| (b.tab.clone(), b.slot)).collect();
        assert_eq!(favorites, vec![("home".into(), 1), ("internet".into(), 0), ("internet".into(), 2)]);
        // Flags survive a save and load, and a missing key cannot be flagged.
        let parsed: Config = toml::from_str(&toml::to_string_pretty(&config).unwrap()).unwrap();
        assert!(parsed.button("internet", 2).unwrap().favorite);
        assert!(config.set_flags("internet", 9, true, false).is_err());
    }

    #[test]
    fn unknown_schema_is_rejected() {
        let raw = "schema = 4\n";
        let result = toml::from_str::<Config>(raw).unwrap().validate();
        assert!(result.is_err());
    }
}
