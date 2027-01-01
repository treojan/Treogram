//! Treogram: a Discord-style desktop shell around Instagram, with native Windows
//! notifications, a command palette, deep customisation and signed automatic updates.
//!
//! Layout (one native window, three WebView2 views, plus two secondary windows):
//!   ┌────────────┬───────────────────────────────┐
//!   │  sidebar   │   instagram.com (visible)      │   Settings window (on demand)
//!   │            │   + hidden "watcher" tab below │   Pop-up cards (corner window)
//!   └────────────┴───────────────────────────────┘
//! The watcher is a second Instagram tab parked on the inbox so new messages are
//! detected even while you're scrolling Reels or the window is in the tray.
//! docs/v2-spec.md describes every message exchanged between these views and this hub.

use crate::{config, icon, integrations, look, native, notify, popup, settings, sound, updater, webview2};

use base64::Engine;
use config::{Bookmark, Config, CustomSound, CustomTheme, NotifyMode, Pin, Profile, Shortcut};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tao::{
    dpi::{LogicalSize as TaoLogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon as WindowIcon, UserAttentionType, Window, WindowBuilder},
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};
use wry::{
    MemoryUsageLevel, NewWindowResponse, PermissionKind, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{LogicalPosition, LogicalSize},
    http::Request,
};

const IG: &str = "https://www.instagram.com";
const INBOX: &str = "/direct/inbox/";
const COMPACT_W: f64 = 72.0;
const SIDEBAR_HTML: &str = include_str!("../ui/sidebar.html");
const SETTINGS_HTML: &str = include_str!("../ui/settings.html");
const INSTA_JS: &str = include_str!("../ui/instagram.js");
const ENHANCE_JS: &str = include_str!("../ui/enhance.js");
const MEDIA_JS: &str = include_str!("../ui/media.js");
const FEED_JS: &str = include_str!("../ui/feed.js");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const BACKUP_LIMIT: usize = 128 * 1024 * 1024;
const REPO_URL: &str = "https://github.com/treojan/Treogram";
/// Remove Edge's mini-menus so Treogram can supply its own right-click menu.
// Autoplay without a gesture: a Notes song opened from the sidebar or palette is started by
// Treogram, not by a click inside the page, and would otherwise stay silent.
const BASE_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";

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
    Settings(String),
    Integration(u64, Value),
    Update(updater::Status),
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
    status: &'static str,
    generic: bool,
}

struct Recent {
    kind: String,
    name: String,
    body: String,
    at: Instant,
}

impl Recent {
    fn matches(&self, kind: &str, name: &str, body: &str) -> bool {
        if self.kind != kind {
            return false;
        }
        if kind == "call" {
            return self.name == name || self.name == "someone" || name == "someone";
        }
        // The inbox preview may be shorter than the web notification. Identical messages
        // from different people, or a new message quoting an older one, are distinct.
        self.name == name && (self.body == body || (body.len() > 3 && self.body.len() > 3
            && (self.body.strip_suffix('…').is_some_and(|prefix| body.starts_with(prefix))
                || body.strip_suffix('…').is_some_and(|prefix| self.body.starts_with(prefix)))))
    }
}

fn alert_filter(cfg: &Config, kind: &str, name: &str, body: &str, priority: bool, minute: u32) -> Option<&'static str> {
    if cfg.is_muted_chat(name) {
        return Some("Muted chat");
    }
    if kind == "message" && cfg.has_muted_word(body).is_some() {
        return Some("Muted word");
    }
    let enabled = match kind {
        "call" => cfg.notify_calls,
        "missed" => cfg.notify_missed,
        _ => cfg.notify_messages,
    };
    if !enabled {
        return Some("Alerts off");
    }
    match cfg.mode {
        NotifyMode::Mute => return Some("Do not disturb"),
        NotifyMode::Priority if !priority => return Some("Hearts only"),
        _ => {}
    }
    let q = &cfg.quiet;
    if q.contains(minute) && !(priority && q.allow_priority || kind == "call" && q.allow_calls) {
        return Some("Quiet hours");
    }
    None
}

struct TrayMenu {
    open: MenuId,
    settings: MenuId,
    pause: MenuId,
    quit: MenuId,
    all: CheckMenuItem,
    priority: CheckMenuItem,
    mute: CheckMenuItem,
    focus: CheckMenuItem,
}

/// What the event loop should do after a handler ran.
#[derive(PartialEq, Eq, Clone, Copy)]
enum After {
    Nothing,
    OpenSettings,
    Exit,
}

struct App {
    window: Window,
    ctx: WebContext,
    browser_args: String,
    sidebar: WebView,
    main: WebView,
    watcher: Option<WebView>,
    tray: TrayIcon,
    menu: TrayMenu,
    popup: Option<popup::Popup>,
    settings: Option<settings::SettingsWindow>,
    settings_ready: bool,
    settings_target: Option<&'static str>,
    integration_seq: u64,
    integration_busy: bool,
    updater: updater::Updater,
    update: updater::Status,
    proxy: EventLoopProxy<UserEvent>,
    /// What clicking each pop-up card does ("go:/path" or "open-call").
    card_launch: HashMap<String, String>,
    show_request: PathBuf,
    after: After,

    cfg: Config,
    started: Instant,
    healthy: bool,
    sidebar_ready: bool,
    sidebar_overlay: bool,
    sidebar_preview: Option<u32>,
    focused: bool,
    hidden_trimmed: bool,
    window_dirty: Option<Instant>,
    chat_bg_image: Option<String>,
    activity: VecDeque<Activity>,
    recent: Vec<Recent>,
    pin_unread: HashMap<String, u32>,
    page_path: String,
    page_title: String,
    page_chat: String,
    pending_chat: Option<(String, String, Instant)>,
    page_theme: String,
    profile_path: String,
    /// Inbox profile pictures (tiny data: URLs), keyed by lower-cased name.
    avatars: HashMap<String, String>,
    /// Latest inbox list from the watcher tab.
    chats: Vec<ChatRow>,
    /// Latest Instagram Notes row (your note + friends'), mirrored into the sidebar.
    notes: Vec<Value>,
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

/// A path on instagram.com that the UI may navigate to.
fn valid_path(p: &str) -> bool {
    p.starts_with('/')
        && !p.starts_with("//")
        && p.len() < 300
        && p.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.~?=&%+".contains(c))
}

fn thread_id(path: &str) -> Option<&str> {
    let id = path.strip_prefix("/direct/t/")?.split(['/', '?']).next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(id)
}

// The phone opens the current Instagram conversation. Encode only its canonical
// path locally. No message contents, login data, URL parameters or remote service.
fn phone_link(path: &str) -> Option<String> {
    let clean = path.split(['?', '#']).next()?.trim_end_matches('/');
    let id = thread_id(clean)?;
    if id.len() > 128 || clean != format!("/direct/t/{id}") { return None; }
    Some(format!("{IG}/direct/t/{id}/"))
}

fn phone_qr(link: &str) -> Option<String> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let qr = QrCode::encode_text(link, QrCodeEcc::Medium).ok()?;
    let size = qr.size() + 8; // white quiet zone of four modules per side
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            pixels.push(if qr.get_module(x - 4, y - 4) { 0 } else { 255 });
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size as u32, size as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(format!("data:image/png;base64,{}", b64_enc(&bytes)))
}

