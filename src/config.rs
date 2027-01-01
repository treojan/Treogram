//! Persistent settings, stored as JSON in %APPDATA%\Treogram\config.json.
//!
//! Every field has a default (`#[serde(default)]`), so a config written by an older or newer
//! Treogram always loads: unknown keys are ignored, missing ones get their default. After
//! loading (and after every change from the Settings window) `sanitize()` clamps values to
//! what the app understands, so a hand-edited or imported file can't put it in a bad state.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Bumped when a migration in `Config::load` is needed.
pub const SCHEMA: u32 = 2;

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

/// A page saved locally (never sent to Instagram), optionally filed in a collection.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub id: String,
    pub title: String,
    pub path: String,
    #[serde(default)]
    pub collection: String,
    #[serde(default)]
    pub ts: u64,
}

/// A user-made sidebar shortcut to any Instagram page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub label: String,
    pub path: String,
}

/// A theme made in the theme editor. Same palette keys as ui/themes.js.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    /// "dark" or "light": which way Instagram's own icons/images lean.
    pub mode: String,
    /// bg, surface, hi, btn, press, sep, text, sub, dim, accent, accent2, bubble → "#rrggbb".
    pub colors: BTreeMap<String, String>,
}

/// Background behind the messages of a conversation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct ChatBackground {
    /// "none" | "color" | "pattern" | "image"
    pub kind: String,
    /// A "#rrggbb" colour, a pattern id, or (for "image") unused: the picture is a file.
    pub value: String,
    /// 0–80: how much the background is darkened/lightened so text stays readable.
    pub dim: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct QuietHours {
    pub enabled: bool,
    /// Minutes after midnight.
    pub start: u32,
    pub end: u32,
    /// Hearted people still get through.
    pub allow_priority: bool,
    /// Calls still ring.
    pub allow_calls: bool,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self { enabled: false, start: 22 * 60, end: 8 * 60, allow_priority: true, allow_calls: true }
    }
}

