//! Treogram: a Discord-style desktop shell around Instagram DMs and content,
//! with native Windows notifications for messages and incoming calls.
//!
//! Layout (one native window, three WebView2 views):
//!   ┌──────┬────────────┬───────────────────────────────┐
//!   │ rail │  channels  │   instagram.com (visible)      │
//!   │      │  (sidebar) │   + hidden "watcher" tab below │
//!   └──────┴────────────┴───────────────────────────────┘
//! The watcher is a second Instagram tab parked on the inbox so new messages are
//! detected even while you're scrolling Reels or the window is in the tray.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod icon;
mod notify;
mod popup;
mod sound;
mod webview2;

use config::{Config, NotifyMode, Pin};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tao::{
    dpi::LogicalSize as TaoLogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowBuilderExtWindows,
    window::{Icon as WindowIcon, UserAttentionType, Window, WindowBuilder},
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};
use wry::{
    NewWindowResponse, PermissionKind, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder,
    dpi::{LogicalPosition, LogicalSize},
    http::Request,
};

const IG: &str = "https://www.instagram.com";
const INBOX: &str = "/direct/inbox/";
const SIDEBAR_W: f64 = 360.0;
const SIDEBAR_HTML: &str = include_str!("../ui/sidebar.html");
const INSTA_JS: &str = include_str!("../ui/instagram.js");
const THEMES_JS: &str = include_str!("../ui/themes.js");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Main,
    Watcher,
}

#[derive(Debug)]
enum UserEvent {
    Sidebar(String),
    Insta(Role, String),
    Title(Role, String),
    Popup(String),
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    Tick,
}

/// One conversation from the Instagram inbox, shown in Treogram's chat list.
#[derive(Serialize, Clone)]
struct ChatRow {
    name: String,
    preview: String,
    time: String,
    unread: bool,
}

#[derive(Serialize, Clone)]
struct Activity {
    kind: String,
    name: String,
    body: String,
    ts: u64,
    priority: bool,
}

struct Recent {
    kind: String,
    name: String,
    body: String,
    at: Instant,
}

struct TrayMenu {
    open: MenuId,
    quit: MenuId,
    all: CheckMenuItem,
    priority: CheckMenuItem,
    mute: CheckMenuItem,
}

struct App {
    window: Window,
    sidebar: WebView,
    main: WebView,
    watcher: WebView,
    tray: TrayIcon,
    menu: TrayMenu,
    popup: Option<popup::Popup>,
    /// What clicking each pop-up card does ("go:/path" or "open-call").
    card_launch: HashMap<String, String>,
    show_request: PathBuf,

    cfg: Config,
    sidebar_ready: bool,
    focused: bool,
    activity: VecDeque<Activity>,
    recent: Vec<Recent>,
    pin_unread: HashMap<String, u32>,
    page_path: String,
    page_chat: String,
    page_theme: String,
    profile_path: String,
    /// Inbox profile pictures (tiny data: URLs), keyed by lower-cased name.
    avatars: HashMap<String, String>,
    /// Latest inbox list from the watcher tab.
    chats: Vec<ChatRow>,
    logged_in: Option<bool>,
    watcher_logged_in: Option<bool>,
    unread_main: u32,
    unread_watcher: u32,
    card_seq: u64,
    remove_later: Vec<(String, Instant)>,
    ticks: u64,
    /// While a call rings: when to give up ringing.
    ringing_until: Option<Instant>,
    /// When the visible tab last sent its chat list (preferred over the hidden tab's).
    main_inbox_at: Option<Instant>,
    /// Name of the top chat in the inbox, for the event log.
    inbox_top: String,
    /// Who each Instagram tab says is typing, and when it last said so.
    typing: HashMap<Role, (Vec<String>, Instant)>,
    /// Typing bubbles currently on screen (normalized names).
    shown_typing: HashSet<String>,
}

// ───────────────────────────── URL safety ─────────────────────────────

fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next()?;
    Some(host.to_ascii_lowercase())
}