fn unread_from_title(title: &str) -> u32 {
    title
        .strip_prefix('(')
        .and_then(|r| r.split(')').next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A short unique id (base36 of the time in ms).
fn new_id(prefix: &str) -> String {
    let mut n = now_ms();
    let mut s = String::new();
    while n > 0 {
        let d = (n % 36) as u32;
        s.insert(0, char::from_digit(d, 36).unwrap_or('0'));
        n /= 36;
    }
    format!("{prefix}{s}")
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
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Percent-encode a search query for a URL.
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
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

fn b64(s: &str) -> Option<Vec<u8>> {
    let s = s.split_once("base64,").map(|(_, d)| d).unwrap_or(s);
    base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()
}

fn b64_enc(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_handoff_only_encodes_the_conversation() {
        let link = phone_link("/direct/t/12345/?token=private#item").unwrap();
        assert_eq!(link, "https://www.instagram.com/direct/t/12345/");
        assert!(phone_qr(&link).unwrap().starts_with("data:image/png;base64,iVBOR"));
        for bad in ["/direct/t/", "/direct/t/123/item/4", "/direct/t/../", "/direct/inbox/", "//other.example"] {
            assert!(phone_link(bad).is_none());
        }
    }

    #[test]
    fn distinct_senders_and_messages_are_preserved() {
        let r = Recent { kind: "message".into(), name: "alex".into(), body: "see you soon".into(), at: Instant::now() };
        assert!(!r.matches("message", "erin", "see you soon"));
        assert!(!r.matches("message", "alex", "see you soon at school"));
        assert!(r.matches("message", "alex", "see you…"));
        assert!(r.matches("message", "alex", "see you soon"));
    }

    #[test]
    fn call_preferences_are_independent_and_muting_applies_to_calls() {
        let mut cfg = Config { notify_calls: false, notify_missed: true, ..Config::default() };
        assert_eq!(alert_filter(&cfg, "missed", "Alex", "", false, 100), None);
        assert_eq!(alert_filter(&cfg, "call", "Alex", "", false, 100), Some("Alerts off"));
        cfg.notify_calls = true;
        cfg.muted_chats.push(" Alex ".into());
        assert_eq!(alert_filter(&cfg, "call", "alex", "", true, 100), Some("Muted chat"));
        cfg.priority.push("Al".into());
        assert!(!cfg.is_priority("Alex"));
        cfg.mode = NotifyMode::Mute;
        assert_eq!(alert_filter(&cfg, "call", "Al", "", true, 100), Some("Do not disturb"));
    }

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

    #[test]
    fn search_paths_are_navigable() {
        let p = format!("/explore/search/keyword/?q={}", url_encode("cats & dogs/ü"));
        assert!(valid_path(&p), "{p}");
        assert!(!valid_path("//evil.com"));
        assert!(!valid_path("/a\"b"));
    }

    #[test]
    fn ids_are_valid_config_ids() {
        assert!(config::valid_id(&new_id("custom-")));
    }
}

// ───────────────────────────── webview builders ─────────────────────────────

fn page_script(role: Role, cfg: &Config, look: &Value) -> String {
    let role_name = if role == Role::Main { "main" } else { "watcher" };
    let hide_nav = role == Role::Main && cfg.hide_ig_nav;
    let mut script = format!(
        "window.__TREO_ROLE = \"{role_name}\";\nwindow.__TREO_HIDE_NAV = {hide_nav};\nwindow.__TREO_LOOK = {look};\n{}\n{INSTA_JS}\n",
        look::THEMES_JS
    );
    if role == Role::Main {
        for js in [ENHANCE_JS, MEDIA_JS, FEED_JS] {
            script.push_str(js);
            script.push_str("\n;\n");
        }
    }
    script
}

fn build_instagram(
    ctx: &mut WebContext,
    window: &Window,
    role: Role,
    cfg: &Config,
    look: &Value,
    start: &str,
    args: &str,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let script = page_script(role, cfg, look);
    let ipc_proxy = proxy.clone();
    let title_proxy = proxy.clone();
    let is_main = role == Role::Main;

    WebViewBuilder::new_with_web_context(ctx)
        .with_url(format!("{IG}{start}"))
        .with_background_color((0, 0, 0, 255))
        .with_initialization_script(script)
        .with_additional_browser_args(args)
        .with_ipc_handler(move |req: Request<String>| {
            // Only trust messages from Instagram frames (not ads/iframes from elsewhere).
            let from_ig = req.uri().scheme_str() == Some("https")
                && req.uri().host().is_some_and(|h| under(&h.to_ascii_lowercase(), "instagram.com"));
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
            PermissionKind::Microphone | PermissionKind::Camera if is_main => PermissionResponse::Default,
            PermissionKind::Microphone | PermissionKind::Camera => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        })
        .build_as_child(window)
}

fn build_sidebar(ctx: &mut WebContext, window: &Window, look: &Value, args: &str, proxy: &EventLoopProxy<UserEvent>) -> wry::Result<WebView> {
    let p = proxy.clone();
    let html = SIDEBAR_HTML.replace(
        "/*__THEMES__*/",
        &format!("{}\nwindow.__TREO_THEME = {};\nwindow.__TREO_LOOK = {look};", look::THEMES_JS, json!(look["themeId"])),
    );
    let bg = look["theme"]["bg"].as_str().and_then(native::parse_hex).unwrap_or((9, 9, 11));
    WebViewBuilder::new_with_web_context(ctx)
        .with_html(html)
        .with_background_color((bg.0, bg.1, bg.2, 255))
        .with_hotkeys_zoom(false)
        .with_additional_browser_args(args)
        .with_ipc_handler(move |req: Request<String>| {
            let _ = p.send_event(UserEvent::Sidebar(req.into_body()));
        })
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .build_as_child(window)
}

/// Window and taskbar icons: the user's own picture, or Treogram's.
fn app_icons(cfg: &Config) -> (Option<WindowIcon>, Option<WindowIcon>, Option<tray_icon::Icon>) {
    let custom = (cfg.app_icon == "custom")
        .then(|| std::fs::read(config::data_dir().join("custom-icon.png")).ok())
        .flatten()
        .and_then(|b| native::decode_png(&b));
    let (small, big) = match custom {
        Some((w, h, rgba)) => (native::resize_rgba(&rgba, w, h, 32, 32), native::resize_rgba(&rgba, w, h, 256, 256)),
        None => (icon::rgba(32), icon::rgba(256)),
    };
    (
        WindowIcon::from_rgba(small.clone(), 32, 32).ok(),
        WindowIcon::from_rgba(big, 256, 256).ok(),
        tray_icon::Icon::from_rgba(small, 32, 32).ok(),
    )
}

fn browser_args(cfg: &Config) -> String {
    let mut a = BASE_BROWSER_ARGS.to_string();
    if !cfg.gpu {
        a.push_str(" --disable-gpu --disable-gpu-compositing");
    }
    // Development only: TREOGRAM_DEBUG_PORT=9222 exposes the pages to Chrome DevTools Protocol
    // on localhost, to inspect how Instagram builds a page. Never compiled into release builds.
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("TREOGRAM_DEBUG_PORT").ok().and_then(|p| p.parse::<u16>().ok()) {
        a.push_str(&format!(" --remote-debugging-port={port} --remote-allow-origins=http://127.0.0.1:{port}"));
    }
    a
}

fn start_path(cfg: &Config) -> String {
    match cfg.start_page.as_str() {
        "home" => "/".into(),
        "last" if valid_path(&cfg.last_page) && !cfg.last_page.is_empty() => cfg.last_page.clone(),
        _ => INBOX.into(),
    }
}

// ───────────────────────────── app logic ─────────────────────────────

impl App {
    fn side_width(&self, total: f64) -> f64 {
        let w = if self.cfg.sidebar_mode == "compact" && !self.sidebar_overlay {
            COMPACT_W
        } else {
            self.sidebar_preview.unwrap_or(self.cfg.sidebar_width) as f64
        };
        (w * self.cfg.ui_scale as f64 / 100.0).min(total * 0.6)
    }

    fn layout(&self) {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let side = self.side_width(size.width);
        let rect = |x: f64, w: f64| Rect {
            position: LogicalPosition::new(x, 0.0).into(),
            size: LogicalSize::new(w.max(0.0), size.height).into(),
        };
        let (side_x, page_x) = if self.cfg.sidebar_side == "right" { (size.width - side, 0.0) } else { (0.0, side) };
        let _ = self.sidebar.set_bounds(rect(side_x, side));
        let _ = self.main.set_bounds(rect(page_x, size.width - side));
        if let Some(w) = &self.watcher {
            let _ = w.set_bounds(rect(page_x, size.width - side));
        }
    }

    fn show_window(&mut self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
        self.set_trimmed(false);
    }

    fn hide_to_tray(&mut self) {
        self.window.set_visible(false);
        self.set_trimmed(true);
        self.tray_tip();
    }

    /// While hidden in the tray, ask WebView2 to give memory back.
    fn set_trimmed(&mut self, hidden: bool) {
        let want = hidden && self.cfg.trim_when_hidden;
        if want == self.hidden_trimmed {
            return;
        }
        self.hidden_trimmed = want;
        let level = if want { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal };
        let _ = self.main.set_memory_usage_level(level);
        let _ = self.sidebar.set_memory_usage_level(level);
    }

    fn unread(&self) -> u32 {
        if self.watcher.is_some() && self.watcher_logged_in == Some(true) {
            self.unread_watcher.max(self.unread_main)
        } else {
            self.unread_main
        }
    }

    fn main_on_ig(&self) -> bool {
        self.main.url().map(|u| is_instagram(&u)).unwrap_or(false)
    }

    fn navigate(&self, path: &str) {
        if !valid_path(path) {
            return;
        }
        let arg = serde_json::to_string(path).unwrap_or_default();
        if self.main_on_ig() {
            let _ = self.main.evaluate_script(&format!("(window.__treoGo||function(p){{location.assign(p)}})({arg})"));
        } else {
            let _ = self.main.load_url(&format!("{IG}{path}"));
        }
        let _ = self.main.focus();
    }

    fn toast(&self, text: &str) {
        let _ = self.main.evaluate_script(&format!("window.__treoToast&&window.__treoToast({})", json!(text)));
    }

    fn settings_toast(&self, text: &str, kind: &str) {
        if let Some(s) = &self.settings {
            s.eval(&format!("window.settings&&window.settings.toast({},{})", json!(text), json!(kind)));
        }
    }

    // ── look ────────────────────────────────────────────────────────────

    fn look(&self, with_image: bool) -> Value {
        look::build(&self.cfg, if with_image { self.chat_bg_image.as_deref() } else { None })
    }

    /// Re-apply the look everywhere: sidebar, both Instagram tabs, settings, title bars.
    fn push_look(&self) {
        let full = self.look(true);
        let _ = self.main.evaluate_script(&format!("window.__treoApply&&window.__treoApply({full})"));
        let theme = json!(full["theme"]);
        let js = format!("window.__treoSetTheme&&window.__treoSetTheme({})", if theme.is_null() { json!("instagram") } else { theme });
        if let Some(w) = &self.watcher {
            let _ = w.evaluate_script(&js);
        }
        self.apply_titlebars();
        self.push_state();
        self.push_settings_patch(json!({ "look": self.look(false), "cfg": self.cfg }));
    }

    fn titlebar_colors(&self) -> (Option<String>, bool) {
        match self.cfg.titlebar.as_str() {
            "system" => (None, true),
            "custom" => (Some(self.cfg.titlebar_color.clone()), !native::is_light(&self.cfg.titlebar_color)),
            _ => match look::palette(&self.cfg, &self.cfg.theme) {
                Some(p) => {
                    let c = p["surface"].as_str().unwrap_or("#101012").to_string();
                    let dark = p["mode"] != "light";
                    (Some(c), dark)
                }
                None => {
                    let dark = self.page_theme != "light";
                    (Some(if dark { "#000000".into() } else { "#ffffff".into() }), dark)
                }
            },
        }
    }

    fn apply_titlebars(&self) {
        let (cap, dark) = self.titlebar_colors();
        let text = cap.as_deref().map(|c| if native::is_light(c) { "#111114" } else { "#f2f2f3" });
        native::set_titlebar(self.window.hwnd(), cap.as_deref(), text, dark);
        if let Some(s) = &self.settings {
            native::set_titlebar(s.window.hwnd(), cap.as_deref(), text, dark);
        }
    }

    fn apply_zoom(&self) {
        let z = self.cfg.ui_scale as f64 / 100.0;
        let _ = self.sidebar.zoom(z);
        let _ = self.main.zoom(z);
        if let Some(s) = &self.settings {
            let _ = s.webview.zoom(z);
        }
    }

    fn apply_icons(&mut self) {
        let (small, big, tray) = app_icons(&self.cfg);
        self.window.set_window_icon(small);
        self.window.set_taskbar_icon(big);
        if let Some(s) = &self.settings {
            let (small, big, _) = app_icons(&self.cfg);
            s.window.set_window_icon(small);
            s.window.set_taskbar_icon(big);
        }
        if let Some(t) = tray {
            let _ = self.tray.set_icon(Some(t));
        }
        let png = if self.cfg.app_icon == "custom" { config::data_dir().join("custom-icon.png") } else { config::data_dir().join("icon.png") };
        notify::register_app_id(&png);
    }

    // ── state for the sidebar & settings ────────────────────────────────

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
            "look": self.look(false),
            "pins": pins,
            "activity": self.activity,
            "overlay": self.sidebar_overlay,
            "page": {
                "path": self.page_path,
                "title": self.page_title,
                "chat": self.page_chat,
                "isThread": thread_id(&self.page_path).is_some(),
            },
            "theme": self.page_theme,
            "chats": self.chats,
            "notes": self.notes,
            "sounds": self.sound_lists(),
            "profile": self.profile_path,
            "loggedIn": self.logged_in,
            "unread": self.unread(),
            "update": self.update,
            "profiles": self.cfg.profiles,
            "activeProfile": config::profile(),
            "version": VERSION,
        });
        let _ = self.sidebar.evaluate_script(&format!("window.treo&&window.treo.render({state})"));
    }

    fn sound_lists(&self) -> Value {
        let custom: Vec<Value> = self.cfg.custom_sounds.iter().map(|c| json!({"id": c.id, "name": c.name})).collect();
        let with_custom = |list: &[(&str, &str)]| -> Vec<Value> {
            let mut v: Vec<Value> = list.iter().map(|(f, l)| json!([f, l])).collect();
            v.extend(self.cfg.custom_sounds.iter().map(|c| json!([c.id, c.name])));
            v
        };
        json!({
            "message": with_custom(sound::MESSAGE_SOUNDS),
            "call": with_custom(sound::CALL_SOUNDS),
            "custom": custom,
        })
    }

    fn privacy_items(&self) -> Value {
        let data = config::data_dir();
        let prof = config::profile_dir(config::profile());
        let item = |name: &str, path: PathBuf, note: &str| {
            json!({ "name": name, "path": path.display().to_string(), "bytes": native::size_of(&path), "note": note })
        };
        let mut v = vec![
            item(
                "Settings",
                config::config_dir(),
                "Your preferences, pins, hearted people, bookmarks, shortcuts and themes. Stays on this PC unless you export a backup.",
            ),
            item(
                "Instagram session and cache",
                prof.join("WebView"),
                "Instagram sign-in, cached images, message drafts and feed preferences including local blocks and votes. Manage feed preferences separately in Tune feed.",
            ),
            item(
                "Event log",
                data.join("events.log"),
                "Who messaged or called and what Treogram did (pop-up, sound, silent). Never the message text. Rotates at 256 KB.",
            ),
            item("Sounds", data.join("sounds"), "Built-in sounds rendered to WAV, and sounds you imported."),
            item("Update downloads", data.join("updates"), "Verified Treogram updates waiting to be installed, and update history."),
        ];
        if data.join("custom-icon.png").exists() {
            v.push(item("Custom app icon", data.join("custom-icon.png"), "The picture you chose as Treogram's icon."));
        }
        if data.join("chat-bg.jpg").exists() {
            v.push(item("Chat background", data.join("chat-bg.jpg"), "The picture behind your conversations."));
        }
        if data.join("Profiles").exists() {
            v.push(item("Other accounts", data.join("Profiles"), "Separate sign-ins for your other Instagram accounts."));
        }
        if data.join("crash.log").exists() {
            v.push(item("Crash report", data.join("crash.log"), "Written only if Treogram crashes. Not sent anywhere."));
        }
        json!(v)
    }

    fn settings_stats(&self) -> Value {
        let mut stats = json!(native::stats(self.started));
        stats["gpu"] = json!(!self.browser_args.split_ascii_whitespace().any(|arg| arg == "--disable-gpu"));
        stats
    }

    fn changelog(&self) -> Value {
        json!({ "version": VERSION, "notes": self.updater.notes_for(VERSION).unwrap_or_default() })
    }

    fn icon_preview(&self) -> String {
        if self.cfg.app_icon != "custom" {
            return String::new();
        }
        std::fs::read(config::data_dir().join("custom-icon.png"))
            .ok()
            .map(|png| format!("data:image/png;base64,{}", b64_enc(&png)))
            .unwrap_or_default()
    }

    fn settings_state(&self) -> Value {
        let mut profiles = vec![json!({"id": "default", "name": "Main account"})];
        profiles.extend(self.cfg.profiles.iter().map(|p| json!({"id": p.id, "name": p.name})));
        json!({
            "cfg": self.cfg,
            "defaults": Config::default(),
            "look": self.look(false),
            "version": VERSION,
            "builtinThemes": look::builtin(),
            "sounds": self.sound_lists(),
            "actions": config::ACTIONS.iter().map(|(id, l, k)| json!([id, l, k])).collect::<Vec<_>>(),
            "menuItems": config::MENU_ITEMS.iter().map(|(id, l)| json!([id, l])).collect::<Vec<_>>(),
            "update": self.update,
            "stats": self.settings_stats(),
            "privacy": self.privacy_items(),
            "profiles": profiles,
            "activeProfile": config::profile(),
            "platform": {
                "windows": native::windows_label(),
                "webview2": webview2::version().unwrap_or_default(),
                "arch": std::env::consts::ARCH,
            },
            "repo": REPO_URL,
            // Release notes for the running version (the About page's changelog).
            "changelog": self.changelog(),
            "iconCustom": self.cfg.app_icon == "custom",
            "iconPreview": self.icon_preview(),
            "chatBgImage": self.chat_bg_image.is_some(),
            "chatBgPreview": self.chat_bg_image.as_deref().unwrap_or_default(),
        })
    }

    fn push_settings_state(&self) {
        if let (Some(s), true) = (&self.settings, self.settings_ready) {
            s.eval(&format!("window.settings&&window.settings.state({})", self.settings_state()));
        }
    }

    fn push_settings_patch(&self, patch: Value) {
        if let (Some(s), true) = (&self.settings, self.settings_ready) {
            s.eval(&format!("window.settings&&window.settings.patch({patch})"));
        }
    }

    fn send_avatar(&self, name: &str, url: &str) {
        if !self.sidebar_ready {
            return;
        }
        let (n, u) = (serde_json::to_string(name).unwrap_or_default(), serde_json::to_string(url).unwrap_or_default());
        let _ = self.sidebar.evaluate_script(&format!("window.treo&&window.treo.avatar({n},{u})"));
    }

    fn refresh_badges(&self) {
        let n = self.unread();
        let label = if n > 0 { format!("Treogram ({n})") } else { "Treogram".into() };
        self.window.set_title(&label);
        let quiet = self.cfg.quiet.contains(native::local_minute());
        let tip = match (self.cfg.mode, quiet) {
            (NotifyMode::Mute, _) => format!("{label}: do not disturb"),
            (_, true) => format!("{label}: quiet hours"),
            (NotifyMode::Priority, _) => format!("{label}: hearts only"),
            _ => label.clone(),
        };
        let _ = self.tray.set_tooltip(Some(tip));
    }

    fn sync_menus(&self) {
        self.menu.all.set_checked(self.cfg.mode == NotifyMode::All);
        self.menu.priority.set_checked(self.cfg.mode == NotifyMode::Priority);
        self.menu.mute.set_checked(self.cfg.mode == NotifyMode::Mute);
        self.menu.focus.set_checked(self.cfg.focus_mode);
    }

    fn set_mode(&mut self, mode: NotifyMode) {
        self.cfg.mode = mode;
        self.refresh_alert_settings();
        self.cfg.save();
        self.sync_menus();
        self.refresh_badges();
        self.push_state();
        self.push_settings_patch(json!({ "cfg": self.cfg }));
    }

    // ── settings changes ────────────────────────────────────────────────

    fn refresh_alert_settings(&mut self) {
        if !self.cfg.alert_history {
            self.activity.clear();
        } else if !self.cfg.show_previews {
            for entry in &mut self.activity {
                if entry.kind == "message" {
                    entry.body.clear();
                }
            }
        }
        if self.cfg.mode == NotifyMode::Mute || !self.cfg.notify_calls {
            self.stop_ring();
            self.remove_card("call");
        }
    }

    /// Change one top-level setting (validated), then apply whatever it affects.
    fn set_key(&mut self, key: &str, value: Value) -> Result<(), String> {
        const LOCKED: &[&str] = &["schema", "window", "last_page", "tray_tip_shown", "bell_offered", "custom_sounds", "profiles", "active_profile", "skipped_version"];
        if LOCKED.contains(&key) {
            return Err(format!("{key} can't be changed here"));
        }
        let mut v = serde_json::to_value(&self.cfg).map_err(|e| e.to_string())?;
        let obj = v.as_object_mut().ok_or("bad config")?;
        if !obj.contains_key(key) {
            return Err(format!("unknown setting {key}"));
        }
        obj.insert(key.to_string(), value);
        let mut new: Config = serde_json::from_value(v).map_err(|e| format!("bad value for {key}: {e}"))?;
        new.sanitize();
        let old = std::mem::replace(&mut self.cfg, new);
        self.refresh_alert_settings();
        if old.show_previews && !self.cfg.show_previews {
            let messages: Vec<_> = self.card_launch.keys().filter(|k| k.starts_with("msg:")).cloned().collect();
            for id in messages { self.remove_card(&id); }
        }

        match key {
            "start_with_windows" => {
                if config::set_autostart(self.cfg.start_with_windows).is_err() {
                    self.cfg.start_with_windows = old.start_with_windows;
                    self.settings_toast("Windows didn't allow changing the startup entry.", "error");
                }
            }
            "hide_ig_nav" => {
                let _ = self.main.evaluate_script(&format!("window.__treoSetHideNav&&window.__treoSetHideNav({})", self.cfg.hide_ig_nav));
            }
            "mode" => self.sync_menus(),
            "focus_mode" => self.sync_menus(),
            "watcher" => self.set_watcher(self.cfg.watcher),
            "app_icon" => {
                self.apply_icons();
                self.push_settings_patch(json!({ "iconCustom": self.cfg.app_icon == "custom", "iconPreview": self.icon_preview() }));
            }
            "gpu" => self.settings_toast("Restart Treogram to switch hardware acceleration.", "info"),
            "trim_when_hidden" => self.set_trimmed(!self.window.is_visible()),
            "auto_update" | "update_channel" if self.cfg.auto_update => self.check_updates(false),
            _ => {}
        }
        if ["sidebar_side", "sidebar_mode", "sidebar_width", "ui_scale"].contains(&key) {
            self.sidebar_preview = None;
            if key == "sidebar_mode" { self.sidebar_overlay = false; }
            self.layout();
        }
        if key == "ui_scale" {
            self.apply_zoom();
        }
        self.cfg.save();
        self.refresh_badges();
        self.push_look();
        Ok(())
    }

    fn reset_key(&mut self, key: &str) -> Result<(), String> {
        let d = serde_json::to_value(Config::default()).map_err(|e| e.to_string())?;
        let v = d.get(key).cloned().ok_or("unknown setting")?;
        self.set_key(key, v)
    }

    fn reset_all(&mut self) {
        let keep = self.cfg.clone();
        let mut c = Config {
            pins: keep.pins,
            priority: keep.priority,
            bookmarks: keep.bookmarks,
            collections: keep.collections,
            custom_themes: keep.custom_themes,
            custom_sounds: keep.custom_sounds,
            profiles: keep.profiles,
            active_profile: keep.active_profile,
            tray_tip_shown: true,
            bell_offered: true,
            ..Config::default()
        };
        c.sanitize();
        let _ = config::set_autostart(false);
        self.cfg = c;
        self.refresh_alert_settings();
        self.sidebar_overlay = false;
        self.sidebar_preview = None;
        self.cfg.save();
        let _ = self.main.evaluate_script(&format!("window.__treoSetHideNav&&window.__treoSetHideNav({})", self.cfg.hide_ig_nav));
        self.set_watcher(self.cfg.watcher);
        self.layout();
        self.apply_zoom();
        self.apply_icons();
        self.sync_menus();
        self.push_look();
        self.push_settings_state();
        self.settings_toast("Settings restored to defaults. Your pins, bookmarks, themes and sounds were kept.", "ok");
    }

    fn set_watcher(&mut self, on: bool) {
        if on && self.watcher.is_none() {
            let look = self.look(false);
            if let Ok(w) = build_instagram(&mut self.ctx, &self.window, Role::Watcher, &self.cfg, &look, INBOX, &self.browser_args, &self.proxy) {
                self.watcher = Some(w);
                self.layout();
                // Keep the visible page on top.
                let _ = self.main.set_visible(false);
                let _ = self.main.set_visible(true);
            }
        } else if !on {
            self.watcher = None; // dropping it closes its renderer and frees its memory
            self.watcher_logged_in = None;
            self.unread_watcher = 0;
        }
    }

    // ── updates ─────────────────────────────────────────────────────────

    fn check_updates(&self, manual: bool) {
        if !manual && !self.cfg.auto_update {
            return;
        }
        self.updater.check(&self.cfg.update_channel, &self.cfg.skipped_version, self.cfg.auto_update, manual);
    }

    fn on_update(&mut self, s: updater::Status) {
        let became_ready = s.state == "ready" && self.update.state != "ready";
        self.update = s;
        self.push_state();
        let mut patch = json!({ "update": self.update });
        if !matches!(self.update.state.as_str(), "checking" | "downloading") {
            patch["changelog"] = self.changelog();
        }
        self.push_settings_patch(patch);
        if became_ready {
            self.log(&format!("update {} downloaded and verified", self.update.version));
            // Hidden in the tray, nothing ringing: a quiet moment to update.
            if self.cfg.auto_update && !self.window.is_visible() && self.settings.is_none() && self.ringing_until.is_none() {
                let hidden = config::data_dir().join("updates").join("relaunch-hidden");
                let _ = std::fs::write(&hidden, b"1");
                if self.updater.install_now(&self.cfg.update_channel, &self.cfg.skipped_version).is_ok() {
                    self.after = After::Exit;
                } else {
                    let _ = std::fs::remove_file(hidden);
                }
            }
        }
    }

    // ── misc ────────────────────────────────────────────────────────────

    /// Have we already alerted for this recently? (Instagram may report the same
    /// message via web notification, the inbox list, and both tabs.)
    fn is_duplicate(&mut self, kind: &str, name: &str, body: &str) -> bool {
        let now = Instant::now();
        self.recent
            .retain(|r| now.duration_since(r.at) < Duration::from_secs(if r.kind == "call" { 60 } else { 30 }));
        let (n, b) = (norm(name), norm(body));
        let dup = self.recent.iter().any(|r| r.matches(kind, &n, &b));
        if !dup {
            self.recent.push(Recent { kind: kind.into(), name: n, body: b, at: now });
        }
        dup
    }

    fn pin_for_sender(&self, sender: &str) -> Option<&Pin> {
        let s = norm(sender);
        self.cfg.pins.iter().find(|p| {
            let n = norm(&p.name);
            !n.is_empty() && s == n
        })
    }

    fn alert(&mut self, kind: &str, mut name: String, mut body: String, generic: bool, video: Option<bool>, via: &str) {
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

        let filter = alert_filter(&self.cfg, kind, &name, &body, priority, native::local_minute());
        if kind == "missed" {
            self.stop_ring();
            self.remove_card("call");
            self.recent.retain(|r| r.kind != "call");
        }
        let call_label = match video {
            Some(true) => "Incoming video call",
            Some(false) => "Incoming audio call",
            None => "Incoming call",
        };
        let label = match kind {
            "call" => call_label.into(),
            "missed" => "Missed call".into(),
            _ if !self.cfg.show_previews || matches!(filter, Some("Muted word" | "Muted chat")) => String::new(),
            _ => body.clone(),
        };
        if self.cfg.alert_history {
            let status = filter.unwrap_or(if kind == "message" && chat_open { "Chat open" } else { "" });
            self.activity.push_front(Activity { kind: kind.into(), name: name.clone(), body: label, ts: now_ms(), priority, status, generic });
            self.activity.truncate(50);
        }

        if kind == "message" && !chat_open {
            if let Some((id, _)) = &pin {
                *self.pin_unread.entry(id.clone()).or_default() += 1;
            }
        }

        let decision = if let Some(why) = &filter {
            format!("silent ({why})")
        } else if kind == "message" && chat_open {
            "silent (that chat is open on screen)".to_string()
        } else {
            // 1. Sound — always, so you hear it even with the window open.
            match kind {
                "call" => self.start_ring(),
                "missed" => {
                    self.stop_ring();
                    sound::play(&self.cfg.sound_missed, false);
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
                    _ if !generic && name != "Someone" => format!("chat:{name}"),
                    _ => format!("go:{INBOX}"),
                };
                let shown_body = if kind == "message" && !self.cfg.show_previews && !generic {
                    "Sent you a message".to_string()
                } else {
                    body.clone()
                };
                let (card_kind, sub, text, id) = match kind {
                    "call" => ("call", call_label.to_string(), String::new(), "call".to_string()),
                    "missed" => (
                        "missed",
                        "Missed call".to_string(),
                        if norm(&body).contains("missed") { String::new() } else { body.clone() },
                        self.next_card_id(),
                    ),
                    // One card per person: a newer text from them updates it in place.
                    _ => (if priority { "heart" } else { "message" }, "New message".to_string(), shown_body, format!("msg:{}", norm(&name))),
                };
                self.show_card(card_kind, &id, &launch, &name, &sub, &text, kind == "call");
                "pop-up + sound".to_string()
            }
        };
        if filter.is_none() && !chat_open {
            if kind == "call" {
                self.window.request_user_attention(Some(UserAttentionType::Critical));
            } else if !window_active {
                self.window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        self.log(&format!("{kind} from {name}{} via {via}: {decision}", if priority { " (hearted)" } else { "" }));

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
        let quiet = self.cfg.quiet.contains(native::local_minute());
        want.retain(|n| {
            let priority = self.cfg.is_priority(n);
            let mode_ok = match self.cfg.mode {
                NotifyMode::All => true,
                NotifyMode::Priority => priority,
                NotifyMode::Mute => false,
            };
            let viewing_pin = self.pin_for_sender(n).is_some_and(|p| self.page_path.starts_with(p.path.as_str()));
            let chat_open = window_active
                && self.page_path.starts_with("/direct/t/")
                && (viewing_pin || (!self.page_chat.is_empty() && norm(&self.page_chat) == norm(n)));
            let quiet_ok = !quiet || (priority && self.cfg.quiet.allow_priority);
            mode_ok && quiet_ok && self.cfg.notify_messages && self.cfg.notify_typing && !self.cfg.is_muted_chat(n) && !chat_open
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
                let launch = self.pin_for_sender(&n).map(|p| format!("go:{}", p.path)).unwrap_or_else(|| format!("go:{INBOX}"));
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
        let stamp = format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{stamp}  [{}] {line}", config::profile());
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
        let secs = self.cfg.card_seconds as u64;
        let card = json!({
            "id": id, "kind": kind, "name": name, "sub": sub, "body": body,
            "avatar": self.avatar_for(name), "initials": initials(name),
            "reduced": self.cfg.reduced_motion,
            "sticky": sticky, "ms": if kind == "heart" { (secs + 2) * 1000 } else { secs * 1000 },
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
        if let Some(name) = action.strip_prefix("chat:") {
            self.open_chat(name, "");
        } else if let Some(path) = action.strip_prefix("go:") {
            self.navigate(path);
        } else {
            let _ = self.main.focus();
        }
    }

    fn test_alert(&mut self, kind: &str) {
        if kind == "call" {
            self.start_ring();
            self.show_card("call", "test-call", "open-call", "Test caller", "Incoming video call", "", true);
            self.remove_later.push(("test-call".into(), Instant::now() + Duration::from_secs(8)));
        } else {
            sound::play(&self.cfg.sound_message, false);
            let id = self.next_card_id();
            self.show_card("message", &id, &format!("go:{INBOX}"), "Treogram", "New message", "This is what a text looks like. It slides away on its own.", false);
        }
    }

    // ── palette ─────────────────────────────────────────────────────────

    fn palette_items(&self) -> Value {
        let mut v: Vec<Value> = Vec::new();
        let mut add = |group: &str, kind: &str, value: &str, title: &str, sub: &str| {
            v.push(json!({ "group": group, "kind": kind, "value": value, "title": title, "sub": sub }));
        };
        let distracting = self.cfg.focus_mode || self.cfg.messages_only;
        let mut nav: Vec<(&str, &str)> = vec![("/direct/inbox/", "Messages"), ("/direct/requests/", "Message requests")];
        if !self.cfg.messages_only {
            nav.insert(0, ("/", "Home"));
            if !distracting {
                nav.push(("/reels/", "Reels"));
                nav.push(("/explore/", "Explore"));
            }
            nav.push(("/accounts/edit/", "Edit profile"));
            nav.push(("/archive/stories/", "Story archive"));
        }
        for (p, t) in nav {
            add("Go to", "go", p, t, p);
        }
        if !self.profile_path.is_empty() && !self.cfg.messages_only {
            add("Go to", "go", &self.profile_path.clone(), "Your profile", &self.profile_path.clone());
            add("Go to", "go", &format!("{}saved/", self.profile_path), "Saved posts", "Your saved posts on Instagram");
        }
        for s in &self.cfg.shortcuts {
            add("Go to", "go", &s.path, &s.label, &s.path);
        }
        for p in &self.cfg.pins {
            add("Chats", "go", &p.path, &p.name, if p.priority { "Pinned · hearted" } else { "Pinned" });
        }
        for c in self.chats.iter().take(40) {
            if !self.cfg.pins.iter().any(|p| norm(&p.name) == norm(&c.name)) {
                add("Chats", "chat", &c.name, &c.name, &c.preview);
            }
        }
        for b in self.cfg.bookmarks.iter().rev().take(60) {
            let sub = if b.collection.is_empty() { b.path.clone() } else { format!("{} · {}", b.collection, b.path) };
            add("Bookmarks", "bookmark", &b.path, &b.title, &sub);
        }
        let commands: &[(&str, &str)] = &[
            ("feed", "Tune feed and manage blocked topics and accounts"),
            ("agents", "AI tools and Meta"),
            ("alerts", "Notification center"),
            ("settings", "Open settings"),
            ("focus", if self.cfg.focus_mode { "Turn off Focus mode" } else { "Turn on Focus mode" }),
            ("messagesOnly", if self.cfg.messages_only { "Turn off Messages-only mode" } else { "Turn on Messages-only mode" }),
            ("bookmark", "Bookmark this page"),
            ("pip", "Picture in picture"),
            ("emoji", "Emoji picker"),
            ("media", "Play / pause video"),
            ("sidebar", "Compact / expanded sidebar"),
            ("modeAll", "Everyone can reach me"),
            ("modePriority", "Hearts only"),
            ("modeMute", "Do not disturb"),
            ("reload", "Reload Instagram"),
            ("checkUpdate", "Check for updates"),
            ("clearActivity", "Clear activity"),
            ("test", "Send a test notification"),
        ];
        for (id, t) in commands {
            add("Commands", "action", id, t, "");
        }
        for (id, name) in look::names(&self.cfg) {
            let sub = if id == self.cfg.theme { "Current theme" } else { "Theme" };
            add("Themes", "theme", &id, &name, sub);
        }
        add("Accounts", "account", "default", "Main account", if config::profile() == "default" { "Current" } else { "Switch" });
        for p in &self.cfg.profiles {
            add("Accounts", "account", &p.id, &p.name, if config::profile() == p.id { "Current" } else { "Switch" });
        }
        json!(v)
    }

    fn open_palette(&self) {
        let _ = self.main.evaluate_script(&format!("window.__treoPalette&&window.__treoPalette.open({})", self.palette_items()));
        let _ = self.main.focus();
    }

    fn refresh_palette(&self) {
        let items = self.palette_items();
        let _ = self.main.evaluate_script(&format!(
            "window.__treoPalette&&(window.__treoPalette.update?window.__treoPalette.update({items}):window.__treoPalette.items&&window.__treoPalette.items({items}))"
        ));
    }

    fn on_palette_pick(&mut self, kind: &str, value: &str) {
        match kind {
            "go" | "bookmark" => self.navigate(value),
            "chat" => self.open_chat(value, ""),
            "action" if self.palette_items().as_array().is_some_and(|items| {
                items.iter().any(|item| item["kind"] == "action" && item["value"] == value)
            }) => self.run_action(value, &Value::Null),
            "theme" => {
                let _ = self.set_key("theme", json!(value));
            }
            "account" => self.switch_profile(value),
            "search" => {
                let q: String = value.trim().chars().take(100).collect();
                if !q.is_empty() {
                    self.navigate(&format!("/explore/search/keyword/?q={}", url_encode(&q)));
                }
            }
            _ => {}
        }
    }

    fn open_chat(&mut self, name: &str, preview: &str) {
        if name.is_empty() || name.chars().count() > 80 {
            return;
        }
        // Navigating from a post or Reel can replace the whole page. Wait for the new
        // inbox document before attempting to locate the sender in its conversation list.
        if !self.main_on_ig() || !self.page_path.starts_with("/direct/") {
            self.pending_chat = Some((name.into(), preview.into(), Instant::now()));
            self.navigate(INBOX);
            return;
        }
        self.pending_chat = None;
        let args = format!("{},{}", json!(name), json!(preview));
        let _ = self.main.evaluate_script(&format!("window.__treoOpenChat&&window.__treoOpenChat({args})"));
        let _ = self.main.focus();
    }

    // ── actions (from shortcuts, the palette, the sidebar, settings, tray) ──

    fn open_feed(&mut self, topics: Option<Value>) {
        if !self.main_on_ig() {
            self.settings_toast("Open Instagram first, then try again.", "error");
            self.navigate(INBOX);
            return;
        }
        let call = match topics {
            Some(v) => format!("review({v})"),
            None => "open()".to_string(),
        };
        self.show_window();
        let _ = self.main.focus();
        let _ = self.main.evaluate_script(&format!(
            "if(window.__treoFeed) window.__treoFeed.{call}; else window.__treoToast?.('Reload Instagram to use feed controls.');"
        ));
    }

    fn run_action(&mut self, id: &str, v: &Value) {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match id {
            "palette" => self.open_palette(),
            "feed" => self.open_feed(None),
            "agents" | "notificationSettings" => {
                self.settings_target = Some(if id == "agents" { "agents" } else { "notifications" });
                self.after = After::OpenSettings;
            }
            "alerts" => {
                self.expand_sidebar();
                let _ = self.sidebar.focus();
                let _ = self.sidebar.evaluate_script("window.treo?.alerts()");
            }
            "settings" | "openSettings" => self.after = After::OpenSettings,
            "search" => self.open_palette(),
            "focus" => {
                let on = !self.cfg.focus_mode;
                let _ = self.set_key("focus_mode", json!(on));
                self.toast(if on { "Focus mode on: Reels and Explore are hidden" } else { "Focus mode off" });
            }
            "messagesOnly" => {
                let on = !self.cfg.messages_only;
                let _ = self.set_key("messages_only", json!(on));
                self.toast(if on { "Messages-only mode on" } else { "Messages-only mode off" });
                if on && !self.page_path.starts_with("/direct/") {
                    self.navigate(INBOX);
                }
            }
            "sidebar" => {
                let m = if self.cfg.sidebar_mode == "compact" { "expanded" } else { "compact" };
                let _ = self.set_key("sidebar_mode", json!(m));
            }
            "dnd" => {
                let next = match self.cfg.mode {
                    NotifyMode::All => NotifyMode::Priority,
                    NotifyMode::Priority => NotifyMode::Mute,
                    NotifyMode::Mute => NotifyMode::All,
                };
                self.set_mode(next);
                self.toast(match next {
                    NotifyMode::All => "Everyone can reach you",
                    NotifyMode::Priority => "Hearts only",
                    NotifyMode::Mute => "Do not disturb",
                });
            }
            "modeAll" => self.set_mode(NotifyMode::All),
            "modePriority" => self.set_mode(NotifyMode::Priority),
            "modeMute" => self.set_mode(NotifyMode::Mute),
            "home" => self.navigate("/"),
            "reels" => self.navigate("/reels/"),
            "explore" => self.navigate("/explore/"),
            "inbox" => self.navigate(INBOX),
            "notes" | "noteMusic" => {
                if self.main_on_ig() {
                    let _ = self.main.focus();
                    let _ = self.main.evaluate_script(if id == "noteMusic" {
                        "if (window.__treoNotes) window.__treoNotes({ music: true }); else location.assign('/direct/inbox/');"
                    } else {
                        "if (window.__treoNotes) window.__treoNotes(); else location.assign('/direct/inbox/');"
                    });
                } else {
                    self.navigate(INBOX);
                }
            }
            "profile" => {
                if !self.profile_path.is_empty() {
                    self.navigate(&self.profile_path.clone());
                }
            }
            "theme" => {
                let ids = look::all_ids(&self.cfg);
                let i = ids.iter().position(|t| *t == self.cfg.theme).unwrap_or(0);
                let next = ids[(i + 1) % ids.len().max(1)].clone();
                let _ = self.set_key("theme", json!(next));
                let name = look::names(&self.cfg).into_iter().find(|(i, _)| *i == next).map(|(_, n)| n).unwrap_or_default();
                self.toast(&format!("Theme: {name}"));
            }
            // These need a user gesture inside the page: ask the page to do them.
            "pip" | "emoji" | "media" | "bookmark" => {
                let _ = self.main.focus();
                let js = match id {
                    "media" => "window.__treoMedia&&window.__treoMedia('toggle')".to_string(),
                    _ => format!("window.__treoRun&&window.__treoRun({})", json!(id)),
                };
                // The page answers a bookmark request with a `bookmark` message.
                let _ = self.main.evaluate_script(&js);
            }
            "reload" => {
                let _ = self.main.evaluate_script("location.reload()");
                if let Some(w) = &self.watcher {
                    let _ = w.load_url(&format!("{IG}{INBOX}"));
                }
            }
            "clearActivity" => self.activity.clear(),
            "test" => self.test_alert(&s("kind")),
            "checkUpdate" => self.check_updates(true),
            "installUpdate" => {
                if self.update.state == "ready" {
                    match self.updater.install_now(&self.cfg.update_channel, &self.cfg.skipped_version) {
                        Ok(()) => self.after = After::Exit,
                        Err(e) => self.settings_toast(&format!("Couldn't install the update: {e}"), "error"),
                    }
                } else {
                    self.updater.check(&self.cfg.update_channel, &self.cfg.skipped_version, true, true);
                }
            }
            "rollback" => match self.updater.rollback() {
                Ok(()) => self.after = After::Exit,
                Err(e) => self.settings_toast(&format!("Couldn't restore the previous version: {e}"), "error"),
            },
            "skipVersion" => {
                if !self.update.version.is_empty() {
                    self.cfg.skipped_version = self.update.version.clone();
                    self.cfg.save();
                    self.update.state = "upToDate".into();
                    self.push_settings_patch(json!({ "update": self.update, "cfg": self.cfg }));
                    self.push_state();
                }
            }
            "unskip" => {
                self.cfg.skipped_version.clear();
                self.cfg.save();
                self.push_settings_patch(json!({ "cfg": self.cfg }));
                self.check_updates(true);
            }
            "openRepo" => {
                let _ = open::that_detached(REPO_URL);
            }
            "ollamaHelp" => {
                let _ = open::that_detached("https://docs.ollama.com/quickstart");
            }
            "metaHelp" => {
                let _ = open::that_detached("https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-instagram-login/get-started");
            }
            "openReleases" => {
                let _ = open::that_detached(format!("{REPO_URL}/releases"));
            }
            "previewSound" => {
                self.stop_ring();
                sound::play(&s("sound"), false);
            }
            "importSound" => self.import_sound(&s("name"), &s("wav")),
            "deleteSound" => {
                let id = s("id");
                self.cfg.custom_sounds.retain(|c| c.id != id);
                sound::delete_custom(&id);
                self.cfg.sanitize();
                self.cfg.save();
                self.push_settings_patch(json!({ "cfg": self.cfg, "sounds": self.sound_lists() }));
            }
            "importIcon" => self.import_icon(&s("png")),
            "resetIcon" => {
                self.cfg.app_icon = "default".into();
                let _ = std::fs::remove_file(config::data_dir().join("custom-icon.png"));
                self.cfg.save();
                self.apply_icons();
                self.push_settings_patch(json!({ "cfg": self.cfg, "iconCustom": false, "iconPreview": "" }));
            }
            "importChatBg" => self.import_chat_bg(&s("jpeg")),
            "saveTheme" => self.save_theme(v.get("theme").cloned().unwrap_or(Value::Null)),
            "deleteTheme" => {
                let id = s("id");
                self.cfg.custom_themes.retain(|t| t.id != id);
                if self.cfg.theme == id {
                    self.cfg.theme = "instagram".into();
                }
                self.cfg.save();
                self.push_look();
            }
            "exportTheme" => self.export_theme(&s("id")),
            "importTheme" => self.import_theme(&s("json")),
            "exportBackup" => self.export_backup(),
            "chooseBackup" => self.choose_backup(),
            "resetSetting" => {
                if let Err(e) = self.reset_key(&s("key")) {
                    self.settings_toast(&e, "error");
                }
            }
            "resetAll" => self.reset_all(),
            "openFolder" => {
                let dir = match s("which").as_str() {
                    "config" => config::config_dir(),
                    _ => config::data_dir(),
                };
                let _ = open::that_detached(dir);
            }
            "clearLog" => {
                let d = config::data_dir();
                let _ = std::fs::remove_file(d.join("events.log"));
                let _ = std::fs::remove_file(d.join("events.old.log"));
                self.push_settings_patch(json!({ "privacy": self.privacy_items() }));
                self.settings_toast("Event log cleared.", "ok");
            }
            "clearDrafts" => {
                if self.main_on_ig()
                    && self.main.evaluate_script("window.__treoClearDrafts&&window.__treoClearDrafts()").is_ok()
                {
                    self.settings_toast("Drafts cleared.", "ok");
                } else {
                    self.settings_toast("Open Instagram in Treogram before clearing drafts for this account.", "error");
                }
            }
            "clearWebData" => {
                if self.main_on_ig() {
                    let _ = self.main.evaluate_script("window.__treoClearDrafts&&window.__treoClearDrafts()");
                }
                if self.main.clear_all_browsing_data().is_ok() {
                    let _ = self.main.load_url(&format!("{IG}/accounts/login/"));
                    if let Some(w) = &self.watcher {
                        let _ = w.load_url(&format!("{IG}{INBOX}"));
                    }
                    self.avatars.clear();
                    self.chats.clear();
                    self.push_state();
                    self.settings_toast("Windows is clearing Instagram data for this account.", "ok");
                } else {
                    self.settings_toast("Windows couldn't start clearing Instagram data.", "error");
                }
            }
            "addProfile" => {
                let name: String = s("name").trim().chars().take(40).collect();
                let name = if name.is_empty() { format!("Account {}", self.cfg.profiles.len() + 2) } else { name };
                if self.cfg.profiles.len() >= 10 {
                    self.settings_toast("You can add up to 10 accounts.", "error");
                } else {
                    let id = new_id("acct-");
                    self.cfg.profiles.push(Profile { id: id.clone(), name });
                    self.cfg.save();
                    self.push_settings_state();
                    self.push_state();
                }
            }
            "renameProfile" => {
                let (id, name) = (s("id"), s("name").trim().chars().take(40).collect::<String>());
                if let Some(p) = self.cfg.profiles.iter_mut().find(|p| p.id == id)
                    && !name.is_empty()
                {
                    p.name = name;
                    self.cfg.save();
                    self.push_settings_state();
                    self.push_state();
                }
            }
            "removeProfile" => {
                let id = s("id");
                if id == config::profile() || id == "default" {
                    self.settings_toast("Switch to another account before removing this one.", "error");
                } else if config::valid_id(&id) && self.cfg.profiles.iter().any(|p| p.id == id) {
                    if let Err(e) = std::fs::remove_dir_all(config::profile_dir(&id))
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        self.settings_toast(&format!("Couldn't remove the account's local data: {e}"), "error");
                        return;
                    }
                    self.cfg.profiles.retain(|p| p.id != id);
                    self.cfg.save();
                    self.push_settings_state();
                    self.push_state();
                }
            }
            "switchProfile" => self.switch_profile(&s("id")),
            "refreshStats" => self.push_settings_patch(json!({ "stats": self.settings_stats(), "privacy": self.privacy_items() })),
            "restart" => self.restart(&[]),
            _ => {}
        }
        self.push_state();
    }

    fn add_bookmark(&mut self, path: &str, title: &str, collection: &str) {
        if !valid_path(path) {
            return;
        }
        if self.cfg.bookmarks.iter().any(|b| b.path == path) {
            self.toast("Already in your Treogram bookmarks");
            return;
        }
        let title = title.trim().trim_end_matches("• Instagram").trim_end_matches("| Instagram").trim();
        let title = if title.is_empty() || title == "Instagram" { path.to_string() } else { title.chars().take(120).collect() };
        self.cfg.bookmarks.push(Bookmark { id: new_id("b"), title, path: path.into(), collection: collection.chars().take(40).collect(), ts: now_ms() });
        if !collection.is_empty() && !self.cfg.collections.iter().any(|c| c == collection) {
            self.cfg.collections.push(collection.into());
        }
        self.cfg.sanitize();
        self.cfg.save();
        self.toast("Saved to your Treogram bookmarks");
        self.push_settings_patch(json!({ "cfg": self.cfg }));
    }

    fn import_sound(&mut self, name: &str, wav_b64: &str) {
        let Some(wav) = b64(wav_b64) else {
            self.settings_toast("That sound couldn't be read.", "error");
            return;
        };
        if self.cfg.custom_sounds.len() >= 40 {
            self.settings_toast("You can keep up to 40 imported sounds. Delete one first.", "error");
            return;
        }
        let id = new_id("custom-");
        match sound::save_custom(&id, &wav) {
            Ok(()) => {
                let name: String = name.trim().chars().take(40).collect();
                self.cfg.custom_sounds.push(CustomSound { id: id.clone(), name: if name.is_empty() { "My sound".into() } else { name } });
                self.cfg.save();
                sound::play(&id, false);
                self.push_settings_patch(json!({ "cfg": self.cfg, "sounds": self.sound_lists() }));
                self.settings_toast("Sound imported. Pick it for any alert.", "ok");
            }
            Err(e) => self.settings_toast(&e, "error"),
        }
    }

    fn import_icon(&mut self, png_b64: &str) {
        let decoded = b64(png_b64).and_then(|b| native::decode_png(&b));
        let Some((w, h, rgba)) = decoded else {
            self.settings_toast("That picture couldn't be used as an icon.", "error");
            return;
        };
        let big = native::resize_rgba(&rgba, w, h, 256, 256);
        let Some(png) = native::encode_png(256, 256, &big) else { return };
        if std::fs::write(config::data_dir().join("custom-icon.png"), png).is_err() {
            self.settings_toast("Couldn't save the icon.", "error");
            return;
        }
        self.cfg.app_icon = "custom".into();
        self.cfg.save();
        self.apply_icons();
        self.push_settings_patch(json!({ "cfg": self.cfg, "iconCustom": true, "iconPreview": self.icon_preview() }));
        self.settings_toast("Icon changed. Pinned taskbar shortcuts keep Windows' cached icon until you re-pin.", "ok");
    }

    fn import_chat_bg(&mut self, jpeg_b64: &str) {
        let Some(bytes) = b64(jpeg_b64) else {
            self.settings_toast("That picture couldn't be used.", "error");
            return;
        };
        let is_jpeg = bytes.len() > 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF;
        if !is_jpeg || bytes.len() > 4 * 1024 * 1024 {
            self.settings_toast("That picture couldn't be used.", "error");
            return;
        }
        if std::fs::write(config::data_dir().join("chat-bg.jpg"), &bytes).is_err() {
            self.settings_toast("Couldn't save the chat background.", "error");
            return;
        }
        self.chat_bg_image = Some(format!("data:image/jpeg;base64,{}", b64_enc(&bytes)));
        let mut bg = self.cfg.chat_bg.clone();
        bg.kind = "image".into();
        let _ = self.set_key("chat_bg", json!(bg));
        self.push_settings_patch(json!({ "chatBgImage": true, "chatBgPreview": self.chat_bg_image }));
    }

    fn save_theme(&mut self, v: Value) {
        let Ok(mut t) = serde_json::from_value::<CustomTheme>(v) else {
            self.settings_toast("That theme isn't valid.", "error");
            return;
        };
        if !t.id.starts_with("custom-") || !config::valid_id(&t.id) {
            t.id = new_id("custom-");
        }
        let id = t.id.clone();
        match self.cfg.custom_themes.iter_mut().find(|x| x.id == id) {
            Some(x) => *x = t,
            None => self.cfg.custom_themes.push(t),
        }
        self.cfg.theme = id;
        self.cfg.sanitize();
        self.cfg.save();
        self.push_look();
        self.settings_toast("Theme saved and applied.", "ok");
    }

    fn owner_hwnd(&self) -> isize {
        self.settings.as_ref().map(|s| s.window.hwnd()).unwrap_or_else(|| self.window.hwnd())
    }

    fn export_theme(&self, id: &str) {
        let Some(t) = self.cfg.custom_themes.iter().find(|t| t.id == id).cloned().or_else(|| {
            // Built-in themes can be exported too, as a starting point for others.
            let p = look::palette(&self.cfg, id)?;
            let colors = ["bg", "surface", "hi", "btn", "press", "sep", "text", "sub", "dim", "accent", "accent2", "bubble"]
                .iter()
                .filter_map(|k| Some((k.to_string(), p[*k].as_str()?.to_string())))
                .collect();
            Some(CustomTheme { id: id.into(), name: p["name"].as_str().unwrap_or("Theme").into(), mode: p["mode"].as_str().unwrap_or("dark").into(), colors })
        }) else {
            return;
        };
        let file = json!({ "treogram_theme": 1, "name": t.name, "mode": t.mode, "colors": t.colors });
        let safe: String = t.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        if let Some(path) = native::save_dialog(self.owner_hwnd(), "Export theme", &format!("{safe}.treotheme"), "Treogram theme", "treotheme") {
            match std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap_or_default()) {
                Ok(()) => self.settings_toast("Theme exported.", "ok"),
                Err(e) => self.settings_toast(&format!("Couldn't save it: {e}"), "error"),
            }
        }
    }

    fn import_theme(&mut self, text: &str) {
        if text.len() > 64 * 1024 {
            self.settings_toast("That file is too big to be a theme.", "error");
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            self.settings_toast("That file isn't a Treogram theme.", "error");
            return;
        };
        let colors = v.get("colors").cloned().unwrap_or(Value::Null);
        if !colors.is_object() {
            self.settings_toast("That file isn't a Treogram theme.", "error");
            return;
        }
        let theme = json!({
            "id": "",
            "name": v.get("name").and_then(Value::as_str).unwrap_or("Imported theme"),
            "mode": v.get("mode").and_then(Value::as_str).unwrap_or("dark"),
            "colors": colors,
        });
        self.save_theme(theme);
    }

    fn export_backup(&self) {
        let d = config::data_dir();
        let sounds: serde_json::Map<String, Value> = self
            .cfg
            .custom_sounds
            .iter()
            .filter_map(|c| Some((c.id.clone(), json!(b64_enc(&std::fs::read(sound::custom_path(&c.id)).ok()?)))))
            .collect();
        let file = json!({
            "treogram_backup": 1,
            "version": VERSION,
            "created": now_ms(),
            "config": self.cfg,
            "sounds": sounds,
            "icon": std::fs::read(d.join("custom-icon.png")).ok().map(|b| b64_enc(&b)),
            "chatBg": std::fs::read(d.join("chat-bg.jpg")).ok().map(|b| b64_enc(&b)),
        });
        if let Some(path) = native::save_dialog(self.owner_hwnd(), "Back up Treogram settings", "Treogram backup.treobackup", "Treogram backup", "treobackup") {
            match std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap_or_default()) {
                Ok(()) => self.settings_toast("Backup saved. It holds your settings, not your Instagram sign-in.", "ok"),
                Err(e) => self.settings_toast(&format!("Couldn't save it: {e}"), "error"),
            }
        }
    }

    fn choose_backup(&mut self) {
        use std::io::Read;
        let Some(path) = native::open_dialog(self.owner_hwnd(), "Restore Treogram settings", "Treogram backup", "treobackup") else {
            return;
        };
        let mut text = String::new();
        let read = std::fs::File::open(path).and_then(|file| file.take(BACKUP_LIMIT as u64 + 1).read_to_string(&mut text));
        if read.is_err() {
            self.settings_toast("Couldn't read that Treogram backup.", "error");
            return;
        }
        if text.len() > BACKUP_LIMIT {
            self.settings_toast("That backup is too big.", "error");
            return;
        }
        self.import_backup(&text);
    }

    fn import_backup(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            self.settings_toast("That file isn't a Treogram backup.", "error");
            return;
        };
        if v["treogram_backup"].as_u64() != Some(1) {
            self.settings_toast("That file isn't a Treogram backup.", "error");
            return;
        }
        let Ok(mut cfg) = serde_json::from_value::<Config>(v["config"].clone()) else {
            self.settings_toast("The settings in that backup couldn't be read.", "error");
            return;
        };
        if let Some(map) = v["sounds"].as_object() {
            for (id, data) in map {
                if let Some(bytes) = data.as_str().and_then(b64) {
                    let _ = sound::save_custom(id, &bytes);
                }
            }
        }
        let d = config::data_dir();
        if let Some(bytes) = v["icon"].as_str().and_then(b64).filter(|b| native::decode_png(b).is_some()) {
            let _ = std::fs::write(d.join("custom-icon.png"), bytes);
        }
        if let Some(bytes) = v["chatBg"].as_str().and_then(b64).filter(|b| b.len() > 3 && b[0] == 0xFF && b[1] == 0xD8) {
            let _ = std::fs::write(d.join("chat-bg.jpg"), bytes);
        }
        // Accounts are sign-ins on this PC: keep this PC's list, not the backup's.
        cfg.profiles = self.cfg.profiles.clone();
        cfg.active_profile = self.cfg.active_profile.clone();
        cfg.custom_sounds.retain(|c| sound::custom_path(&c.id).exists());
        cfg.sanitize();
        let _ = config::set_autostart(cfg.start_with_windows);
        cfg.save();
        self.cfg = cfg;
        self.refresh_alert_settings();
        self.settings_toast("Backup restored. Restarting Treogram…", "ok");
        self.restart(&[]);
    }

    fn switch_profile(&mut self, id: &str) {
        let known = id == "default" || self.cfg.profiles.iter().any(|p| p.id == id);
        if !known || id == config::profile() {
            return;
        }
        self.restart(&[format!("--profile={id}")]);
        if matches!(self.after, After::Exit) {
            self.cfg.active_profile = id.to_string();
            self.cfg.last_page = INBOX.into();
            self.cfg.save();
        }
    }

    /// Start a fresh copy of Treogram (it waits for this one to let go) and exit.
    fn restart(&mut self, extra: &[String]) {
        if let Ok(exe) = std::env::current_exe() {
            let mut args: Vec<String> = vec!["--restarted".into()];
            if !extra.iter().any(|a| a.starts_with("--profile=")) {
                args.push(format!("--profile={}", config::profile()));
            }
            args.extend(extra.iter().cloned());
            match std::process::Command::new(exe).args(&args).spawn() {
                Ok(_) => self.after = After::Exit,
                Err(e) => self.settings_toast(&format!("Couldn't restart Treogram: {e}"), "error"),
            }
        }
    }

    fn save_window_state(&mut self) {
        if !self.cfg.remember_window || self.window.is_minimized() || !self.window.is_visible() {
            return;
        }
        let maximized = self.window.is_maximized();
        let mut st = self.cfg.window.clone();
        st.maximized = maximized;
        if !maximized {
            if let Ok(p) = self.window.outer_position() {
                st.x = p.x;
                st.y = p.y;
            }
            let s = self.window.inner_size();
            st.w = s.width;
            st.h = s.height;
        }
        if st != self.cfg.window {
            self.cfg.window = st;
            self.cfg.save();
        }
    }

    // ── message handlers ────────────────────────────────────────────────

    fn expand_sidebar(&mut self) {
        if self.cfg.sidebar_mode == "compact" && !self.sidebar_overlay {
            self.sidebar_overlay = true;
            self.layout();
            self.push_state();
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
            "phoneChat" => {
                if !self.main_on_ig() || self.page_path != s("path") { return; }
                let Some(link) = phone_link(&self.page_path) else { return };
                let image = phone_qr(&link);
                self.expand_sidebar();
                let _ = self.sidebar.evaluate_script(&format!(
                    "window.treo?.phoneChat({},{},{})", json!(self.page_path), json!(link), json!(image)
                ));
            }
            "endOverlay" => {
                self.sidebar_overlay = false;
                self.sidebar_preview = None;
                self.layout();
            }
            "draftUnavailable" => {
                self.settings_toast("Open Chats and enable Notes to review a draft, or copy it here.", "error");
                if let Some(settings) = &self.settings { settings.focus(); }
            }
            "resizeSidebar" => {
                // Layout live, persist only on release. The 60% window limit is applied by side_width.
                if let Some(w) = v["width"].as_u64() {
                    let width = w.clamp(280, 560) as u32;
                    if v["done"] == true {
                        self.sidebar_preview = None;
                        self.cfg.sidebar_width = width;
                        self.cfg.save();
                        self.push_settings_patch(json!({"cfg":self.cfg}));
                        self.push_state();
                    } else {
                        self.sidebar_preview = Some(width);
                    }
                    self.layout();
                }
                return;
            }
            "openChat" => self.open_chat(&s("name"), &s("preview")),
            // A friend's note with a song: open it in Instagram's note viewer, which plays it.
            "openNote" => {
                let name: String = s("name").chars().take(40).collect();
                if name.is_empty() {
                    return;
                }
                if self.main_on_ig() {
                    let _ = self.main.focus();
                    let js = format!(
                        "if (window.__treoOpenNote) window.__treoOpenNote({}); else location.assign('/direct/inbox/');",
                        json!(name)
                    );
                    let _ = self.main.evaluate_script(&js);
                } else {
                    self.navigate(INBOX);
                }
            }
            // Stop a friend's note song: close Instagram's note viewer in the visible tab.
            "closeNote" => {
                let _ = self.main.evaluate_script("window.__treoCloseNote&&window.__treoCloseNote()");
            }
            // The sidebar's note editor: Instagram's own editor is driven in the hidden tab (so
            // the visible page doesn't change), or in the visible one when there is no hidden tab.
            "noteEdit" => {
                const OPS: [&str; 7] = ["open", "search", "pick", "closePicker", "removeSong", "share", "close"];
                let op = s("op");
                if !OPS.contains(&op.as_str()) {
                    return;
                }
                let cmd = json!({
                    "op": op,
                    "request": v.get("request").and_then(Value::as_u64).unwrap_or(0),
                    "audience": s("audience").chars().take(80).collect::<String>(),
                    "song": s("song").chars().take(80).collect::<String>(),
                    "q": s("q").chars().take(60).collect::<String>(),
                    "text": s("text").chars().take(60).collect::<String>(),
                    "i": v.get("i").and_then(Value::as_u64).unwrap_or(0).min(50),
                });
                let js = format!("window.__treoNoteEdit&&window.__treoNoteEdit({cmd})");
                match &self.watcher {
                    Some(w) if self.watcher_logged_in != Some(false) => {
                        let _ = w.evaluate_script(&js);
                    }
                    // Without a watcher, the sidebar was using the visible editor.
                    // Keep it open for Instagram's native picker during a handoff.
                    _ if op == "close" && v["handoff"] == true => {}
                    _ => {
                        let _ = self.main.evaluate_script(&js);
                    }
                }
            }
            "back" => {
                let _ = self.main.evaluate_script("history.back()");
            }
            "forward" => {
                let _ = self.main.evaluate_script("history.forward()");
            }
            "reload" => self.run_action("reload", &Value::Null),
            "clear" => self.activity.clear(),
            "palette" => self.open_palette(),
            "action" => {
                let id = s("id");
                self.run_action(&id, &v);
            }
            "set" | "setting" => {
                let key = s("key");
                let value = v.get("value").cloned().unwrap_or(Value::Null);
                // Older sidebar sent "mode" as a plain string; set_key handles that too.
                if let Err(e) = self.set_key(&key, value) {
                    self.log(&format!("sidebar setting rejected: {e}"));
                }
                return;
            }
            "pin" => {
                let name: String = s("name").trim().chars().take(60).collect();
                let path = s("path");
                if let (false, Some(id)) = (name.is_empty(), thread_id(&path)) {
                    if !self.cfg.pins.iter().any(|p| p.id == id) {
                        self.cfg.pins.push(Pin { id: id.to_string(), name, path: format!("/direct/t/{id}/"), priority: false });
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
            "bookmarkAdd" => {
                let path = if s("path").is_empty() { self.page_path.clone() } else { s("path") };
                let title = if s("title").is_empty() { self.page_title.clone() } else { s("title") };
                self.add_bookmark(&path, &title, &s("collection"));
            }
            "bookmarkRemove" => {
                let id = s("id");
                self.cfg.bookmarks.retain(|b| b.id != id);
                self.cfg.save();
            }
            "shortcutAdd" => {
                let label: String = s("label").trim().chars().take(30).collect();
                let path = if s("path").is_empty() { self.page_path.clone() } else { s("path") };
                if !label.is_empty() && valid_path(&path) && self.cfg.shortcuts.len() < 20 {
                    self.cfg.shortcuts.push(Shortcut { label, path });
                    self.cfg.save();
                }
            }
            "shortcutRemove" => {
                if let Some(i) = v.get("index").and_then(Value::as_u64) {
                    if (i as usize) < self.cfg.shortcuts.len() {
                        self.cfg.shortcuts.remove(i as usize);
                        self.cfg.save();
                    }
                }
            }
            "switchProfile" => self.switch_profile(&s("id")),
            "preview" => {
                self.stop_ring();
                sound::play(&s("sound"), false);
            }
            "test" => self.test_alert(&s("kind")),
            _ => {}
        }
        self.push_state();
        self.push_settings_patch(json!({ "cfg": self.cfg }));
    }

    fn open_settings_target(&mut self) {
        if self.settings_ready && let (Some(s), Some(tab)) = (&self.settings, self.settings_target.take()) {
            s.eval(&format!("window.settings?.go({})", json!(tab)));
        }
    }

    fn integration_result(&self, payload: &Value) {
        if let (Some(s), true) = (&self.settings, self.settings_ready) {
            s.eval(&format!("window.settings?.result({payload})"));
        }
    }

    fn on_settings(&mut self, raw: &str) {
        let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match v.get("t").and_then(Value::as_str).unwrap_or("") {
            "ready" => {
                self.settings_ready = true;
                self.push_settings_state();
                self.open_settings_target();
                self.apply_titlebars();
            }
            // Intentionally absent from the Instagram, palette, and sidebar IPC handlers.
            "integration" if self.settings_ready => {
                if self.integration_busy || raw.len() > 24000 {
                    self.integration_result(&json!({"error":"Wait for the current request or shorten your input."}));
                    return;
                }
                self.integration_busy = true;
                self.integration_seq += 1;
                let seq = self.integration_seq;
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::Integration(seq, integrations::run(&v)));
                });
            }
            "reviewFeed" => match integrations::topics(&v["topics"]) {
                Ok(topics) => self.open_feed(Some(topics)),
                Err(e) => self.settings_toast(e, "error"),
            },
            "noteDraft" => {
                let text = s("text");
                if text.trim().is_empty() || text.chars().count() > 60 || self.logged_in == Some(false)
                    || !self.cfg.sidebar_notes || self.cfg.collapsed.iter().any(|k| k == "chats") {
                    self.settings_toast("Sign in and show Notes above Chats first, or copy the draft.", "error");
                    return;
                }
                self.show_window();
                self.expand_sidebar();
                let _ = self.sidebar.focus();
                let _ = self.sidebar.evaluate_script(&format!("window.treo?.previewNote({})", json!(text)));
            }
            "viewPost" => {
                let path = s("path");
                if valid_path(&path) && ["/p/", "/reel/", "/tv/"].iter().any(|p| path.starts_with(p)) {
                    self.show_window();
                    self.navigate(&path);
                }
            }
            "set" => {
                let key = s("key");
                if let Err(e) = self.set_key(&key, v.get("value").cloned().unwrap_or(Value::Null)) {
                    self.settings_toast(&e, "error");
                    self.push_settings_patch(json!({ "cfg": self.cfg }));
                }
            }
            "action" => {
                if let Some(id) = v.get("action").or_else(|| v.get("id")).and_then(Value::as_str) {
                    self.run_action(id, &v);
                }
            }
            _ => {}
        }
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
                self.alert(kind, s("name"), s("body"), generic, v["video"].as_bool(), &via);
            }
            "call" => {
                let video = v["video"].as_bool();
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
                self.recent.retain(|r| r.kind != "call");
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
                let cut = |x: &Value, k: &str, n: usize| -> String { x.get(k).and_then(Value::as_str).unwrap_or("").chars().take(n).collect() };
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
                            self.log(&format!("inbox changed ({} tab): top chat is now {who}", if role == Role::Main { "visible" } else { "hidden" }));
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
                        json!({ "chatsInSidebar": self.chats.len(), "avatars": self.avatars.len(), "watcherLoggedIn": self.watcher_logged_in }),
                    );
                }
                if let Ok(text) = serde_json::to_string_pretty(&report) {
                    if text.len() < 100_000 {
                        let _ = std::fs::write(config::data_dir().join("layout-report.json"), text);
                    }
                }
            }
            // Progress from the tab driving Instagram's note editor: hand it to the sidebar.
            "noteEdit" => {
                if self.sidebar_ready && raw.len() < 400_000 {
                    let _ = self.sidebar.evaluate_script(&format!("window.treo&&window.treo.noteEdit&&window.treo.noteEdit({v})"));
                }
            }
            "notes" => {
                // Prefer the visible tab while it is on Messages (freshest), like the inbox list.
                if role == Role::Main {
                    self.main_inbox_at = Some(Instant::now());
                } else if self.main_inbox_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
                    return;
                }
                if let Some(items) = v.get("items").and_then(Value::as_array) {
                    let notes: Vec<Value> = items
                        .iter()
                        .take(14)
                        .filter_map(|it| {
                            let name: String = it.get("name").and_then(Value::as_str).unwrap_or("").chars().take(40).collect();
                            if name.is_empty() {
                                return None;
                            }
                            let text: String = it.get("text").and_then(Value::as_str).unwrap_or("").chars().take(120).collect();
                            let you = it.get("you").and_then(Value::as_bool).unwrap_or(false);
                            let music = it.get("music").and_then(Value::as_bool).unwrap_or(false);
                            let playing = it.get("playing").and_then(Value::as_bool).unwrap_or(false);
                            let avatar = it.get("avatar").and_then(Value::as_str).unwrap_or("");
                            let avatar = if avatar.starts_with("data:image/jpeg;base64,") && avatar.len() < 60_000 { avatar } else { "" };
                            Some(json!({ "name": name, "text": text, "you": you, "music": music, "playing": playing, "avatar": avatar }))
                        })
                        .collect();
                    if notes != self.notes {
                        self.notes = notes;
                        self.push_state();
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
                        let path = s("path");
                        if path != self.page_path && valid_path(&path) && logged {
                            self.cfg.last_page = path.clone();
                        }
                        self.page_path = path;
                        self.page_chat = s("chat");
                        let title = s("title");
                        if !title.is_empty() {
                            self.page_title = title.chars().take(120).collect();
                        }
                        let theme = s("theme");
                        if (theme == "dark" || theme == "light") && theme != self.page_theme {
                            self.page_theme = theme;
                            self.apply_titlebars();
                        }
                        let profile = s("profile");
                        if valid_path(&profile) && profile.len() > 2 {
                            self.profile_path = profile;
                        }
                        let was = self.logged_in;
                        self.logged_in = Some(logged);
                        if logged && self.page_path.starts_with("/direct/inbox")
                            && let Some((name, preview, when)) = self.pending_chat.take()
                            && when.elapsed() < Duration::from_secs(15)
                        {
                            self.open_chat(&name, &preview);
                        }
                        if !logged && was == Some(true) {
                            self.pending_chat = None;
                            self.activity.clear();
                            self.chats.clear();
                            self.notes.clear();
                            self.avatars.clear();
                            self.profile_path.clear();
                            self.pin_unread.clear();
                            self.recent.clear();
                            self.stop_ring();
                            for id in self.card_launch.keys().cloned().collect::<Vec<_>>() {
                                self.remove_card(&id);
                            }
                        }
                        // Opening a pinned chat clears its badge.
                        if let Some(p) = self.cfg.pins.iter().find(|p| self.page_path.starts_with(&p.path)) {
                            self.pin_unread.remove(&p.id);
                        }
                        // Just logged in? Wake the watcher up so it picks up the session.
                        if logged && was != Some(true) && self.watcher_logged_in == Some(false) {
                            if let Some(w) = &self.watcher {
                                let _ = w.load_url(&format!("{IG}{INBOX}"));
                            }
                        }
                    }
                    Role::Watcher => self.watcher_logged_in = Some(logged),
                }
                self.refresh_badges();
                self.push_state();
            }
            // ── page enhancements (main tab only) ──
            "enhancementsReady" if role == Role::Main => {
                let look = self.look(true);
                let _ = self.main.evaluate_script(&format!("window.__treoApply&&window.__treoApply({look})"));
            }
            "action" if role == Role::Main => {
                let id = s("id");
                if id == "palette" {
                    self.refresh_palette();
                } else if config::ACTIONS.iter().any(|(action, _, _)| *action == id)
                    && !["pip", "emoji", "media", "bookmark"].contains(&id.as_str())
                {
                    self.run_action(&id, &Value::Null);
                }
            }
            "palette" if role == Role::Main => {
                let pick = &v["pick"];
                let (kind, value) = (pick["kind"].as_str().unwrap_or(""), pick["value"].as_str().unwrap_or(""));
                self.on_palette_pick(kind, value);
            }
            "bookmark" if role == Role::Main => {
                let path = s("path");
                let path = if path.is_empty() { self.page_path.clone() } else { path };
                self.add_bookmark(&path, &s("title"), "");
                self.push_state();
            }
            "openExternal" if role == Role::Main => {
                let url = s("url");
                if (url.starts_with("https://") || url.starts_with("http://")) && url.len() < 4096 {
                    let _ = open::that_detached(&url);
                }
            }
            _ => {}
        }
    }

    fn on_title(&mut self, role: Role, title: &str) {
        let n = unread_from_title(title);
        match role {
            Role::Main => {
                self.unread_main = n;
                let t = title.trim_start_matches(|c: char| c == '(' || c.is_ascii_digit() || c == ')').trim();
                if !t.is_empty() {
                    self.page_title = t.chars().take(120).collect();
                }
            }
            Role::Watcher => self.unread_watcher = n,
        }
        self.refresh_badges();
        self.push_state();
    }

    fn on_tick(&mut self) {
        self.ticks += 1;
        if self.pending_chat.as_ref().is_some_and(|(_, _, t)| t.elapsed() >= Duration::from_secs(15)) {
            self.pending_chat = None;
        }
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
        if self.window_dirty.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
            self.window_dirty = None;
            self.save_window_state();
        }
        // Healthy after 30 s: the updater stops counting this start as a failed attempt.
        if !self.healthy && self.sidebar_ready && self.started.elapsed() > Duration::from_secs(30) {
            self.healthy = true;
            updater::mark_healthy();
        }
        // Updates: 10 s after launch, then hourly (the updater only asks GitHub every 6 hours).
        if self.ticks == 5 || self.ticks % (60 * 30) == 0 {
            self.check_updates(false);
        }
        // Quiet hours start/end: keep the tray tooltip honest. Save the last page now and then.
        if self.ticks % 30 == 0 {
            self.refresh_badges();
            if self.cfg.start_page == "last" {
                self.cfg.save();
            }
        }
        // Refresh the watcher every 45 minutes so its live connection never goes stale.
        if self.ticks % (45 * 30) == 0 {
            if let Some(w) = &self.watcher {
                let _ = w.load_url(&format!("{IG}{INBOX}"));
            }
        }
    }

    fn open_settings(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if let Some(s) = &self.settings {
            s.window.set_minimized(false);
            s.window.set_visible(true);
            s.focus();
            self.open_settings_target();
            return;
        }
        let html = SETTINGS_HTML.replace("/*__THEMES__*/", look::THEMES_JS);
        self.settings_ready = false;
        self.settings = settings::SettingsWindow::open(target, &mut self.ctx, html, self.proxy.clone(), UserEvent::Settings, &self.browser_args);
        if let Some(s) = &self.settings {
            let (small, big, _) = app_icons(&self.cfg);
            s.window.set_window_icon(small);
            s.window.set_taskbar_icon(big);
            let _ = s.webview.zoom(self.cfg.ui_scale as f64 / 100.0);
        }
        self.apply_titlebars();
    }

    /// Quitting for real: install a waiting update first if the user wants that.
    fn on_quit(&mut self) {
        self.save_window_state();
        self.cfg.save();
        if self.cfg.install_on_quit && self.update.state == "ready"
            && self.updater.install_on_exit(&self.cfg.update_channel, &self.cfg.skipped_version)
        {
            self.log(&format!("installed update {} on quit", self.update.version));
        }
    }
}