impl QuietHours {
    /// Is `minute` (0..1440) inside the quiet window? Handles windows that cross midnight.
    pub fn contains(&self, minute: u32) -> bool {
        if !self.enabled || self.start == self.end {
            return false;
        }
        if self.start < self.end {
            minute >= self.start && minute < self.end
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

/// A separately signed-in Instagram session (its own browser profile folder).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// An imported notification sound (converted to WAV at import time).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CustomSound {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub schema: u32,

    // ── chats & alerts
    pub pins: Vec<Pin>,
    /// Extra priority names that aren't pinned (matched case-insensitively against the sender).
    pub priority: Vec<String>,
    pub mode: NotifyMode,
    pub notify_messages: bool,
    pub notify_calls: bool,
    pub notify_missed: bool,
    pub notify_typing: bool,
    pub show_previews: bool,
    pub alert_history: bool,
    pub sidebar_tools: bool,
    pub sidebar_filter: bool,
    pub sidebar_notes: bool,
    pub quiet: QuietHours,
    /// Chats (names as Instagram shows them) that never alert.
    pub muted_chats: Vec<String>,
    /// Messages containing any of these words never alert.
    pub mute_keywords: Vec<String>,
    /// Seconds a text pop-up stays on screen.
    pub card_seconds: u32,

    // ── general
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    /// What opens first: "inbox", "home" or "last".
    pub start_page: String,
    pub last_page: String,
    pub remember_window: bool,
    pub window: WindowState,
    /// Hide Instagram's own left menu (Treogram's sidebar replaces it).
    pub hide_ig_nav: bool,
    /// Shown the "still running in the tray" tip once already.
    pub tray_tip_shown: bool,

    // ── sounds (ids from sound.rs, or "custom-…" for imported ones)
    pub sound_message: String,
    pub sound_priority: String,
    pub sound_call: String,
    pub sound_missed: String,
    pub custom_sounds: Vec<CustomSound>,
    /// The bundled Bell was offered once (moved hearted texts onto it).
    pub bell_offered: bool,

    // ── appearance
    /// Colour theme id: a built-in one from ui/themes.js ("instagram" = follow Instagram's
    /// own look) or a "custom-…" id from `custom_themes`.
    pub theme: String,
    pub custom_themes: Vec<CustomTheme>,
    /// "compact" | "comfortable" | "spacious"
    pub density: String,
    /// "system" | "segoe" | "bahnschrift" | "georgia" | "cascadia" | "verdana"
    pub font: String,
    /// Applies to Instagram's page too.
    pub font_everywhere: bool,
    /// Interface zoom in percent (80–150).
    pub ui_scale: u32,
    /// Corner radius in px (0–14) for Treogram's own UI.
    pub radius: u32,
    /// "left" | "right"
    pub sidebar_side: String,
    /// "expanded" | "compact" (icon rail)
    pub sidebar_mode: String,
    pub sidebar_width: u32,
    /// Sidebar sections the user collapsed.
    pub collapsed: Vec<String>,
    pub shortcuts: Vec<Shortcut>,
    /// Title bar colour: "theme" | "system" | "custom"
    pub titlebar: String,
    pub titlebar_color: String,
    pub chat_bg: ChatBackground,
    /// "default" or "custom" (custom-icon.png in the data folder).
    pub app_icon: String,

    // ── accessibility
    pub reduced_motion: bool,
    /// "none" | "deuteranopia" | "protanopia" | "tritanopia"
    pub colorblind: String,
    pub high_contrast: bool,
    pub underline_links: bool,

    // ── messaging & browsing
    pub drafts: bool,
    pub custom_menu: bool,
    /// Items in Treogram's right-click menu, in order.
    pub menu_items: Vec<String>,
    pub video_controls: bool,
    /// Default playback speed for videos (percent: 50–200).
    pub video_speed: u32,
    pub focus_mode: bool,
    pub messages_only: bool,
    pub bookmarks: Vec<Bookmark>,
    pub collections: Vec<String>,
    /// action id → key combo, e.g. "palette" → "Ctrl+K". Missing ones use the defaults.
    pub keys: BTreeMap<String, String>,

    // ── performance
    pub gpu: bool,
    /// The hidden second Instagram tab that catches messages while you browse.
    pub watcher: bool,
    /// Ask WebView2 to trim memory while Treogram is hidden in the tray.
    pub trim_when_hidden: bool,

    // ── updates
    pub auto_update: bool,
    /// "stable" | "beta"
    pub update_channel: String,
    pub install_on_quit: bool,
    /// A version the user chose to skip, or one that failed and was rolled back.
    pub skipped_version: String,

    // ── accounts
    pub profiles: Vec<Profile>,
    pub active_profile: String,
}

pub const DEFAULT_MENU: &[&str] = &["copy", "paste", "save", "copyLink", "openBrowser", "bookmark", "pip", "emoji", "inspectNone"];
pub const MENU_ITEMS: &[(&str, &str)] = &[
    ("copy", "Copy"),
    ("paste", "Paste"),
    ("save", "Download photo or video"),
    ("copyLink", "Copy link"),
    ("openBrowser", "Open link in browser"),
    ("bookmark", "Bookmark"),
    ("pip", "Picture in picture (videos)"),
    ("speed", "Playback speed (videos)"),
    ("emoji", "Emoji picker (when typing)"),
    ("copyImage", "Copy image address"),
    ("reload", "Reload page"),
];

/// (action id, label, default combo). Every action can be rebound in Settings.
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("palette", "Command palette", "Ctrl+K"),
    ("settings", "Open settings", "Ctrl+,"),
    ("feed", "Tune feed and manage blocks", "Ctrl+Alt+F"),
    ("agents", "Open AI tools and Meta", "Ctrl+Alt+A"),
    ("alerts", "Open notification center", "Ctrl+Alt+N"),
    ("search", "Search Instagram", "Ctrl+Shift+K"),
    ("focus", "Toggle Focus mode", "Ctrl+Shift+F"),
    ("messagesOnly", "Toggle Messages-only mode", "Ctrl+Shift+M"),
    ("bookmark", "Bookmark this page", "Ctrl+D"),
    ("pip", "Picture in picture", "Ctrl+Shift+P"),
    ("emoji", "Emoji picker", "Ctrl+E"),
    ("sidebar", "Compact / expanded sidebar", "Ctrl+B"),
    ("dnd", "Cycle who can reach you", "Ctrl+Shift+D"),
    ("media", "Play / pause video", "Ctrl+Shift+Space"),
    ("home", "Go to Home", "Alt+1"),
    ("reels", "Go to Reels", "Alt+2"),
    ("explore", "Go to Explore", "Alt+3"),
    ("inbox", "Go to Messages", "Alt+4"),
    ("profile", "Go to your profile", "Alt+5"),
    ("theme", "Next theme", "Ctrl+Shift+T"),
];

impl Default for Config {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            pins: Vec::new(),
            priority: Vec::new(),
            mode: NotifyMode::All,
            notify_messages: true,
            notify_calls: true,
            notify_missed: true,
            notify_typing: true,
            show_previews: true,
            alert_history: true,
            sidebar_tools: true,
            sidebar_filter: false,
            sidebar_notes: true,
            quiet: QuietHours::default(),
            muted_chats: Vec::new(),
            mute_keywords: Vec::new(),
            card_seconds: 6,
            close_to_tray: true,
            start_with_windows: false,
            start_minimized: false,
            start_page: "inbox".into(),
            last_page: String::new(),
            remember_window: true,
            window: WindowState::default(),
            hide_ig_nav: true,
            tray_tip_shown: false,
            sound_message: crate::sound::DEFAULT_MESSAGE.into(),
            sound_priority: crate::sound::DEFAULT_PRIORITY.into(),
            sound_call: crate::sound::DEFAULT_CALL.into(),
            sound_missed: crate::sound::DEFAULT_MESSAGE.into(),
            custom_sounds: Vec::new(),
            bell_offered: false,
            theme: "instagram".into(),
            custom_themes: Vec::new(),
            density: "comfortable".into(),
            font: "system".into(),
            font_everywhere: false,
            ui_scale: 100,
            radius: 6,
            sidebar_side: "left".into(),
            sidebar_mode: "expanded".into(),
            sidebar_width: 340,
            collapsed: Vec::new(),
            shortcuts: Vec::new(),
            titlebar: "theme".into(),
            titlebar_color: "#101012".into(),
            chat_bg: ChatBackground { kind: "none".into(), value: String::new(), dim: 30 },
            app_icon: "default".into(),
            reduced_motion: false,
            colorblind: "none".into(),
            high_contrast: false,
            underline_links: false,
            drafts: true,
            custom_menu: true,
            menu_items: DEFAULT_MENU.iter().filter(|m| **m != "inspectNone").map(|s| s.to_string()).collect(),
            video_controls: true,
            video_speed: 100,
            focus_mode: false,
            messages_only: false,
            bookmarks: Vec::new(),
            collections: Vec::new(),
            keys: BTreeMap::new(),
            gpu: true,
            watcher: true,
            trim_when_hidden: true,
            auto_update: true,
            update_channel: "stable".into(),
            install_on_quit: true,
            skipped_version: String::new(),
            profiles: Vec::new(),
            active_profile: "default".into(),
        }
    }
}

