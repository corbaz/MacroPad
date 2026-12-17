//! Button configuration: the model persisted as TOML and the rules that keep it valid.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Id and display name of every tab, in display order.
pub const TABS: [(&str, &str); 5] = [
    ("home", "Home"),
    ("internet", "Internet"),
    ("system", "System"),
    ("macros", "Macros"),
    ("config", "Config"),
];

/// Keys per tab. The layout is a grid of three columns by two rows.
pub const SLOTS_PER_TAB: usize = 6;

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
    pub action: Action,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub schema: u32,
    #[serde(default)]
    pub buttons: Vec<Button>,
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
            schema: 1,
            buttons: Vec::new(),
        }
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
        let config: Config = toml::from_str(&raw).map_err(|e| ConfigError::Parse(e.to_string()))?;
        config.validate()?;
        Ok(config)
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
    pub fn set_button(&mut self, button: Button) -> Result<(), ConfigError> {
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

    pub fn clear_button(&mut self, tab: &str, slot: usize) {
        self.buttons.retain(|b| !(b.tab == tab && b.slot == slot));
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.schema != 1 {
            return Err(ConfigError::Invalid(format!(
                "unsupported schema {} (expected 1)",
                self.schema
            )));
        }
        let mut seen = Vec::new();
        for button in &self.buttons {
            let invalid = |msg: String| ConfigError::Invalid(format!("button {:?}: {msg}", button.title));
            if !TABS.iter().any(|(id, _)| *id == button.tab) {
                return Err(invalid(format!("unknown tab {:?}", button.tab)));
            }
            if button.slot >= SLOTS_PER_TAB {
                return Err(invalid(format!("slot {} is out of range 0..{}", button.slot, SLOTS_PER_TAB)));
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
                Action::Launch { target } if target.trim().is_empty() => {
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
    pub fn default_title(&self) -> String {
        match self {
            Action::Launch { target } | Action::Url { url: target } => std::path::Path::new(target)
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
        let out_of_range = config.set_button(button("internet", SLOTS_PER_TAB, Action::Mute));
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
    fn unknown_schema_is_rejected() {
        let raw = "schema = 2\n";
        let result = toml::from_str::<Config>(raw).unwrap().validate();
        assert!(result.is_err());
    }
}