// ───────────────────────────── main ─────────────────────────────

pub(crate) fn run() {
    if updater::handle_cli() {
        return;
    }
    updater::wait_for_previous_process();
    let args: Vec<String> = std::env::args_os().filter_map(|a| a.into_string().ok()).collect();
    let data = config::data_dir();
    let _ = std::fs::create_dir_all(&data);
    webview2::install_panic_dialog("Treogram", data.clone());
    let show_request = data.join("show.request");

    // Accounts share settings and updater state, so only one copy owns them at a time.
    let waiting = args.iter().any(|a| a == "--restarted" || a == updater::UPDATED_ARG || a == updater::ROLLED_BACK_ARG);
    let lock_path = data.join("instance.lock");
    let mut lock = None;
    for attempt in 0..(if waiting { 50 } else { 1 }) {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        if let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path)
            && f.try_lock().is_ok()
        {
            lock = Some(f);
            break;
        }
    }
    let Some(_lock) = lock else {
        let _ = std::fs::write(&show_request, b"1");
        return;
    };

    let mut cfg = Config::load();
    if let updater::Startup::Exit = updater::on_startup(cfg.auto_update, &cfg.update_channel, &cfg.skipped_version) {
        return;
    }

    let profile = args
        .iter()
        .find_map(|a| a.strip_prefix("--profile="))
        .filter(|id| *id == "default" || cfg.profiles.iter().any(|p| p.id == *id))
        .map(str::to_string)
        .unwrap_or_else(|| cfg.active_profile.clone());
    config::set_profile(&profile);
    let prof_dir = config::profile_dir(&profile);
    let _ = std::fs::create_dir_all(&prof_dir);

    // Offer Microsoft's download page if WebView2 is missing.
    if !webview2::ensure("Treogram") {
        return;
    }

    if cfg.sound_priority == "chime" || (cfg.sound_priority == "warm" && !cfg.bell_offered) {
        cfg.sound_priority = "bell".into();
    }
    if !cfg.bell_offered {
        cfg.bell_offered = true;
    }
    if cfg.active_profile != profile {
        cfg.active_profile = profile.clone();
    }
    cfg.sanitize();
    cfg.save();
    if cfg.start_with_windows {
        let _ = config::set_autostart(true); // keep the path current if the exe moved
    }
    let relaunch_hidden = data.join("updates").join("relaunch-hidden");
    let updated = args.iter().any(|a| a == updater::UPDATED_ARG);
    let hidden_after_update = updated && relaunch_hidden.exists();
    let _ = std::fs::remove_file(&relaunch_hidden);
    // After "Install now" the window comes back even if Treogram was first started hidden;
    // after a quiet update in the tray it stays in the tray.
    let start_hidden = if updated {
        hidden_after_update
    } else {
        !args.iter().any(|a| a == "--restarted") && (cfg.start_minimized || args.iter().any(|a| a == "--minimized"))
    };

    let icon_png = data.join("icon.png");
    let _ = icon::write_png(&icon_png, 256);
    let custom_png = data.join("custom-icon.png");
    notify::register_app_id(if cfg.app_icon == "custom" && custom_png.exists() { &custom_png } else { &icon_png });

    let chat_bg_image = std::fs::read(data.join("chat-bg.jpg")).ok().map(|b| format!("data:image/jpeg;base64,{}", b64_enc(&b)));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let (small_icon, big_icon, tray_img) = app_icons(&cfg);
    let mut wb = WindowBuilder::new()
        .with_title("Treogram")
        .with_inner_size(TaoLogicalSize::new(1320.0, 860.0))
        .with_min_inner_size(TaoLogicalSize::new(760.0, 520.0))
        .with_window_icon(small_icon)
        .with_taskbar_icon(big_icon)
        .with_visible(false);
    let ws = cfg.window.clone();
    if cfg.remember_window && ws.w >= 600 && ws.h >= 400 {
        wb = wb.with_inner_size(PhysicalSize::new(ws.w, ws.h)).with_position(PhysicalPosition::new(ws.x, ws.y));
    }
    let window = wb.build(&event_loop).expect("failed to create window");
    // A saved position on a monitor that's gone would put the window off-screen.
    if cfg.remember_window && ws.w >= 600 {
        let on_screen = window.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            ws.x + 100 >= p.x && ws.y + 50 >= p.y && ws.x + 100 <= p.x + s.width as i32 && ws.y + 50 <= p.y + s.height as i32
        });
        if !on_screen {
            window.set_outer_position(PhysicalPosition::new(100, 100));
        }
        if ws.maximized {
            window.set_maximized(true);
        }
    }

    let args_str = browser_args(&cfg);
    let look_full = look::build(&cfg, chat_bg_image.as_deref());
    let look_lite = look::build(&cfg, None);
    let mut ctx = WebContext::new(Some(prof_dir.join("WebView")));
    // Creation order = stacking order: the watcher sits underneath the visible page.
    let watcher = if cfg.watcher {
        Some(build_instagram(&mut ctx, &window, Role::Watcher, &cfg, &look_lite, INBOX, &args_str, &proxy).expect("watcher webview"))
    } else {
        None
    };
    let main_view = build_instagram(&mut ctx, &window, Role::Main, &cfg, &look_full, &start_path(&cfg), &args_str, &proxy).expect("main webview");
    let sidebar = build_sidebar(&mut ctx, &window, &look_lite, &args_str, &proxy).expect("sidebar webview");
    let popup = popup::Popup::new(&event_loop, &mut ctx, proxy.clone(), UserEvent::Popup, &args_str);

    // ---- tray
    let open_item = MenuItem::new("Open Treogram", true, None);
    let settings_item = MenuItem::new("Settings", true, None);
    let all_item = CheckMenuItem::new("Everyone can reach me", true, cfg.mode == NotifyMode::All, None);
    let prio_item = CheckMenuItem::new("Hearts only", true, cfg.mode == NotifyMode::Priority, None);
    let mute_item = CheckMenuItem::new("Do not disturb", true, cfg.mode == NotifyMode::Mute, None);
    let focus_item = CheckMenuItem::new("Focus mode", true, cfg.focus_mode, None);
    let pause_item = MenuItem::new("Pause videos", true, None);
    let quit_item = MenuItem::new("Quit Treogram", true, None);
    let tray_menu = Menu::new();
    let _ = tray_menu.append_items(&[
        &open_item,
        &settings_item,
        &PredefinedMenuItem::separator(),
        &all_item,
        &prio_item,
        &mute_item,
        &PredefinedMenuItem::separator(),
        &focus_item,
        &pause_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Treogram")
        .with_icon(tray_img.unwrap_or_else(|| tray_icon::Icon::from_rgba(icon::rgba(32), 32, 32).expect("tray icon")))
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
    let up = proxy.clone();
    let updater = updater::Updater::new(&cfg.update_channel, &cfg.skipped_version, move |s| {
        let _ = up.send_event(UserEvent::Update(s));
    });
    let update = updater.status();

    let mut app = App {
        window,
        ctx,
        browser_args: args_str,
        sidebar,
        main: main_view,
        watcher,
        tray,
        menu: TrayMenu {
            open: open_item.id().clone(),
            settings: settings_item.id().clone(),
            pause: pause_item.id().clone(),
            quit: quit_item.id().clone(),
            all: all_item,
            priority: prio_item,
            mute: mute_item,
            focus: focus_item,
        },
        popup,
        settings: None,
        settings_ready: false,
        settings_target: None,
        integration_seq: 0,
        integration_busy: false,
        updater,
        update,
        proxy,
        card_launch: HashMap::new(),
        show_request,
        after: After::Nothing,
        cfg,
        started: Instant::now(),
        healthy: false,
        sidebar_ready: false,
        sidebar_overlay: false,
        sidebar_preview: None,
        focused: !start_hidden,
        hidden_trimmed: false,
        window_dirty: None,
        chat_bg_image,
        activity: VecDeque::new(),
        recent: Vec::new(),
        pin_unread: HashMap::new(),
        page_path: INBOX.into(),
        page_title: String::new(),
        page_chat: String::new(),
        pending_chat: None,
        page_theme: String::new(),
        profile_path: String::new(),
        avatars: HashMap::new(),
        chats: Vec::new(),
        notes: Vec::new(),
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
    app.apply_zoom();
    app.apply_titlebars();
    app.refresh_badges();
    if start_hidden {
        app.set_trimmed(true);
    } else {
        app.window.set_visible(true);
    }
    if config::profile() != "default" {
        let name = app.cfg.profiles.iter().find(|p| p.id == config::profile()).map(|p| p.name.clone()).unwrap_or_default();
        app.window.set_title(&format!("Treogram · {name}"));
    }

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        let settings_id = app.settings.as_ref().map(|s| s.id());
        match event {
            Event::WindowEvent { window_id, event, .. } if window_id == app.window.id() => match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    app.layout();
                    app.window_dirty = Some(Instant::now());
                }
                WindowEvent::Moved(_) => app.window_dirty = Some(Instant::now()),
                WindowEvent::Focused(f) => app.focused = f,
                WindowEvent::CloseRequested => {
                    if app.cfg.close_to_tray {
                        app.save_window_state();
                        app.hide_to_tray();
                    } else {
                        app.on_quit();
                        *control_flow = ControlFlow::Exit;
                    }
                }
                _ => {}
            },
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if Some(window_id) == settings_id => {
                app.settings = None; // closes the window and frees its webview
                app.settings_ready = false;
                app.settings_target = None;
                app.integration_seq += 1;
                app.integration_busy = false;
            }
            Event::UserEvent(ev) => match ev {
                UserEvent::Sidebar(m) => app.on_sidebar(&m),
                UserEvent::Insta(role, m) => app.on_insta(role, &m),
                UserEvent::Title(role, t) => app.on_title(role, &t),
                UserEvent::Popup(m) => app.on_popup(&m),
                UserEvent::Settings(m) => app.on_settings(&m),
                UserEvent::Integration(seq, payload) => {
                    if seq == app.integration_seq {
                        app.integration_busy = false;
                        app.integration_result(&payload);
                    }
                }
                UserEvent::Update(s) => app.on_update(s),
                UserEvent::Tick => app.on_tick(),
                UserEvent::Tray(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. })
                | UserEvent::Tray(TrayIconEvent::DoubleClick { .. }) => app.show_window(),
                UserEvent::Tray(_) => {}
                UserEvent::Menu(e) => {
                    if e.id == app.menu.open {
                        app.show_window();
                    } else if e.id == app.menu.settings {
                        app.after = After::OpenSettings;
                    } else if e.id == app.menu.pause {
                        let _ = app.main.evaluate_script("window.__treoMedia?window.__treoMedia('pause'):document.querySelectorAll('video').forEach(v=>v.pause())");
                    } else if e.id == app.menu.quit {
                        app.on_quit();
                        *control_flow = ControlFlow::Exit;
                    } else if e.id == *app.menu.all.id() {
                        app.set_mode(NotifyMode::All);
                    } else if e.id == *app.menu.priority.id() {
                        app.set_mode(NotifyMode::Priority);
                    } else if e.id == *app.menu.mute.id() {
                        app.set_mode(NotifyMode::Mute);
                    } else if e.id == *app.menu.focus.id() {
                        app.run_action("focus", &Value::Null);
                    }
                }
            },
            _ => {}
        }
        match std::mem::replace(&mut app.after, After::Nothing) {
            After::OpenSettings => app.open_settings(target),
            After::Exit => {
                app.save_window_state();
                app.cfg.save();
                *control_flow = ControlFlow::Exit;
            }
            After::Nothing => {}
        }
    });
}