// ───────────────────────────── paths ─────────────────────────────

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("Treogram")
}

/// Treogram's local data folder (logs, sounds, update cache, the default account's session).
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Treogram")
}

static PROFILE: OnceLock<String> = OnceLock::new();

/// Which account this process runs ("default" keeps the original folders, so sessions from
/// older versions carry over).
pub fn set_profile(id: &str) {
    let _ = PROFILE.set(id.to_string());
}
pub fn profile() -> &'static str {
    PROFILE.get().map(String::as_str).unwrap_or("default")
}

/// Folder holding one account's WebView2 profile (cookies, cache, Instagram's storage).
pub fn profile_dir(id: &str) -> PathBuf {
    if id == "default" { data_dir() } else { data_dir().join("Profiles").join(id) }
}

fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn valid_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Paths we let the UI navigate to: same-site, absolute, no scheme tricks.
pub fn valid_path(p: &str) -> bool {
    p.starts_with('/') && !p.starts_with("//") && p.len() < 300 && !p.contains('\\') && !p.chars().any(char::is_control)
}

fn one_of(v: &mut String, allowed: &[&str], default: &str) {
    if !allowed.contains(&v.as_str()) {
        *v = default.to_string();
    }
}

fn trim_list(v: &mut Vec<String>, max_items: usize, max_len: usize) {
    for s in v.iter_mut() {
        *s = s.trim().chars().take(max_len).collect();
    }
    v.retain(|s| !s.is_empty());
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| seen.insert(s.to_lowercase()));
    v.truncate(max_items);
}

