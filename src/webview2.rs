//! Microsoft Edge WebView2 Runtime: Treogram draws everything with it, so it must be
//! there before any window opens. Most Windows 11 PCs have it, but debloated or
//! "lite" Windows builds often strip it out. This module checks for it and, if it is
//! missing, downloads Microsoft's official bootstrapper and runs it.
//!
//! Shared by the app (src/main.rs) and the installer (installer/src/main.rs).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::UI::WindowsAndMessaging::{
    IDOK, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_OKCANCEL, MB_SETFOREGROUND, MB_YESNO,
    MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

/// Microsoft's permanent link to the Evergreen WebView2 bootstrapper (a ~2 MB online installer).
const BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
/// Where people can get it by hand if the automatic route fails.
const DOWNLOAD_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/#download-section";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The installed WebView2 Runtime version, if any.
pub fn version() -> Option<String> {
    wry::webview_version().ok().filter(|v| !v.is_empty() && v != "0.0.0.0")
}

/// Shows a message box and returns the button pressed.
pub fn message(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), style | MB_SETFOREGROUND).0 }
}

/// Makes sure WebView2 is installed, asking first. Returns false if it still isn't
/// (the person said no, or the install failed); the caller should then quit.
pub fn ensure(title: &str) -> bool {
    if version().is_some() {
        return true;
    }
    let ask = "Treogram needs the Microsoft Edge WebView2 Runtime, and it isn't installed on this PC.\n\n\
               Install it now? It's a free Microsoft component (about 150 MB), \
               downloaded from microsoft.com. This takes a minute or two.";
    if message(title, ask, MB_YESNO | MB_ICONINFORMATION) != IDYES.0 {
        return false;
    }
    loop {
        if install().is_ok() && version().is_some() {
            return true;
        }
        let fail = "WebView2 could not be installed automatically.\n\n\
                    Check your internet connection and press OK to try again, or Cancel to open \
                    Microsoft's download page and install the \"Evergreen Bootstrapper\" by hand.";
        if message(title, fail, MB_OKCANCEL | MB_ICONERROR) != IDOK.0 {
            let _ = open::that_detached(DOWNLOAD_PAGE);
            return false;
        }
    }
}

/// Downloads the bootstrapper and runs it (it shows Microsoft's own progress window).
fn install() -> Result<(), String> {
    let dir = std::env::temp_dir().join("Treogram-WebView2");
    let _ = std::fs::create_dir_all(&dir);
    let setup = dir.join("MicrosoftEdgeWebview2Setup.exe");
    let _ = std::fs::remove_file(&setup);
    download(&setup)?;
    let status = Command::new(&setup)
        .arg("/install")
        .status()
        .map_err(|e| format!("could not start the WebView2 installer: {e}"))?;
    let _ = std::fs::remove_file(&setup);
    // The bootstrapper exits non-zero when it's already installed too, so judge by the
    // version check afterwards rather than by this code.
    let _ = status;
    Ok(())
}

/// curl.exe ships with Windows 10 1803+ and every Windows 11; PowerShell is the fallback.
fn download(to: &Path) -> Result<(), String> {
    let system32 = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("System32");
    let curl = Command::new(system32.join("curl.exe"))
        .args(["-L", "-f", "-s", "--retry", "2", "-o"])
        .arg(to)
        .arg(BOOTSTRAPPER_URL)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if matches!(curl, Ok(s) if s.success()) && is_exe(to) {
        return Ok(());
    }
    let ps = format!(
        "$ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol='Tls12'; \
         Invoke-WebRequest -UseBasicParsing -Uri '{BOOTSTRAPPER_URL}' -OutFile '{}'",
        to.display()
    );
    let _ = Command::new(system32.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if is_exe(to) { Ok(()) } else { Err("download failed".into()) }
}

fn is_exe(p: &Path) -> bool {
    std::fs::read(p).is_ok_and(|b| b.len() > 100_000 && b.starts_with(b"MZ"))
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
