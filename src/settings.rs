//! The Settings window: its own native window (with a normal title bar, which the hub colours)
//! holding one webview that shows ui/settings.html. Created on demand by the hub and dropped
//! when the user closes it. All logic lives in the page; messages go straight to the hub.

use tao::platform::windows::WindowBuilderExtWindows;
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    window::{Icon, Window, WindowBuilder, WindowId},
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, http::Request};

const WIDTH: f64 = 980.0;
const HEIGHT: f64 = 680.0;
const MIN_WIDTH: f64 = 760.0;
const MIN_HEIGHT: f64 = 520.0;
/// Shown until the page paints (matches the page's neutral dark background).
const BACKGROUND: (u8, u8, u8, u8) = (0x0c, 0x0c, 0x0e, 255);

pub struct SettingsWindow {
    pub window: Window,
    pub webview: WebView,
}

impl SettingsWindow {
    /// Build the window hidden, centre it on the monitor under the mouse (where the user just
    /// asked for Settings), then show it. `html` is the finished page (themes already inlined);
    /// `args` is the browser-arguments string every Treogram webview uses.
    pub fn open<T: 'static>(
        target: &EventLoopWindowTarget<T>,
        ctx: &mut WebContext,
        html: String,
        proxy: EventLoopProxy<T>,
        wrap: fn(String) -> T,
        args: &str,
    ) -> Option<SettingsWindow> {
        let window = WindowBuilder::new()
            .with_title("Treogram Settings")
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
            .with_window_icon(Icon::from_rgba(crate::icon::rgba(32), 32, 32).ok())
            .with_taskbar_icon(Icon::from_rgba(crate::icon::rgba(256), 256, 256).ok())
            .with_background_color(BACKGROUND)
            .with_visible(false)
            .build(target)
            .ok()?;

        let monitor = target
            .cursor_position()
            .ok()
            .and_then(|p| target.monitor_from_point(p.x, p.y))
            .or_else(|| target.primary_monitor())
            .or_else(|| window.current_monitor());
        if let Some(m) = monitor {
            // The window was measured at the DPI it was created on; scale that to the target
            // monitor's DPI (Windows resizes it the same way once it lands there).
            let ratio = m.scale_factor() / window.scale_factor();
            let outer = window.outer_size();
            let (ow, oh) = ((outer.width as f64 * ratio) as i32, (outer.height as f64 * ratio) as i32);
            let (mw, mh) = (m.size().width as i32, m.size().height as i32);
            let x = m.position().x + ((mw - ow) / 2).max(0);
            let y = m.position().y + ((mh - oh) / 2).max(0);
            window.set_outer_position(PhysicalPosition::new(x, y));
        }

        let webview = WebViewBuilder::new_with_web_context(ctx)
            .with_html(html)
            .with_background_color(BACKGROUND)
            .with_hotkeys_zoom(false)
            .with_additional_browser_args(args)
            .with_ipc_handler(move |req: Request<String>| {
                let _ = proxy.send_event(wrap(req.into_body()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .build(&window)
            .ok()?;

        window.set_visible(true);
        window.set_focus();
        Some(SettingsWindow { window, webview })
    }

    /// Run a script in the page (e.g. `window.settings.state({...})`).
    pub fn eval(&self, js: &str) {
        let _ = self.webview.evaluate_script(js);
    }

    /// Bring the window to the front (restoring it if minimised).
    pub fn focus(&self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
        let _ = self.webview.focus();
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }
}
