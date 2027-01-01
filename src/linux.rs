//! GTK window and WebKitGTK webview for Linux desktops, including native Wayland.

use crate::{config, icon, look};
use gtk::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use wry::{
    NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix, http::Uri,
};

const INSTAGRAM: &str = "https://www.instagram.com";
const INBOX: &str = "/direct/inbox/";
const PAGES: &[(&str, &str)] = &[
    ("Messages", INBOX),
    ("Home", "/"),
    ("Explore", "/explore/"),
    ("Reels", "/reels/"),
];

fn on_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn allow_navigation(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    let Ok(uri) = url.parse::<Uri>() else {
        return false;
    };
    let Some(host) = uri.host().map(str::to_ascii_lowercase) else {
        return false;
    };
    uri.scheme_str() == Some("https")
        && host != "l.instagram.com"
        && [
            "instagram.com",
            "facebook.com",
            "meta.com",
            "fbcdn.net",
            "cdninstagram.com",
        ]
        .iter()
        .any(|domain| on_domain(&host, domain))
}

fn open_external(url: &str) {
    if url
        .parse::<Uri>()
        .is_ok_and(|uri| matches!(uri.scheme_str(), Some("http" | "https")) && uri.host().is_some())
    {
        let _ = open::that_detached(url);
    }
}

fn appearance(cfg: &config::Config) -> Value {
    let mut appearance = look::build(cfg, None);
    // Linux keeps Instagram's own navigation alongside the GTK toolbar.
    appearance["hideNav"] = json!(false);
    appearance
}

fn page_script(cfg: &config::Config) -> String {
    let appearance = appearance(cfg);
    format!(
        "if (window === window.top && location.protocol === 'https:' && /(^|\\.)instagram\\.com$/i.test(location.hostname)) {{
            window.__TREO_ROLE = 'main';
            window.__TREO_LOOK = {appearance};
            {}
            {}
            {}
            {}
            {}
        }}",
        look::THEMES_JS,
        include_str!("../ui/instagram.js"),
        include_str!("../ui/enhance.js"),
        include_str!("../ui/media.js"),
        include_str!("../ui/feed.js"),
    )
}

fn navigate(view: &WebView, path: &str) {
    if config::valid_path(path) {
        let _ = view.load_url(&format!("{INSTAGRAM}{path}"));
    }
}