fn under(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn is_instagram(url: &str) -> bool {
    host_of(url).is_some_and(|h| under(&h, "instagram.com"))
}

/// Instagram's outbound link redirector: send it to the real browser.
fn is_link_shim(url: &str) -> bool {
    host_of(url).is_some_and(|h| h == "l.instagram.com")
}

/// Pages allowed to load inside Treogram (Instagram + Meta login flows).
fn allowed_in_app(url: &str) -> bool {
    if url.starts_with("about:blank") {
        return true;
    }
    if is_link_shim(url) {
        return false;
    }
    host_of(url).is_some_and(|h| {
        ["instagram.com", "facebook.com", "fbcdn.net", "cdninstagram.com", "meta.com"]
            .iter()
            .any(|d| under(&h, d))
    })
}

/// A path on instagram.com that the sidebar may navigate to.
fn valid_path(p: &str) -> bool {
    p.starts_with('/')
        && !p.starts_with("//")
        && p.len() < 300
        && p.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.~?=&%".contains(c))
}

fn thread_id(path: &str) -> Option<&str> {
    let id = path.strip_prefix("/direct/t/")?.split(['/', '?']).next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(id)
}

fn unread_from_title(title: &str) -> u32 {
    title
        .strip_prefix('(')
        .and_then(|r| r.split(')').next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '.' || c == '_')
        .filter(|w| w.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    let mut out: String = words.first().and_then(|w| w.chars().next()).into_iter().collect();
    if words.len() > 1 {
        out.extend(words.last().and_then(|w| w.chars().next()));
    }
    if out.is_empty() { "?".into() } else { out.to_uppercase() }
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A last line of defence against inbox rows that aren't new texts: a status label read as
/// the sender ("Active"), someone typing, or your own reply. Returns why it was skipped.
fn not_a_text(name: &str, body: &str) -> Option<&'static str> {
    let n = norm(name);
    let status = |s: &str| {
        matches!(s, "active" | "active now" | "typing" | "seen" | "delivered" | "sent" | "opened")
            || s.starts_with("active ") && (s.ends_with(" ago") || s.ends_with("today") || s.ends_with("yesterday"))
    };
    if status(&n) {
        return Some("sender is a status label");
    }
    let b = norm(body);
    let b = b.trim_end_matches(['.', '…', ' ']);
    if b == "typing" || b.ends_with(" is typing") || b.ends_with(" are typing") || (b.ends_with(" typing") && b.starts_with(n.as_str())) {
        return Some("someone typing");
    }
    const MINE: [&str; 6] = ["you:", "you sent", "you replied", "you reacted", "you liked", "you unsent"];
    if MINE.iter().any(|p| b.starts_with(p)) {
        return Some("your own message");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::not_a_text;

    #[test]
    fn rows_that_are_not_new_texts() {
        // What the "Active" label bug produced.
        assert!(not_a_text("Active", "Sami baby !!!!! ♥︎ Typing...").is_some());
        assert!(not_a_text("Active", "hey you").is_some());
        assert!(not_a_text("Active 5m ago", "hey").is_some());
        assert!(not_a_text("Sami", "Sami is typing…").is_some());
        assert!(not_a_text("Sami", "Typing...").is_some());
        assert!(not_a_text("Sami", "Sami typing").is_some());
        assert!(not_a_text("Sami", "You: love you").is_some());
        assert!(not_a_text("Sami", "You sent a photo.").is_some());
        // Real texts still alert.
        assert!(not_a_text("Sami", "love you").is_none());
        assert!(not_a_text("Sami", "stop typing so slow lol").is_none());
        assert!(not_a_text("Active Andy", "yo").is_none());
        assert!(not_a_text("Sami", "you are so cute").is_none());
    }
}

// ───────────────────────────── webview builders ─────────────────────────────

fn build_instagram(
    ctx: &mut WebContext,
    window: &Window,
    role: Role,
    hide_nav: bool,
    theme: &str,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let role_name = if role == Role::Main { "main" } else { "watcher" };
    let theme = json!(theme);
    let script = format!(
        "window.__TREO_ROLE = \"{role_name}\";\nwindow.__TREO_HIDE_NAV = {hide_nav};\nwindow.__TREO_THEME = {theme};\n{THEMES_JS}\n{INSTA_JS}"
    );

    let ipc_proxy = proxy.clone();
    let title_proxy = proxy.clone();
    let is_main = role == Role::Main;

    WebViewBuilder::new_with_web_context(ctx)
        .with_url(format!("{IG}{INBOX}"))
        .with_background_color((0, 0, 0, 255))
        .with_initialization_script(script)
        .with_ipc_handler(move |req: Request<String>| {
            // Only trust messages from Instagram frames (not ads/iframes from elsewhere).
            let from_ig = req
                .uri()
                .host()
                .is_some_and(|h| under(&h.to_ascii_lowercase(), "instagram.com"));
            if from_ig {
                let _ = ipc_proxy.send_event(UserEvent::Insta(role, req.into_body()));
            }
        })
        .with_document_title_changed_handler(move |title| {
            let _ = title_proxy.send_event(UserEvent::Title(role, title));
        })
        .with_navigation_handler(move |url| {
            if allowed_in_app(&url) {
                return true;
            }
            // Links you click (e.g. in a DM) open in your normal browser.
            if is_main && (url.starts_with("https://") || url.starts_with("http://")) {
                let _ = open::that_detached(&url);
            }
            false
        })
        .with_new_window_req_handler(move |url, _features| {
            if !is_main {
                return NewWindowResponse::Deny;
            }
            // Instagram opens calls in a popup window: let those through.
            if url.is_empty() || url.starts_with("about:blank") || (is_instagram(&url) && !is_link_shim(&url)) {
                NewWindowResponse::Allow
            } else {
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = open::that_detached(&url);
                }
                NewWindowResponse::Deny
            }
        })
        .with_permission_handler(move |kind| match kind {
            PermissionKind::Notifications => PermissionResponse::Allow,
            PermissionKind::Microphone | PermissionKind::Camera if is_main => PermissionResponse::Allow,
            PermissionKind::Microphone | PermissionKind::Camera => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        })
        .build_as_child(window)
}

fn build_sidebar(
    ctx: &mut WebContext,
    window: &Window,
    theme: &str,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let p = proxy.clone();
    let html = SIDEBAR_HTML.replace(
        "/*__THEMES__*/",
        &format!("{THEMES_JS}\nwindow.__TREO_THEME = {};", json!(theme)),
    );
    WebViewBuilder::new_with_web_context(ctx)
        .with_html(html)
        .with_background_color((9, 9, 11, 255))
        .with_hotkeys_zoom(false)
        .with_ipc_handler(move |req: Request<String>| {
            let _ = p.send_event(UserEvent::Sidebar(req.into_body()));
        })
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .build_as_child(window)
}

// ───────────────────────────── app logic ─────────────────────────────

impl App {
    fn layout(&self) {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let side = SIDEBAR_W.min(size.width);
        let rect = |x: f64, w: f64| Rect {
            position: LogicalPosition::new(x, 0.0).into(),
            size: LogicalSize::new(w.max(0.0), size.height).into(),
        };
        let _ = self.sidebar.set_bounds(rect(0.0, side));
        let _ = self.main.set_bounds(rect(side, size.width - side));
        let _ = self.watcher.set_bounds(rect(side, size.width - side));
    }

    fn show_window(&self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    fn unread(&self) -> u32 {
        if self.watcher_logged_in == Some(true) {
            self.unread_watcher.max(self.unread_main)
        } else {
            self.unread_main
        }
    }

    fn navigate(&self, path: &str) {
        if !valid_path(path) {
            return;
        }
        let arg = serde_json::to_string(path).unwrap_or_default();
        let on_ig = self.main.url().map(|u| is_instagram(&u)).unwrap_or(false);
        if on_ig {
            let _ = self
                .main
                .evaluate_script(&format!("(window.__treoGo||function(p){{location.assign(p)}})({arg})"));
        } else {
            let _ = self.main.load_url(&format!("{IG}{path}"));
        }
        let _ = self.main.focus();
    }

    fn push_state(&self) {
        if !self.sidebar_ready {
            return;
        }
        let pins: Vec<Value> = self
            .cfg
            .pins
            .iter()
            .map(|p| {
                json!({
                    "id": p.id, "name": p.name, "path": p.path, "priority": p.priority,
                    "unread": self.pin_unread.get(&p.id).copied().unwrap_or(0),
                })
            })
            .collect();
        let state = json!({
            "cfg": self.cfg,
            "pins": pins,
            "activity": self.activity,
            "page": {
                "path": self.page_path,
                "chat": self.page_chat,
                "isThread": thread_id(&self.page_path).is_some(),
            },
            "theme": self.page_theme,
            "chats": self.chats,
            "sounds": {
                "message": sound::MESSAGE_SOUNDS.iter().map(|(f, l)| [f, l]).collect::<Vec<_>>(),
                "call": sound::CALL_SOUNDS.iter().map(|(f, l)| [f, l]).collect::<Vec<_>>(),
            },
            "profile": self.profile_path,
            "loggedIn": self.logged_in,
            "unread": self.unread(),
        });
        let _ = self
            .sidebar
            .evaluate_script(&format!("window.treo&&window.treo.render({state})"));
    }

    /// Re-theme both Instagram tabs live (the page also remembers it across reloads).
    fn apply_page_theme(&self) {
        let js = format!("window.__treoSetTheme&&window.__treoSetTheme({})", json!(self.cfg.theme));
        let _ = self.main.evaluate_script(&js);
        let _ = self.watcher.evaluate_script(&js);
    }

    fn send_avatar(&self, name: &str, url: &str) {
        if !self.sidebar_ready {
            return;
        }
        let (n, u) = (
            serde_json::to_string(name).unwrap_or_default(),
            serde_json::to_string(url).unwrap_or_default(),
        );
        let _ = self
            .sidebar
            .evaluate_script(&format!("window.treo&&window.treo.avatar({n},{u})"));
    }

    fn refresh_badges(&self) {
        let n = self.unread();
        let label = if n > 0 { format!("Treogram ({n})") } else { "Treogram".into() };
        self.window.set_title(&label);
        let tip = match (n, self.cfg.mode) {
            (_, NotifyMode::Mute) => format!("{label}: do not disturb"),
            (_, NotifyMode::Priority) => format!("{label}: hearts only"),
            _ => label.clone(),
        };
        let _ = self.tray.set_tooltip(Some(tip));
    }

    fn sync_mode_menu(&self) {
        self.menu.all.set_checked(self.cfg.mode == NotifyMode::All);
        self.menu.priority.set_checked(self.cfg.mode == NotifyMode::Priority);
        self.menu.mute.set_checked(self.cfg.mode == NotifyMode::Mute);
    }

    fn set_mode(&mut self, mode: NotifyMode) {
        self.cfg.mode = mode;
        self.cfg.save();
        self.sync_mode_menu();
        self.refresh_badges();
        self.push_state();
    }

    /// Have we already alerted for this recently? (Instagram may report the same
    /// message via web notification, the inbox list, and both tabs.)
    fn is_duplicate(&mut self, kind: &str, name: &str, body: &str) -> bool {
        let now = Instant::now();
        self.recent.retain(|r| {
            now.duration_since(r.at) < Duration::from_secs(if r.kind == "call" { 60 } else { 30 })
        });
        let (n, b) = (norm(name), norm(body));
        let dup = self.recent.iter().any(|r| {
            if r.kind != kind {
                return false;
            }
            if kind == "call" {
                return r.name == n || r.name == "someone" || n == "someone";
            }
            (r.name == n && r.body == b)
                || (b.len() > 3 && r.body.len() > 3 && (r.body.contains(&b) || b.contains(&r.body)))
        });
        if !dup {
            self.recent.push(Recent { kind: kind.into(), name: n, body: b, at: now });
        }
        dup
    }

    fn pin_for_sender(&self, sender: &str) -> Option<&Pin> {
        let s = norm(sender);
        self.cfg
            .pins
            .iter()
            .find(|p| {
                let n = norm(&p.name);
                !n.is_empty() && (s == n || s.contains(&n))
            })
    }

    fn alert(&mut self, kind: &str, mut name: String, mut body: String, generic: bool, video: bool, via: &str) {
        // Web notifications sometimes come as title "Instagram", body "name: text".
        if norm(&name) == "instagram" && !generic {
            if let Some((who, text)) = body.split_once(": ") {
                if who.len() <= 60 {
                    (name, body) = (who.to_string(), text.to_string());
                }
            }
        }
        if name.trim().is_empty() {
            name = "Someone".into();
        }
        if kind == "message" && !generic {
            if let Some(why) = not_a_text(&name, &body) {
                self.log(&format!("{kind} from {name} via {via}: skipped ({why})"));
                return;
            }
        }
        if generic && self.recent.iter().any(|r| r.kind == "message" && r.at.elapsed() < Duration::from_secs(10)) {
            self.log(&format!("{kind} (unread count went up) via {via}: skipped, already alerted"));
            return;
        }
        if self.is_duplicate(kind, &name, &body) {
            self.log(&format!("{kind} from {name} via {via}: duplicate, skipped"));
            return;
        }

        let typing_key = norm(&name);
        if self.shown_typing.remove(&typing_key) {
            self.remove_card(&format!("typing:{typing_key}"));
        }

        let priority = !generic && self.cfg.is_priority(&name);
        let pin = self.pin_for_sender(&name).map(|p| (p.id.clone(), p.path.clone()));
        let viewing_pin = pin.as_ref().is_some_and(|(_, path)| self.page_path.starts_with(path.as_str()));
        let window_active = self.focused && self.window.is_visible() && !self.window.is_minimized();
        // Is that exact conversation open and on screen right now?
        let chat_open = window_active
            && self.page_path.starts_with("/direct/t/")
            && (viewing_pin || (!self.page_chat.is_empty() && norm(&self.page_chat) == norm(&name)));

        let label = match kind {
            "call" => format!("{} call", if video { "Video" } else { "Audio" }),
            "missed" if body.is_empty() => "Missed call".into(),
            _ => body.clone(),
        };
        self.activity.push_front(Activity {
            kind: kind.into(),
            name: name.clone(),
            body: label,
            ts: now_ms(),
            priority,
        });
        self.activity.truncate(50);

        if kind == "message" && !chat_open {
            if let Some((id, _)) = &pin {
                *self.pin_unread.entry(id.clone()).or_default() += 1;
            }
        }

        let mode_ok = match self.cfg.mode {
            NotifyMode::All => true,
            NotifyMode::Priority => priority,
            NotifyMode::Mute => false,
        };
        let type_ok = if kind == "message" { self.cfg.notify_messages } else { self.cfg.notify_calls };

        let decision = if !mode_ok {
            format!("silent (mode: {:?})", self.cfg.mode)
        } else if !type_ok {
            "silent (alerts for this type are off)".to_string()
        } else if kind == "message" && chat_open {
            "silent (that chat is open on screen)".to_string()
        } else {
            // 1. Sound — always, so you hear it even with the window open.
            match kind {
                "call" => self.start_ring(),
                "missed" => {
                    self.stop_ring();
                    sound::play(&self.cfg.sound_message, false);
                }
                _ => sound::play(if priority { &self.cfg.sound_priority } else { &self.cfg.sound_message }, false),
            }
            // 2. Pop-up — unless Treogram is already in front (calls always pop up).
            if window_active && kind != "call" {
                "sound only (Treogram window is in front)".to_string()
            } else {
                let launch = match (&pin, kind) {
                    (_, "call") => "open-call".to_string(),
                    (Some((_, path)), _) => format!("go:{path}"),
                    _ => format!("go:{INBOX}"),
                };
                let shown_body = if kind == "message" && !self.cfg.show_previews && !generic {
                    "Sent you a message".to_string()
                } else {
                    body.clone()
                };
                let (card_kind, sub, text, id) = match kind {
                    "call" => (
                        "call",
                        format!("Incoming {} call", if video { "video" } else { "audio" }),
                        String::new(),
                        "call".to_string(),
                    ),
                    "missed" => (
                        "missed",
                        "Missed call".to_string(),
                        if norm(&body).contains("missed") { String::new() } else { body.clone() },
                        self.next_card_id(),
                    ),
                    // One card per person: a newer text from them updates it in place.
                    _ => (
                        if priority { "heart" } else { "message" },
                        "New message".to_string(),
                        shown_body,
                        format!("msg:{}", norm(&name)),
                    ),
                };
                if kind == "missed" {
                    self.remove_card("call");
                }
                self.show_card(card_kind, &id, &launch, &name, &sub, &text, kind == "call");
                "pop-up + sound".to_string()
            }
        };
        if mode_ok && type_ok && !chat_open {
            if kind == "call" {
                self.window.request_user_attention(Some(UserAttentionType::Critical));
            } else if !window_active {
                self.window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        self.log(&format!(
            "{kind} from {name}{} via {via}: {decision}",
            if priority { " (hearted)" } else { "" }
        ));

        self.refresh_badges();
        self.push_state();
    }

    /// Show a small typing bubble (picture + bouncing dots) for each person typing,
    /// following the same rules as texts, and remove bubbles for people who stopped.
    fn update_typing(&mut self) {
        let now = Instant::now();
        let mut want: Vec<String> = Vec::new();
        for (names, at) in self.typing.values() {
            if now.duration_since(*at) < Duration::from_secs(12) {
                for n in names {
                    if !want.iter().any(|w| norm(w) == norm(n)) {
                        want.push(n.clone());
                    }
                }
            }
        }
        let window_active = self.focused && self.window.is_visible() && !self.window.is_minimized();
        want.retain(|n| {
            let mode_ok = match self.cfg.mode {
                NotifyMode::All => true,
                NotifyMode::Priority => self.cfg.is_priority(n),
                NotifyMode::Mute => false,
            };
            let viewing_pin = self
                .pin_for_sender(n)
                .is_some_and(|p| self.page_path.starts_with(p.path.as_str()));
            let chat_open = window_active
                && self.page_path.starts_with("/direct/t/")
                && (viewing_pin || (!self.page_chat.is_empty() && norm(&self.page_chat) == norm(n)));
            mode_ok && self.cfg.notify_messages && !chat_open
        });
        let keys: HashSet<String> = want.iter().map(|n| norm(n)).collect();
        let gone: Vec<String> = self.shown_typing.iter().filter(|k| !keys.contains(*k)).cloned().collect();
        for k in gone {
            self.shown_typing.remove(&k);
            self.remove_card(&format!("typing:{k}"));
        }
        for n in want {
            let k = norm(&n);
            if self.shown_typing.insert(k.clone()) {
                let launch = self
                    .pin_for_sender(&n)
                    .map(|p| format!("go:{}", p.path))
                    .unwrap_or_else(|| format!("go:{INBOX}"));
                self.show_card("typing", &format!("typing:{k}"), &launch, &n, "", "", true);
            }
        }
    }

    fn start_ring(&mut self) {
        sound::play(&self.cfg.sound_call, true);
        self.ringing_until = Some(Instant::now() + Duration::from_secs(60));
    }

    fn stop_ring(&mut self) {
        if self.ringing_until.take().is_some() {
            sound::stop();
        }
    }

    /// Append a line to %LOCALAPPDATA%\Treogram\events.log (who/what/decision — never message text).
    fn log(&self, line: &str) {
        use std::io::Write;
        let path = config::data_dir().join("events.log");
        if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
            let _ = std::fs::rename(&path, path.with_extension("old.log"));
        }
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let stamp = format!(
            "{}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{stamp}  {line}");
        }
    }

    /// First time the window is closed: explain that Treogram is still listening in the tray.
    fn tray_tip(&mut self) {
        if self.cfg.tray_tip_shown {
            return;
        }
        self.cfg.tray_tip_shown = true;
        self.cfg.save();
        self.show_card(
            "message",
            "tray-tip",
            "open",
            "Treogram is still running",
            "Hidden in the tray",
            "Find it by the clock (check the ^ arrow). Right-click it and choose Quit to close it fully.",
            false,
        );
    }

    fn next_card_id(&mut self) -> String {
        self.card_seq += 1;
        format!("m{}", self.card_seq)
    }

    /// Profile picture for a sender, if the inbox gave us one.
    fn avatar_for(&self, name: &str) -> String {
        let n = norm(name);
        if let Some(url) = self.avatars.get(&n) {
            return url.clone();
        }
        self.avatars
            .iter()
            .find(|(k, _)| !n.is_empty() && (k.contains(&n) || n.contains(k.as_str())))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    /// Show one corner pop-up card (see ui/popup.html).
    #[allow(clippy::too_many_arguments)]
    fn show_card(&mut self, kind: &str, id: &str, launch: &str, name: &str, sub: &str, body: &str, sticky: bool) {
        let card = json!({
            "id": id, "kind": kind, "name": name, "sub": sub, "body": body,
            "avatar": self.avatar_for(name), "initials": initials(name),
            "sticky": sticky, "ms": if kind == "heart" { 8000 } else { 6000 },
            "heart": self.cfg.is_priority(name),
        });
        if self.card_launch.len() > 100 {
            self.card_launch.clear();
        }
        self.card_launch.insert(id.to_string(), launch.to_string());
        if let Some(p) = self.popup.as_mut() {
            p.add(&card);
        }
    }

    fn remove_card(&mut self, id: &str) {
        self.card_launch.remove(id);
        if let Some(p) = self.popup.as_mut() {
            p.remove(id);
        }
    }

    fn on_popup(&mut self, raw: &str) {
        let Some((what, id)) = self.popup.as_mut().and_then(|p| p.on_message(raw)) else { return };
        let launch = self.card_launch.remove(&id).unwrap_or_default();
        if id == "call" || id == "test-call" {
            self.stop_ring();
        }
        if what == "click" {
            self.on_card_clicked(&launch);
        }
    }

    fn on_card_clicked(&mut self, action: &str) {
        self.stop_ring();
        self.show_window();
        if let Some(path) = action.strip_prefix("go:") {
            if !(self.page_path.starts_with("/direct/") && path == INBOX) {
                self.navigate(path);
            }
        } else {
            let _ = self.main.focus();
        }
    }

    fn on_sidebar(&mut self, raw: &str) {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match v.get("t").and_then(Value::as_str).unwrap_or("") {
            "ready" => {
                self.sidebar_ready = true;
                self.push_state();
                for (name, url) in &self.avatars {
                    self.send_avatar(name, url);
                }
            }
            "go" => self.navigate(&s("path")),
            "openChat" => {
                let (name, preview) = (s("name"), s("preview"));
                if !name.is_empty() && name.len() <= 80 {
                    let args = format!(
                        "{},{}",
                        serde_json::to_string(&name).unwrap_or_default(),
                        serde_json::to_string(&preview).unwrap_or_default()
                    );
                    let on_ig = self.main.url().map(|u| is_instagram(&u)).unwrap_or(false);
                    if !on_ig {
                        let _ = self.main.load_url(&format!("{IG}{INBOX}"));
                    }
                    let _ = self
                        .main
                        .evaluate_script(&format!("window.__treoOpenChat&&window.__treoOpenChat({args})"));
                    let _ = self.main.focus();
                }
            }
            "back" => {
                let _ = self.main.evaluate_script("history.back()");
            }
            "forward" => {
                let _ = self.main.evaluate_script("history.forward()");
            }
            "reload" => {
                let _ = self.main.evaluate_script("location.reload()");
                let _ = self.watcher.load_url(&format!("{IG}{INBOX}"));
            }
            "clear" => self.activity.clear(),
            "pin" => {
                let name: String = s("name").trim().chars().take(60).collect();
                let path = s("path");
                if let (false, Some(id)) = (name.is_empty(), thread_id(&path)) {
                    if !self.cfg.pins.iter().any(|p| p.id == id) {
                        self.cfg.pins.push(Pin {
                            id: id.to_string(),
                            name,
                            path: format!("/direct/t/{id}/"),
                            priority: false,
                        });
                        self.cfg.save();
                    }
                }
            }
            "unpin" => {
                let id = s("id");
                self.cfg.pins.retain(|p| p.id != id);
                self.pin_unread.remove(&id);
                self.cfg.save();
            }
            "pinPriority" => {
                let id = s("id");
                let on = v.get("on").and_then(Value::as_bool).unwrap_or(false);
                if let Some(p) = self.cfg.pins.iter_mut().find(|p| p.id == id) {
                    p.priority = on;
                    self.cfg.save();
                }
            }
            "priorityAdd" => {
                let name: String = s("name").trim().chars().take(60).collect();
                if !name.is_empty() && !self.cfg.priority.iter().any(|p| norm(p) == norm(&name)) {
                    self.cfg.priority.push(name);
                    self.cfg.save();
                }
            }
            "priorityRemove" => {
                let name = s("name");
                self.cfg.priority.retain(|p| *p != name);
                self.cfg.save();
            }
            "preview" => {
                let file = s("sound");
                self.stop_ring();
                sound::play(&file, false);
            }
            "setting" => {
                let key = s("key");
                if key.starts_with("sound_") {
                    let val = s("value");
                    let ok = if key == "sound_call" { sound::is_call_sound(&val) } else { sound::is_message_sound(&val) };
                    if ok {
                        match key.as_str() {
                            "sound_message" => self.cfg.sound_message = val.clone(),
                            "sound_priority" => self.cfg.sound_priority = val.clone(),
                            "sound_call" => self.cfg.sound_call = val.clone(),
                            _ => return,
                        }
                        self.cfg.save();
                        sound::play(&val, false);
                    }
                    self.push_state();
                    return;
                }
                if key == "theme" {
                    let id = s("value");
                    let valid = !id.is_empty()
                        && id.len() <= 24
                        && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
                    if valid {
                        self.cfg.theme = id;
                        self.cfg.save();
                        self.apply_page_theme();
                    }
                    self.push_state();
                    return;
                }
                if key == "mode" {
                    if let Some(m) = NotifyMode::parse(&s("value")) {
                        self.set_mode(m);
                    }
                    return;
                }
                let val = v.get("value").and_then(Value::as_bool).unwrap_or(false);
                match key.as_str() {
                    "notify_messages" => self.cfg.notify_messages = val,
                    "notify_calls" => self.cfg.notify_calls = val,
                    "show_previews" => self.cfg.show_previews = val,
                    "close_to_tray" => self.cfg.close_to_tray = val,
                    "start_minimized" => self.cfg.start_minimized = val,
                    "hide_ig_nav" => {
                        self.cfg.hide_ig_nav = val;
                        let _ = self.main.evaluate_script(&format!(
                            "window.__treoSetHideNav&&window.__treoSetHideNav({val})"
                        ));
                    }
                    "start_with_windows" => {
                        if config::set_autostart(val).is_ok() {
                            self.cfg.start_with_windows = val;
                        }
                    }
                    _ => return,
                }
                self.cfg.save();
            }
            "test" => {
                if s("kind") == "call" {
                    self.start_ring();
                    self.show_card("call", "test-call", "open-call", "Test caller", "Incoming video call", "", true);
                    self.remove_later.push(("test-call".into(), Instant::now() + Duration::from_secs(8)));
                } else {
                    sound::play(&self.cfg.sound_message, false);
                    let id = self.next_card_id();
                    self.show_card(
                        "message",
                        &id,
                        &format!("go:{INBOX}"),
                        "Treogram",
                        "New message",
                        "This is what a text looks like. It slides away on its own.",
                        false,
                    );
                }
            }
            _ => {}
        }
        self.push_state();
    }

    fn on_insta(&mut self, role: Role, raw: &str) {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "notify" => {
                let kind = match s("kind").as_str() {
                    "call" => "call",
                    "missed" => "missed",
                    _ => "message",
                };
                let generic = v.get("generic").and_then(Value::as_bool).unwrap_or(false);
                let via = format!("{} tab ({})", if role == Role::Main { "visible" } else { "hidden" }, s("via"));
                self.alert(kind, s("name"), s("body"), generic, false, &via);
            }
            "call" => {
                let video = v.get("video").and_then(Value::as_bool).unwrap_or(false);
                let via = format!("{} tab (call screen)", if role == Role::Main { "visible" } else { "hidden" });
                self.alert("call", s("name"), String::new(), false, video, &via);
            }
            "typing" => {
                let names: Vec<String> = v
                    .get("names")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .filter(|n| !n.trim().is_empty() && n.len() <= 80)
                            .take(10)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                self.typing.insert(role, (names, Instant::now()));
                self.update_typing();
            }
            "callEnded" => {
                self.stop_ring();
                self.remove_card("call");
                self.log("call screen closed: ringing stopped");
            }
            "inbox" => {
                // Prefer the visible tab's list while it's on Messages (it's the freshest).
                if role == Role::Main {
                    self.main_inbox_at = Some(Instant::now());
                } else if self.main_inbox_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
                    return;
                }
                let cut = |x: &Value, k: &str, n: usize| -> String {
                    x.get(k).and_then(Value::as_str).unwrap_or("").chars().take(n).collect()
                };
                if let Some(rows) = v.get("rows").and_then(Value::as_array) {
                    self.chats = rows
                        .iter()
                        .take(50)
                        .map(|r| ChatRow {
                            name: cut(r, "name", 80),
                            preview: cut(r, "preview", 200),
                            time: cut(r, "time", 12),
                            unread: r.get("unread").and_then(Value::as_bool).unwrap_or(false),
                        })
                        .filter(|r| !r.name.is_empty())
                        .collect();
                    let top = self.chats.first().map(|c| format!("{} | {}", c.name, c.preview)).unwrap_or_default();
                    if top != self.inbox_top {
                        if !self.inbox_top.is_empty() {
                            let who = self.chats.first().map(|c| c.name.clone()).unwrap_or_default();
                            self.log(&format!(
                                "inbox changed ({} tab): top chat is now {who}",
                                if role == Role::Main { "visible" } else { "hidden" }
                            ));
                        }
                        self.inbox_top = top;
                    }
                    self.push_state();
                }
            }
            "diag" if role == Role::Main => {
                let mut report = v["report"].clone();
                if let Some(obj) = report.as_object_mut() {
                    obj.insert(
                        "treogram".into(),
                        json!({ "chatsInSidebar": self.chats.len(), "avatars": self.avatars.len(),
                                "watcherLoggedIn": self.watcher_logged_in }),
                    );
                }
                if let Ok(text) = serde_json::to_string_pretty(&report) {
                    if text.len() < 100_000 {
                        let _ = std::fs::write(config::data_dir().join("layout-report.json"), text);
                    }
                }
            }
            "avatar" => {
                let name = norm(&s("name"));
                let url = s("url");
                let ok = !name.is_empty()
                    && name.len() <= 80
                    && url.starts_with("data:image/jpeg;base64,")
                    && url.len() < 60_000
                    && (self.avatars.len() < 150 || self.avatars.contains_key(&name));
                if ok && self.avatars.get(&name) != Some(&url) {
                    self.send_avatar(&name, &url);
                    self.avatars.insert(name, url);
                }
            }
            "page" => {
                let logged = v.get("loggedIn").and_then(Value::as_bool).unwrap_or(false);
                match role {
                    Role::Main => {
                        self.page_path = s("path");
                        self.page_chat = s("chat");
                        let theme = s("theme");
                        if theme == "dark" || theme == "light" {
                            self.page_theme = theme;
                        }
                        let profile = s("profile");
                        if valid_path(&profile) && profile.len() > 2 {
                            self.profile_path = profile;
                        }
                        let was = self.logged_in;
                        self.logged_in = Some(logged);
                        // Opening a pinned chat clears its badge.
                        if let Some(p) = self.cfg.pins.iter().find(|p| self.page_path.starts_with(&p.path)) {
                            self.pin_unread.remove(&p.id);
                        }
                        // Just logged in? Wake the watcher up so it picks up the session.
                        if logged && was != Some(true) && self.watcher_logged_in == Some(false) {
                            let _ = self.watcher.load_url(&format!("{IG}{INBOX}"));
                        }
                    }
                    Role::Watcher => self.watcher_logged_in = Some(logged),
                }
                self.refresh_badges();
                self.push_state();
            }
            _ => {}
        }
    }

    fn on_title(&mut self, role: Role, title: &str) {
        let n = unread_from_title(title);
        match role {
            Role::Main => self.unread_main = n,
            Role::Watcher => self.unread_watcher = n,
        }
        self.refresh_badges();
        self.push_state();
    }

    fn on_tick(&mut self) {
        self.ticks += 1;
        if self.show_request.exists() {
            let _ = std::fs::remove_file(&self.show_request);
            self.show_window();
        }
        let now = Instant::now();
        if self.ringing_until.is_some_and(|t| t <= now) {
            self.stop_ring();
            self.remove_card("call");
        }
        let due: Vec<String> = self.remove_later.iter().filter(|(_, at)| *at <= now).map(|(t, _)| t.clone()).collect();
        self.remove_later.retain(|(_, at)| *at > now);
        for id in due {
            if id == "test-call" {
                self.stop_ring();
            }
            self.remove_card(&id);
        }
        self.update_typing();
        // Refresh the watcher every 45 minutes so its live connection never goes stale.
        if self.ticks % (45 * 30) == 0 {
            let _ = self.watcher.load_url(&format!("{IG}{INBOX}"));
        }
    }
}

// ───────────────────────────── main ─────────────────────────────

fn main() {
    let data = config::data_dir();
    let _ = std::fs::create_dir_all(&data);
    webview2::install_panic_dialog("Treogram", data.clone());
    let show_request = data.join("show.request");

    // One copy at a time: a second launch just brings the first window forward.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("instance.lock"));
    let _lock = match lock {
        Ok(f) if f.try_lock().is_ok() => f,
        _ => {
            let _ = std::fs::write(&show_request, b"1");
            return;
        }
    };

    // Everything is drawn with WebView2: install it first if this PC lacks it.
    if !webview2::ensure("Treogram") {
        return;
    }

    let mut cfg = Config::load();
    // The first sound set's defaults (pop + chime) were too sharp: move to the soft ones.
    if cfg.sound_message == "pop" && cfg.sound_priority == "chime" {
        cfg.sound_message = sound::DEFAULT_MESSAGE.into();
        cfg.sound_priority = sound::DEFAULT_PRIORITY.into();
        cfg.save();
    }
    if cfg.sound_priority == "chime" || (cfg.sound_priority == "warm" && !cfg.bell_offered) {
        cfg.sound_priority = "bell".into();
    }
    if !cfg.bell_offered {
        cfg.bell_offered = true;
        cfg.save();
    }
    // Older versions stored Windows sound file names; switch those to Treogram's own sounds.
    if !sound::is_message_sound(&cfg.sound_message)
        || !sound::is_message_sound(&cfg.sound_priority)
        || !sound::is_call_sound(&cfg.sound_call)
    {
        if !sound::is_message_sound(&cfg.sound_message) {
            cfg.sound_message = sound::DEFAULT_MESSAGE.into();
        }
        if !sound::is_message_sound(&cfg.sound_priority) {
            cfg.sound_priority = sound::DEFAULT_PRIORITY.into();
        }
        if !sound::is_call_sound(&cfg.sound_call) {
            cfg.sound_call = sound::DEFAULT_CALL.into();
        }
        cfg.save();
    }
    if cfg.start_with_windows {
        let _ = config::set_autostart(true); // keep the path current if the exe moved
    }
    let start_hidden = cfg.start_minimized || std::env::args().any(|a| a == "--minimized");

    let icon_png = data.join("icon.png");
    let _ = icon::write_png(&icon_png, 256);
    notify::register_app_id(&icon_png);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Treogram")
        .with_inner_size(TaoLogicalSize::new(1320.0, 860.0))
        .with_min_inner_size(TaoLogicalSize::new(900.0, 600.0))
        .with_window_icon(WindowIcon::from_rgba(icon::rgba(32), 32, 32).ok())
        .with_taskbar_icon(WindowIcon::from_rgba(icon::rgba(256), 256, 256).ok())
        .with_visible(!start_hidden)
        .build(&event_loop)
        .expect("failed to create window");

    let mut ctx = WebContext::new(Some(data.join("WebView")));
    // Creation order = stacking order: the watcher sits underneath the visible page.
    let watcher = build_instagram(&mut ctx, &window, Role::Watcher, false, &cfg.theme, &proxy).expect("watcher webview");
    let main_view = build_instagram(&mut ctx, &window, Role::Main, cfg.hide_ig_nav, &cfg.theme, &proxy).expect("main webview");
    let sidebar = build_sidebar(&mut ctx, &window, &cfg.theme, &proxy).expect("sidebar webview");
    let popup = popup::Popup::new(&event_loop, &mut ctx, proxy.clone(), UserEvent::Popup);

    // ---- tray
    let open_item = MenuItem::new("Open Treogram", true, None);
    let all_item = CheckMenuItem::new("Everyone can reach me", true, cfg.mode == NotifyMode::All, None);
    let prio_item = CheckMenuItem::new("Hearts only", true, cfg.mode == NotifyMode::Priority, None);
    let mute_item = CheckMenuItem::new("Do not disturb", true, cfg.mode == NotifyMode::Mute, None);
    let quit_item = MenuItem::new("Quit Treogram", true, None);
    let tray_menu = Menu::new();
    let _ = tray_menu.append_items(&[
        &open_item,
        &PredefinedMenuItem::separator(),
        &all_item,
        &prio_item,
        &mute_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Treogram")
        .with_icon(tray_icon::Icon::from_rgba(icon::rgba(32), 32, 32).expect("tray icon"))
        .build()
        .expect("tray");
    {
        let p = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::Tray(e));
        }));
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::Menu(e));
        }));
        let p = proxy.clone();
        std::thread::spawn(move || {
            while p.send_event(UserEvent::Tick).is_ok() {
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }

    let mut app = App {
        window,
        sidebar,
        main: main_view,
        watcher,
        tray,
        menu: TrayMenu {
            open: open_item.id().clone(),
            quit: quit_item.id().clone(),
            all: all_item,
            priority: prio_item,
            mute: mute_item,
        },
        popup,
        card_launch: HashMap::new(),
        show_request,
        cfg,
        sidebar_ready: false,
        focused: !start_hidden,
        activity: VecDeque::new(),
        recent: Vec::new(),
        pin_unread: HashMap::new(),
        page_path: INBOX.into(),
        page_chat: String::new(),
        page_theme: String::new(),
        profile_path: String::new(),
        avatars: HashMap::new(),
        chats: Vec::new(),
        logged_in: None,
        watcher_logged_in: None,
        unread_main: 0,
        unread_watcher: 0,
        card_seq: 0,
        remove_later: Vec::new(),
        ringing_until: None,
        main_inbox_at: None,
        inbox_top: String::new(),
        typing: HashMap::new(),
        shown_typing: HashSet::new(),
        ticks: 0,
    };
    app.layout();
    app.refresh_badges();

    event_loop.run(move |event, _, control_flow| {
        let _keep_alive = &ctx; // webview profile must outlive the views
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { window_id, event, .. } if window_id == app.window.id() => match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => app.layout(),
                WindowEvent::Focused(f) => app.focused = f,
                WindowEvent::CloseRequested => {
                    if app.cfg.close_to_tray {
                        app.window.set_visible(false);
                        app.tray_tip();
                    } else {
                        *control_flow = ControlFlow::Exit;
                    }
                }
                _ => {}
            },
            Event::UserEvent(ev) => match ev {
                UserEvent::Sidebar(m) => app.on_sidebar(&m),
                UserEvent::Insta(role, m) => app.on_insta(role, &m),
                UserEvent::Title(role, t) => app.on_title(role, &t),
                UserEvent::Popup(m) => app.on_popup(&m),
                UserEvent::Tick => app.on_tick(),
                UserEvent::Tray(TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                })
                | UserEvent::Tray(TrayIconEvent::DoubleClick { .. }) => app.show_window(),
                UserEvent::Tray(_) => {}
                UserEvent::Menu(e) => {
                    if e.id == app.menu.open {
                        app.show_window();
                    } else if e.id == app.menu.quit {
                        *control_flow = ControlFlow::Exit;
                    } else if e.id == *app.menu.all.id() {
                        app.set_mode(NotifyMode::All);
                    } else if e.id == *app.menu.priority.id() {
                        app.set_mode(NotifyMode::Priority);
                    } else if e.id == *app.menu.mute.id() {
                        app.set_mode(NotifyMode::Mute);
                    }
                }
            },
            _ => {}
        }
    });
}
