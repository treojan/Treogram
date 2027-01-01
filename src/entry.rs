#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg_attr(target_os = "linux", allow(dead_code))]
mod config;
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod icon;
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod look;
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod sound;

#[cfg(windows)]
mod http;
#[cfg(windows)]
mod integrations;
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod notify;
#[cfg(windows)]
mod popup;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod updater;
#[cfg(windows)]
mod webview2;
#[cfg(windows)]
#[path = "main.rs"]
mod windows_app;

#[cfg(target_os = "linux")]
mod linux;

fn main() {
    #[cfg(windows)]
    windows_app::run();

    #[cfg(target_os = "linux")]
    if let Err(error) = linux::run() {
        eprintln!("Treogram: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("Treogram supports Windows and Linux");
