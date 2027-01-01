//! Native smoke test, using an isolated WebView2 profile and no Instagram navigation.
#![cfg(windows)]

use std::time::{Duration, Instant};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{run_return::EventLoopExtRunReturn, windows::EventLoopBuilderExtWindows},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

#[test]
#[ignore = "requires a Windows desktop and WebView2"]
fn native_pages_accept_state_and_return_actions() {
    let folder = std::env::temp_dir().join(format!("treogram-view-test-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let mut events = EventLoopBuilder::<(usize, String)>::with_user_event()
        .with_any_thread(true)
        .build();
    let mut context = WebContext::new(Some(folder.clone()));
    let pages = [
        (
            include_str!("../ui/sidebar.html"),
            r#"treo.render({cfg:{mode:"all",sidebar_width:340},page:{path:"/"},loggedIn:true,chats:[],activity:[]});
               document.querySelector('[data-cmd="quick"]').click();
               document.querySelector('[data-cmd="agents"]').click();"#,
        ),
        (
            include_str!("../ui/settings.html"),
            r#"settings.state({cfg:{...DEF},defaults:DEF});
               settings.go("agents");
               document.querySelector('[data-act="agentModels"]').click();"#,
        ),
        (
            include_str!("../ui/popup.html"),
            r#"pop.add({id:"demo",kind:"message",name:"Sam",sub:"New message",body:"Hello"});
               document.querySelector(".card").click();"#,
        ),
    ];
    let mut views = Vec::new();
    for (i, (html, _)) in pages.iter().enumerate() {
        let window = WindowBuilder::new()
            .with_visible(false)
            .build(&events)
            .unwrap();
        let proxy = events.create_proxy();
        let webview = WebViewBuilder::new_with_web_context(&mut context)
            .with_html(html.replace("/*__THEMES__*/", include_str!("../ui/themes.js")))
            .with_ipc_handler(move |request| {
                let _ = proxy.send_event((i, request.into_body()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build(&window)
            .unwrap();
        views.push((webview, window));
    }

    let end = Instant::now() + Duration::from_secs(20);
    let mut received = [false; 3];
    events.run_return(|event, _, flow| {
        if let Event::UserEvent((i, raw)) = event {
            let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
            match (i, value["t"].as_str()) {
                (_, Some("ready")) => views[i].0.evaluate_script(pages[i].1).unwrap(),
                (0, Some("action")) => received[0] = value["id"] == "agents",
                (1, Some("integration")) => received[1] = value["op"] == "models",
                (2, Some("click")) => received[2] = value["id"] == "demo",
                _ => {}
            }
        }
        *flow = if received.iter().all(|ok| *ok) || Instant::now() >= end {
            ControlFlow::Exit
        } else {
            ControlFlow::WaitUntil(end)
        };
    });
    drop(views);
    drop(context);
    // WebView2 may briefly hold profile handles after the controllers close.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&folder).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(received, [true; 3], "sidebar, settings, popup");
}
