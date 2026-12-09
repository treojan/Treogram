//! Persistent settings, stored as JSON in %APPDATA%\Treogram\config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    /// Notify for everyone.
    #[default]
    All,
    /// Only priority contacts get through.
    Priority,
    /// Nothing at all.
    Mute,
}

impl NotifyMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "all" => Some(Self::All),
            "priority" => Some(Self::Priority),
            "mute" => Some(Self::Mute),
            _ => None,
        }
    }
}

/// A chat pinned to the sidebar, like a Discord server icon.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Pin {
    /// Instagram thread id (the number in /direct/t/<id>/).
    pub id: String,
    pub name: String,
    /// Path on instagram.com, e.g. "/direct/t/1234/".
    pub path: String,
    /// Priority contacts break through "priority only" mode and get louder alerts.
    #[serde(default)]
    pub priority: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub pins: Vec<Pin>,
    /// Extra priority names that aren't pinned (matched case-insensitively against the sender).
    pub priority: Vec<String>,
    pub mode: NotifyMode,
    pub notify_messages: bool,
    pub notify_calls: bool,
    pub show_previews: bool,
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    /// Hide Instagram's own left menu (Treogram's sidebar replaces it).
    pub hide_ig_nav: bool,
    /// Shown the "still running in the tray" tip once already.
    pub tray_tip_shown: bool,
    /// Sounds (file names from sound.rs catalogs).
    pub sound_message: String,
    pub sound_priority: String,
    pub sound_call: String,
    /// The bundled Bell was offered once (moved hearted texts onto it).
    pub bell_offered: bool,
    /// Colour theme id from ui/themes.js ("instagram" = follow Instagram's own look).
    pub theme: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pins: Vec::new(),
            priority: Vec::new(),
            mode: NotifyMode::All,
            notify_messages: true,
            notify_calls: true,
            show_previews: true,
            close_to_tray: true,
            start_with_windows: false,
            start_minimized: false,
            hide_ig_nav: true,
            tray_tip_shown: false,
            sound_message: crate::sound::DEFAULT_MESSAGE.into(),
            sound_priority: crate::sound::DEFAULT_PRIORITY.into(),
            sound_call: crate::sound::DEFAULT_CALL.into(),
            bell_offered: false,
            theme: "instagram".into(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Treogram")
}

pub fn data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Treogram")
}

fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

impl Config {
    pub fn load() -> Self {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            // Write then rename so a crash never leaves a half-written config.
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Is this sender someone the user marked as priority?
    pub fn is_priority(&self, sender: &str) -> bool {
        let s = sender.trim().to_lowercase();
        if s.is_empty() {
            return false;
        }
        let matches = |name: &str| {
            let n = name.trim().to_lowercase();
            !n.is_empty() && (s == n || s.contains(&n))
        };
        self.priority.iter().any(|p| matches(p))
            || self.pins.iter().any(|p| p.priority && matches(&p.name))
    }
}

/// Toggle the "start with Windows" entry under HKCU\...\Run (current user only).
pub fn set_autostart(enabled: bool) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let run = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_SET_VALUE,
    )?;
    if enabled {
        let exe = std::env::current_exe()?;
        run.set_value("Treogram", &format!("\"{}\" --minimized", exe.display()))
    } else {
        match run.delete_value("Treogram") {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}
