//! Treogram uses the Microsoft Edge WebView2 Runtime for all windows.
//! Direct users to Microsoft if the runtime is missing.

use std::path::PathBuf;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

const DOWNLOAD_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/#download-section";

/// The installed WebView2 Runtime version, if any.
pub fn version() -> Option<String> {
    wry::webview_version().ok().filter(|v| !v.is_empty() && v != "0.0.0.0")
}

/// Shows a message box and returns the button pressed.
pub fn message(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), style | MB_SETFOREGROUND).0 }
}

/// Keep prerequisite downloads and execution under the user's control.
pub fn ensure(title: &str) -> bool {
    if version().is_some() {
        return true;
    }
    let ask = "Treogram needs the Microsoft Edge WebView2 Runtime.\n\n\
               Open Microsoft's download page? Install the Evergreen Runtime, then reopen Treogram or setup.";
    if message(title, ask, MB_YESNO | MB_ICONINFORMATION) == IDYES.0
        && open::that_detached(DOWNLOAD_PAGE).is_err()
    {
        message(title, &format!("Open this link in your browser:\n{DOWNLOAD_PAGE}"), MB_ICONERROR);
    }
    false
}

/// When a windowed app panics there is no console to see why: write the reason to
/// crash.log and show it, instead of silently vanishing.
pub fn install_panic_dialog(title: &'static str, log_dir: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown error".into());
        let at = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
        let log = log_dir.join("crash.log");
        let _ = std::fs::create_dir_all(&log_dir);
        let _ = std::fs::write(&log, format!("{msg}{at}\n"));
        let text = format!(
            "{title} hit a problem and has to close.\n\n{msg}\n\nDetails were saved to:\n{}",
            log.display()
        );
        message(title, &text, MB_ICONERROR);
    }));
}
