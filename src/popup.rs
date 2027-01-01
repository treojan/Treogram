//! Treogram's own corner pop-ups: a small borderless, always-on-top, transparent window
//! in the bottom-right corner (above the taskbar) that shows ui/popup.html. It never
//! takes focus from what you're doing, and hides itself when the last card is gone.

use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::{
    dpi::LogicalSize,
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    window::{Window, WindowBuilder},
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SPI_GETWORKAREA, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowPos, ShowWindow, SystemParametersInfoW,
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, http::Request};

const HTML: &str = include_str!("../ui/popup.html");
/// Card column width in CSS pixels (card + 12px margins each side).
const WIDTH: f64 = 372.0;

pub struct Popup {
    window: Window,
    view: WebView,
    ready: bool,
    queued: Vec<String>,
    shown: bool,
}

impl Popup {
    pub fn new<T: 'static>(
        target: &EventLoopWindowTarget<T>,
        ctx: &mut WebContext,
        proxy: EventLoopProxy<T>,
        to_event: fn(String) -> T,
        browser_args: &str,
    ) -> Option<Self> {
        let window = WindowBuilder::new()
            .with_title("Treogram notifications")
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_focused(false)
            .with_visible(false)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_inner_size(LogicalSize::new(WIDTH, 10.0))
            .build(target)
            .ok()?;
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_html(HTML)
            .with_transparent(true)
            .with_hotkeys_zoom(false)
            .with_additional_browser_args(browser_args)
            .with_ipc_handler(move |req: Request<String>| {
                let _ = proxy.send_event(to_event(req.into_body()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build(&window)
            .ok()?;
        Some(Self { window, view, ready: false, queued: Vec::new(), shown: false })
    }

    fn eval(&mut self, js: String) {
        if self.ready {
            let _ = self.view.evaluate_script(&js);
        } else {
            self.queued.push(js);
        }
    }

    /// Show a card (a JSON object, see popup.html `pop.add`).
    pub fn add(&mut self, card: &serde_json::Value) {
        self.eval(format!("window.pop&&window.pop.add({card})"));
    }

    pub fn remove(&mut self, id: &str) {
        let id = serde_json::to_string(id).unwrap_or_default();
        self.eval(format!("window.pop&&window.pop.remove({id})"));
    }

    /// Messages coming back from the page. Returns (kind, id) for "click"/"dismiss".
    pub fn on_message(&mut self, raw: &str) -> Option<(String, String)> {
        let v: serde_json::Value = serde_json::from_str(raw).ok()?;
        match v.get("t").and_then(|t| t.as_str())? {
            "ready" => {
                self.ready = true;
                for js in std::mem::take(&mut self.queued) {
                    let _ = self.view.evaluate_script(&js);
                }
                None
            }
            "size" => {
                let h = v.get("h").and_then(|h| h.as_f64()).unwrap_or(0.0);
                self.place(h);
                None
            }
            t @ ("click" | "dismiss") => Some((t.to_string(), v.get("id")?.as_str()?.to_string())),
            _ => None,
        }
    }

    /// Size the window to the card stack and pin it to the bottom-right of the work area
    /// (the screen minus the taskbar). Height 0 hides it.
    fn place(&mut self, css_height: f64) {
        let hwnd = HWND(self.window.hwnd() as *mut _);
        if css_height <= 0.0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            self.shown = false;
            return;
        }
        let mut area = RECT::default();
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut area as *mut RECT as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        let scale = self.window.scale_factor();
        let w = (WIDTH * scale).round() as i32;
        let h = (css_height * scale).round() as i32;
        let x = area.right - w;
        let y = area.bottom - h;
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.shown = true;
    }
}