impl Config {
    pub fn load() -> Self {
        let raw = std::fs::read_to_string(config_path()).ok();
        let mut cfg: Config = match raw.as_deref().map(serde_json::from_str::<Config>) {
            Some(Ok(c)) => c,
            Some(Err(_)) => {
                // Keep the unreadable file for the user (and for support), start fresh.
                let _ = std::fs::copy(config_path(), config_path().with_extension("broken.json"));
                Config::default()
            }
            None => Config::default(),
        };
        if cfg.schema < 2 {
            // v1 had no "missed call" sound: use the text sound, as before.
            cfg.sound_missed = cfg.sound_message.clone();
            cfg.schema = 2;
        }
        cfg.sanitize();
        cfg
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

    /// Clamp everything to values the app understands.
    pub fn sanitize(&mut self) {
        self.schema = SCHEMA;
        one_of(&mut self.density, &["compact", "comfortable", "spacious"], "comfortable");
        one_of(&mut self.font, &["system", "segoe", "bahnschrift", "georgia", "cascadia", "verdana"], "system");
        one_of(&mut self.sidebar_side, &["left", "right"], "left");
        one_of(&mut self.sidebar_mode, &["expanded", "compact"], "expanded");
        one_of(&mut self.titlebar, &["theme", "system", "custom"], "theme");
        one_of(&mut self.colorblind, &["none", "deuteranopia", "protanopia", "tritanopia"], "none");
        one_of(&mut self.update_channel, &["stable", "beta"], "stable");
        one_of(&mut self.start_page, &["inbox", "home", "last"], "inbox");
        one_of(&mut self.app_icon, &["default", "custom"], "default");
        one_of(&mut self.chat_bg.kind, &["none", "color", "pattern", "image"], "none");
        if self.chat_bg.kind == "color" && !valid_hex(&self.chat_bg.value) {
            self.chat_bg.kind = "none".into();
        }
        if self.chat_bg.kind == "pattern"
            && !["dots", "grid", "diagonal", "waves", "paper"].contains(&self.chat_bg.value.as_str())
        {
            self.chat_bg.value = "dots".into();
        }
        self.chat_bg.dim = self.chat_bg.dim.min(80);
        if !valid_hex(&self.titlebar_color) {
            self.titlebar_color = "#101012".into();
        }
        self.ui_scale = self.ui_scale.clamp(80, 150);
        self.radius = self.radius.min(14);
        self.sidebar_width = self.sidebar_width.clamp(280, 560);
        self.card_seconds = self.card_seconds.clamp(3, 30);
        self.video_speed = self.video_speed.clamp(50, 200);
        self.quiet.start %= 1440;
        self.quiet.end %= 1440;

        trim_list(&mut self.priority, 200, 60);
        trim_list(&mut self.muted_chats, 200, 80);
        trim_list(&mut self.mute_keywords, 100, 40);
        trim_list(&mut self.collapsed, 20, 20);
        trim_list(&mut self.collections, 50, 40);
        self.menu_items.retain(|m| MENU_ITEMS.iter().any(|(id, _)| id == m));
        self.menu_items.dedup();

        self.pins.retain(|p| valid_id(&p.id) && valid_path(&p.path));
        self.pins.truncate(60);
        self.shortcuts.retain(|s| valid_path(&s.path) && !s.label.trim().is_empty());
        for s in &mut self.shortcuts {
            s.label = s.label.trim().chars().take(30).collect();
        }
        self.shortcuts.truncate(20);
        self.bookmarks.retain(|b| valid_id(&b.id) && valid_path(&b.path));
        for b in &mut self.bookmarks {
            b.title = b.title.trim().chars().take(120).collect();
            b.collection = b.collection.trim().chars().take(40).collect();
        }
        self.bookmarks.truncate(1000);

        const KEYS: &[&str] = &["bg", "surface", "hi", "btn", "press", "sep", "text", "sub", "dim", "accent", "accent2", "bubble"];
        self.custom_themes.retain(|t| t.id.starts_with("custom-") && valid_id(&t.id));
        for t in &mut self.custom_themes {
            t.name = t.name.trim().chars().take(30).collect();
            if t.name.is_empty() {
                t.name = "My theme".into();
            }
            one_of(&mut t.mode, &["dark", "light"], "dark");
            t.colors.retain(|k, v| KEYS.contains(&k.as_str()) && valid_hex(v));
            // Fill any missing colour from the matching neutral base, so a partial file still works.
            let base = if t.mode == "dark" { DARK_BASE } else { LIGHT_BASE };
            for (k, v) in base {
                t.colors.entry(k.to_string()).or_insert_with(|| v.to_string());
            }
        }
        self.custom_themes.truncate(50);
        let theme_ok = self.theme.starts_with("custom-") && self.custom_themes.iter().any(|t| t.id == self.theme)
            || (!self.theme.starts_with("custom-") && valid_id(&self.theme));
        if !theme_ok {
            self.theme = "instagram".into();
        }

        self.custom_sounds.retain(|s| s.id.starts_with("custom-") && valid_id(&s.id));
        for s in &mut self.custom_sounds {
            s.name = s.name.trim().chars().take(40).collect();
        }
        self.custom_sounds.truncate(40);
        for slot in [&mut self.sound_message, &mut self.sound_priority, &mut self.sound_missed] {
            if !(crate::sound::is_message_sound(slot) || self.custom_sounds.iter().any(|c| c.id == *slot)) {
                *slot = crate::sound::DEFAULT_MESSAGE.into();
            }
        }
        if !(crate::sound::is_call_sound(&self.sound_call) || self.custom_sounds.iter().any(|c| c.id == self.sound_call)) {
            self.sound_call = crate::sound::DEFAULT_CALL.into();
        }

        self.keys.retain(|k, v| ACTIONS.iter().any(|(id, _, _)| id == k) && (v.is_empty() || normalize_combo(v).is_some()));
        for v in self.keys.values_mut() {
            if !v.is_empty() {
                *v = normalize_combo(v).unwrap_or_default();
            }
        }

        self.profiles.retain(|p| valid_id(&p.id) && p.id != "default");
        for p in &mut self.profiles {
            p.name = p.name.trim().chars().take(40).collect();
        }
        self.profiles.truncate(10);
        if self.active_profile != "default" && !self.profiles.iter().any(|p| p.id == self.active_profile) {
            self.active_profile = "default".into();
        }
        if !valid_path(&self.last_page) {
            self.last_page.clear();
        }
    }

    /// Key combo for an action (user's choice, else the default; "" = unbound).
    pub fn key_for(&self, action: &str) -> String {
        if let Some(k) = self.keys.get(action) {
            return k.clone();
        }
        ACTIONS.iter().find(|(id, _, _)| *id == action).map(|(_, _, k)| k.to_string()).unwrap_or_default()
    }

    /// All bindings, combo → action, for the pages to listen for.
    pub fn key_map(&self) -> BTreeMap<String, String> {
        ACTIONS
            .iter()
            .map(|(id, _, _)| (self.key_for(id), id.to_string()))
            .filter(|(k, _)| !k.is_empty())
            .collect()
    }

    /// Is this sender someone the user marked as priority?
    pub fn is_priority(&self, sender: &str) -> bool {
        let s = sender.trim().to_lowercase();
        if s.is_empty() {
            return false;
        }
        let matches = |name: &str| {
            let n = name.trim().to_lowercase();
            !n.is_empty() && s == n
        };
        self.priority.iter().any(|p| matches(p)) || self.pins.iter().any(|p| p.priority && matches(&p.name))
    }

    pub fn is_muted_chat(&self, sender: &str) -> bool {
        let s = sender.trim().to_lowercase();
        !s.is_empty() && self.muted_chats.iter().any(|m| m.trim().to_lowercase() == s)
    }

    pub fn has_muted_word(&self, body: &str) -> Option<String> {
        let b = body.to_lowercase();
        self.mute_keywords.iter().find(|w| !w.is_empty() && b.contains(&w.to_lowercase())).cloned()
    }
}

pub const DARK_BASE: &[(&str, &str)] = &[
    ("bg", "#0c0c0e"), ("surface", "#141417"), ("hi", "#1d1d21"), ("btn", "#26262b"), ("press", "#33333a"),
    ("sep", "#232328"), ("text", "#f2f2f3"), ("sub", "#a3a3ab"), ("dim", "#6e6e78"), ("accent", "#5b8cff"),
    ("accent2", "#7ea4ff"), ("bubble", "#26262b"),
];
pub const LIGHT_BASE: &[(&str, &str)] = &[
    ("bg", "#ffffff"), ("surface", "#f6f6f7"), ("hi", "#eeeef0"), ("btn", "#e8e8eb"), ("press", "#d9d9de"),
    ("sep", "#e1e1e5"), ("text", "#111114"), ("sub", "#5e5e68"), ("dim", "#8d8d97"), ("accent", "#2f6bff"),
    ("accent2", "#1f55d6"), ("bubble", "#ececef"),
];

/// "ctrl+shift+k" → "Ctrl+Shift+K". None if it isn't a usable combo (needs a modifier,
/// unless it's a function key).
pub fn normalize_combo(s: &str) -> Option<String> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key = String::new();
    for part in s.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "" if s.ends_with("++") || s == "+" => key = "+".into(),
            "" => {}
            k if key.is_empty() => {
                key = match k {
                    "space" | " " => "Space".into(),
                    "esc" | "escape" => "Escape".into(),
                    _ if k.len() == 1 => k.to_ascii_uppercase(),
                    _ if k.starts_with('f') && k[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => k.to_ascii_uppercase(),
                    "arrowleft" | "arrowright" | "arrowup" | "arrowdown" | "enter" | "tab" | "backspace" | "delete"
                    | "home" | "end" | "pageup" | "pagedown" => {
                        let mut c = k.chars();
                        c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    if key.is_empty() {
        return None;
    }
    let fkey = key.starts_with('F') && key.len() > 1;
    if !(ctrl || alt || fkey) {
        return None;
    }
    let mut out = String::new();
    if ctrl {
        out += "Ctrl+";
    }
    if alt {
        out += "Alt+";
    }
    if shift {
        out += "Shift+";
    }
    out += &key;
    Some(out)
}

/// Toggle the "start with Windows" entry under HKCU\...\Run (current user only).
#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_SET_VALUE)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_cross_midnight() {
        let q = QuietHours { enabled: true, start: 22 * 60, end: 7 * 60, ..Default::default() };
        assert!(q.contains(23 * 60));
        assert!(q.contains(0));
        assert!(q.contains(6 * 60 + 59));
        assert!(!q.contains(7 * 60));
        assert!(!q.contains(12 * 60));
        let day = QuietHours { enabled: true, start: 9 * 60, end: 17 * 60, ..Default::default() };
        assert!(day.contains(12 * 60) && !day.contains(18 * 60));
        assert!(!QuietHours { enabled: false, ..q }.contains(23 * 60));
    }

    #[test]
    fn combos_normalize() {
        assert_eq!(normalize_combo("ctrl+shift+k").as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(normalize_combo("Shift+Ctrl+K").as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(normalize_combo("alt+1").as_deref(), Some("Alt+1"));
        assert_eq!(normalize_combo("F5").as_deref(), Some("F5"));
        assert_eq!(normalize_combo("Ctrl+,").as_deref(), Some("Ctrl+,"));
        assert_eq!(normalize_combo("Ctrl+Shift+Space").as_deref(), Some("Ctrl+Shift+Space"));
        assert_eq!(normalize_combo("K"), None);
        assert_eq!(normalize_combo("Ctrl+Meta+K"), None);
        assert_eq!(normalize_combo("Ctrl+Shift"), None);
    }

    #[test]
    fn sanitize_repairs_bad_values() {
        let mut c = Config {
            density: "huge".into(),
            ui_scale: 999,
            theme: "custom-missing".into(),
            sound_call: "nope".into(),
            ..Config::default()
        };
        c.keys.insert("palette".into(), "K".into());
        c.keys.insert("unknown".into(), "Ctrl+J".into());
        c.custom_themes.push(CustomTheme {
            id: "custom-a".into(),
            name: " ".into(),
            mode: "weird".into(),
            colors: [("bg".to_string(), "#123456".to_string()), ("evil".to_string(), "red".to_string())].into(),
        });
        c.sanitize();
        assert_eq!(c.density, "comfortable");
        assert_eq!(c.ui_scale, 150);
        assert_eq!(c.theme, "instagram");
        assert_eq!(c.sound_call, crate::sound::DEFAULT_CALL);
        assert!(c.keys.is_empty());
        let t = &c.custom_themes[0];
        assert_eq!(t.name, "My theme");
        assert_eq!(t.mode, "dark");
        assert_eq!(t.colors["bg"], "#123456");
        assert!(!t.colors.contains_key("evil"));
        assert_eq!(t.colors.len(), 12);
    }

    #[test]
    fn old_configs_still_load() {
        let v1 = r#"{"pins":[{"id":"123","name":"Sam","path":"/direct/t/123/"}],"mode":"priority","theme":"grape","sound_message":"bell"}"#;
        let mut c: Config = serde_json::from_str(v1).unwrap();
        c.sanitize();
        assert_eq!(c.pins.len(), 1);
        assert_eq!(c.mode, NotifyMode::Priority);
        assert_eq!(c.theme, "grape");
        assert!(c.auto_update);
        assert_eq!(c.key_for("palette"), "Ctrl+K");
    }
}