fn page_message(view: &WebView, message: &str) {
    let Ok(message) = serde_json::from_str::<Value>(message) else {
        return;
    };
    match message["type"].as_str() {
        Some("action") if message["id"] == "palette" => {
            let mut items: Vec<_> = PAGES
                .iter()
                .map(|(title, path)| json!({"kind": "go", "value": path, "title": title}))
                .collect();
            items.push(json!({"kind":"action", "value":"feed", "title":"Tune feed and manage blocks"}));
            let _ = view.evaluate_script(&format!("window.__treoPalette?.open({});", json!(items)));
        }
        Some("action") if message["id"] == "feed" => {
            let _ = view.evaluate_script("window.__treoFeed?.open()");
        }
        Some("palette") => {
            let pick = &message["pick"];
            if let Some(value) = pick["value"].as_str() {
                match pick["kind"].as_str() {
                    Some("action") if value == "feed" => {
                        let _ = view.evaluate_script("window.__treoFeed?.open()");
                    }
                    Some("go") if PAGES.iter().any(|(_, path)| *path == value) => {
                        navigate(view, value)
                    }
                    Some("search") if value.len() <= 600 => {
                        let query: String =
                            value.bytes().map(|byte| format!("%{byte:02X}")).collect();
                        let _ = view
                            .load_url(&format!("{INSTAGRAM}/explore/search/keyword/?q={query}"));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--treogram-self-test")
    {
        println!("treogram-self-test ok {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    gtk::glib::set_prgname(Some("treogram"));
    gtk::gdk::set_allowed_backends("wayland,x11");
    gtk::init()?;
    let app = gtk::Application::new(
        Some("io.github.treojan.Treogram"),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    app.register(gtk::gio::Cancellable::NONE)?;
    let cfg = Rc::new(RefCell::new(config::Config::load()));
    let data = config::data_dir().join("WebKitGTK");
    std::fs::create_dir_all(&data)?;
    let mut context = WebContext::new(Some(data));

    let window = gtk::ApplicationWindow::new(&app);
    window.set_title("Treogram");
    window.set_default_size(1160, 800);
    let icon = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(icon::png_bytes(64)?))?;
    window.set_icon(Some(&icon));
    window.connect_destroy(|_| gtk::main_quit());

    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    toolbar.set_border_width(6);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.pack_start(&toolbar, false, false, 0);
    layout.pack_start(&content, true, true, 0);
    window.add(&layout);

    // The handler is installed before the webview exists. Store a weak reference so
    // the handler does not keep its own webview alive after the window closes.
    let target = Rc::new(std::cell::OnceCell::<std::rc::Weak<WebView>>::new());
    let ipc_target = Rc::clone(&target);
    let view = Rc::new(
        WebViewBuilder::new_with_web_context(&mut context)
            .with_url(format!("{INSTAGRAM}{INBOX}"))
            .with_initialization_script(page_script(&cfg.borrow()))
            .with_navigation_handler(|url| {
                if allow_navigation(&url) {
                    return true;
                }
                open_external(&url);
                false
            })
            .with_new_window_req_handler(|url, _| {
                if allow_navigation(&url) || url.is_empty() {
                    NewWindowResponse::Allow
                } else {
                    open_external(&url);
                    NewWindowResponse::Deny
                }
            })
            .with_ipc_handler(move |request| {
                let uri = request.uri();
                if uri.scheme_str() == Some("https")
                    && uri
                        .host()
                        .is_some_and(|host| on_domain(host, "instagram.com"))
                    && request.body().len() < 4096
                    && let Some(view) = ipc_target.get().and_then(std::rc::Weak::upgrade)
                {
                    page_message(&view, request.body());
                }
            })
            .build_gtk(&content)?,
    );
    let _ = target.set(Rc::downgrade(&view));

    let back = gtk::Button::from_icon_name(Some("go-previous-symbolic"), gtk::IconSize::Button);
    back.set_tooltip_text(Some("Go back"));
    let page = Rc::clone(&view);
    back.connect_clicked(move |_| {
        let _ = page.evaluate_script("history.back()");
    });
    toolbar.pack_start(&back, false, false, 0);
    let reload = gtk::Button::from_icon_name(Some("view-refresh-symbolic"), gtk::IconSize::Button);
    reload.set_tooltip_text(Some("Reload"));
    let page = Rc::clone(&view);
    reload.connect_clicked(move |_| {
        let _ = page.reload();
    });
    toolbar.pack_start(&reload, false, false, 0);

    for &(title, path) in PAGES {
        let button = gtk::Button::with_label(title);
        let page = Rc::clone(&view);
        button.connect_clicked(move |_| navigate(&page, path));
        toolbar.pack_start(&button, false, false, 0);
    }

    let filters = gtk::Button::with_label("Tune feed");
    let page = Rc::clone(&view);
    filters.connect_clicked(move |_| {
        let _ = page.evaluate_script("window.__treoFeed?.open()");
    });
    toolbar.pack_start(&filters, false, false, 0);

    let themes = gtk::ComboBoxText::new();
    themes.set_tooltip_text(Some("Treogram theme"));
    for (id, name) in look::names(&cfg.borrow()) {
        themes.append(Some(&id), &name);
    }
    themes.set_active_id(Some(&cfg.borrow().theme));
    themes.connect_changed(move |themes| {
        if let Some(id) = themes.active_id() {
            let mut cfg = cfg.borrow_mut();
            cfg.theme = id.to_string();
            cfg.save();
            let appearance = appearance(&cfg);
            let _ = view.evaluate_script(&format!("window.__treoApply?.({appearance});"));
        }
    });
    toolbar.pack_end(&themes, false, false, 0);

    window.show_all();
    gtk::main();
    Ok(())
}
