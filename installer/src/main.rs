//! Treogram-Setup.exe: a single-file installer.
//!
//! * Carries the release build of Treogram inside itself (include_bytes!).
//! * Installs per-user into %LOCALAPPDATA%\Programs\Treogram (no admin prompt).
//! * Offers Microsoft's download page if the WebView2 Runtime is missing.
//! * Adds Start-menu / desktop shortcuts and an "Installed apps" entry whose
//!   Uninstall button runs this same program with --uninstall.
//!
//! The installer's own UI is a small HTML page (ui/setup.html) in a frameless window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
#[path = "../../src/icon.rs"]
mod icon;
#[path = "../../src/webview2.rs"]
mod webview2;

use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, WindowBuilder},
};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE};
use wry::{WebContext, WebViewBuilder, http::Request};

const APP_EXE: &[u8] = include_bytes!(env!("TREOGRAM_APP_EXE"));
const UI: &str = include_str!("../ui/setup.html");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Treogram";
const APP_ID_KEY: &str = r"Software\Classes\AppUserModelId\Treogram.Desktop";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

enum UserEvent {
    /// Run this JavaScript in the page.
    Js(String),
    Finished(Result<(), String>),
    Ipc(String),
    Exit,
}

// ───────────────────────────── paths ─────────────────────────────

/// Where Treogram goes. Starts as the existing install (or the default) and changes
/// when the user picks another folder on the welcome page.
static INSTALL_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn default_install_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Programs").join("Treogram")
}
fn install_dir() -> PathBuf {
    INSTALL_DIR.lock().unwrap().clone().unwrap_or_else(default_install_dir)
}
fn set_install_dir(dir: PathBuf) {
    *INSTALL_DIR.lock().unwrap() = Some(dir);
}
/// The folder the registry says Treogram is installed in, if it's still there.
fn registered_install_dir() -> Option<PathBuf> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).ok()?;
    let dir: String = key.get_value("InstallLocation").ok()?;
    let dir = PathBuf::from(dir);
    dir.join("Treogram.exe").exists().then_some(dir)
}
/// The uninstaller lives next to the app, so its own folder is the install folder.
fn initial_install_dir() -> PathBuf {
    if let Ok(me) = std::env::current_exe()
        && me.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Uninstall Treogram.exe"))
        && let Some(dir) = me.parent()
    {
        return dir.to_path_buf();
    }
    registered_install_dir().unwrap_or_else(default_install_dir)
}

/// Turns a folder the user picked into the folder Treogram goes in: a "Treogram"
/// subfolder, unless they picked one already called that. Checks it can be written to.
fn choose_install_dir(picked: &Path) -> Result<PathBuf, String> {
    let dir = if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Treogram")) {
        picked.to_path_buf()
    } else {
        picked.join("Treogram")
    };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    if let Some(win) = std::env::var_os("WINDIR").map(PathBuf::from)
        && lower(&dir).starts_with(&(lower(&win) + "\\"))
    {
        return Err("Treogram can't go in the Windows folder. Pick another one.".into());
    }
    let existed = dir.exists();
    let ok = std::fs::create_dir_all(&dir).and_then(|_| {
        let probe = write_temp(&dir, b"ok")?;
        std::fs::remove_file(probe)
    });
    if !existed {
        let _ = std::fs::remove_dir(&dir);
    }
    match ok {
        Ok(()) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            Err("That folder needs admin rights. Pick one you own.".into())
        }
        Err(e) => Err(format!("Can't use that folder: {e}")),
    }
}

/// The standard Windows "Select Folder" dialog. None if the user cancels.
fn pick_folder(owner: isize, start: &Path) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, w};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        let _ = dialog.SetTitle(w!("Choose where to install Treogram"));
        let _ = dialog.SetOkButtonLabel(w!("Install here"));
        // Open at the nearest folder that exists (the install folder itself may not yet).
        if let Some(existing) = start.ancestors().find(|p| p.is_dir())
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(existing.as_os_str()), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(HWND(owner as *mut _))).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// Removes Treogram's own files from a folder it used to be installed in, and the
/// folder too if that leaves it empty. Never touches anything else in there.
fn remove_old_install(dir: &Path) {
    let _ = remove_retrying(&dir.join("Treogram.exe"));
    remove_update_leftovers(dir);
    let _ = std::fs::remove_file(dir.join("Uninstall Treogram.exe"));
    let _ = std::fs::remove_dir(dir);
}
fn app_path() -> PathBuf {
    install_dir().join("Treogram.exe")
}
fn uninstaller_path() -> PathBuf {
    install_dir().join("Uninstall Treogram.exe")
}
fn start_menu_link() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs\Treogram.lnk"))
}
fn desktop_link() -> Option<PathBuf> {
    dirs::desktop_dir().map(|d| d.join("Treogram.lnk"))
}
/// Treogram's settings, sign-in and caches (see src/config.rs).
fn user_data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Treogram")
}

// ───────────────────────────── system facts ─────────────────────────────

fn installed_version() -> Option<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).ok()?;
    let v: String = key.get_value("DisplayVersion").ok()?;
    app_path().exists().then_some(v)
}

/// "Windows 11 23H2 · build 22631.5335". (ProductName still says "Windows 10" on 11.)
fn windows_label() -> String {
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return "Windows".into();
    };
    let build: String = k.get_value("CurrentBuild").unwrap_or_default();
    let ubr: u32 = k.get_value("UBR").unwrap_or(0);
    let release: String = k.get_value("DisplayVersion").unwrap_or_default();
    let name = if build.parse::<u32>().unwrap_or(0) >= 22000 { "Windows 11" } else { "Windows 10" };
    let mut s = name.to_string();
    if !release.is_empty() {
        s += &format!(" {release}");
    }
    if !build.is_empty() {
        s += &format!(" · build {build}.{ubr}");
    }
    s
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

// ───────────────────────────── install / uninstall ─────────────────────────────

/// Reports progress to the page: one checklist row and the overall bar.
struct Reporter(EventLoopProxy<UserEvent>);

impl Reporter {
    fn step(&self, id: &str, state: &str, detail: &str, pct: u32) {
        let js = format!("window.setup.step({}, {}, {}, {pct})", json!(id), json!(state), json!(detail));
        let _ = self.0.send_event(UserEvent::Js(js));
    }
    fn finish(&self, result: Result<(), String>) {
        let _ = self.0.send_event(UserEvent::Finished(result));
    }
    /// Lets each row's animation land, so the steps read as steps rather than a flash.
    fn beat(&self) {
        std::thread::sleep(Duration::from_millis(380));
    }
}

fn check_app_closed(path: &Path) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new().write(true).share_mode(0).open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!(
            "Couldn't update {}. Quit Treogram from the system tray, check folder permissions and retry. ({e})",
            path.display()
        )),
    }
}

fn zone_stream(path: &Path) -> PathBuf {
    let mut ads = path.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    PathBuf::from(ads)
}

// Preserve the installer's Windows download marking on both extracted executables.
fn download_zone(setup: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(zone_stream(setup)) {
        Ok(zone) => Ok(Some(zone)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write_file_retrying(path: &Path, bytes: &[u8], zone: Option<&[u8]>) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("missing install directory"))?;
    let tmp = write_temp(dir, bytes)?;
    if let Some(mark) = zone
        && let Err(e) = std::fs::write(zone_stream(&tmp), mark)
    {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let mut last = Ok(());
    for _ in 0..10 {
        last = std::fs::rename(&tmp, path);
        if last.is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let _ = std::fs::remove_file(&tmp);
    last
}

fn write_temp(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = dir.join(format!(".treogram-{}-{stamp}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    let result = file.write_all(bytes);
    drop(file);
    if let Err(err) = result {
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(path)
}

fn create_shortcut(link: &Path, target: &Path, description: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    if let Some(parent) = link.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell_link.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(dir) = target.parent() {
            shell_link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        shell_link.SetDescription(&HSTRING::from(description))?;
        shell_link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
        let file: IPersistFile = shell_link.cast()?;
        file.Save(&HSTRING::from(link.as_os_str()), true)?;
    }
    Ok(())
}

fn install(r: &Reporter, desktop: bool) -> Result<(), String> {
    r.step("windows", "run", "", 6);
    r.beat();
    r.step("windows", "ok", &windows_label(), 14);

    r.step("webview", "run", "", 18);
    r.beat();
    match webview2::version() {
        Some(v) => r.step("webview", "ok", &format!("Version {v} is ready"), 30),
        None => return Err("Install Microsoft Edge WebView2 from Microsoft, then restart setup.".into()),
    }

    r.step("vcrt", "run", "", 34);
    r.beat();
    r.step("vcrt", "ok", "Built into Treogram, nothing to install", 42);

    r.step("copy", "run", "Making room…", 46);
    let dir = install_dir();
    // Moving to a new folder: the old copy goes once the new one is in place.
    let old_dir = registered_install_dir().filter(|old| !same_path(old, &dir));
    check_app_closed(&app_path())?;
    if let Some(old) = &old_dir {
        check_app_closed(&old.join("Treogram.exe"))?;
    }
    let me = std::env::current_exe().map_err(|e| format!("Couldn't locate this installer: {e}"))?;
    let zone = download_zone(&me).map_err(|e| format!("Couldn't read the Windows download marking: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    r.step("copy", "run", &format!("{:.1} MB → {}", APP_EXE.len() as f64 / 1_048_576.0, dir.display()), 56);
    write_file_retrying(&app_path(), APP_EXE, zone.as_deref())
        .map_err(|e| format!("Couldn't write Treogram.exe ({e}). Is Treogram still open?"))?;
    // Keep a copy of this program as the uninstaller (unless it already is one).
    let un = uninstaller_path();
    if !same_file(&me, &un) {
        let setup = std::fs::read(&me).map_err(|e| format!("Couldn't read this installer: {e}"))?;
        write_file_retrying(&un, &setup, zone.as_deref()).map_err(|e| format!("Couldn't save the uninstaller: {e}"))?;
    }
    r.beat();
    r.step("copy", "ok", &dir.display().to_string(), 70);

    r.step("shortcuts", "run", "", 74);
    let mut made = vec![];
    if let Some(l) = start_menu_link() {
        create_shortcut(&l, &app_path(), "Instagram DMs, Discord-style").map_err(|e| format!("Start menu shortcut: {e}"))?;
        made.push("Start menu");
    }
    match desktop_link() {
        Some(l) if desktop => {
            create_shortcut(&l, &app_path(), "Instagram DMs, Discord-style").map_err(|e| format!("Desktop shortcut: {e}"))?;
            made.push("Desktop");
        }
        Some(l) => {
            let _ = std::fs::remove_file(l);
        }
        None => {}
    }
    r.beat();
    r.step("shortcuts", "ok", &made.join(" + "), 86);

    r.step("register", "run", "", 90);
    if old_dir.is_some()
        && let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_QUERY_VALUE | KEY_SET_VALUE)
        && run.get_value::<String, _>("Treogram").is_ok()
    {
        run.set_value("Treogram", &format!("\"{}\" --minimized", app_path().display()))
            .map_err(|e| format!("Couldn't update the startup shortcut: {e}"))?;
    }
    register_uninstaller().map_err(|e| format!("Couldn't register with Windows: {e}"))?;
    if let Some(old) = old_dir {
        remove_old_install(&old);
    }
    r.beat();
    r.step("register", "ok", "Listed in Settings → Apps → Installed apps", 100);
    Ok(())
}

fn register_uninstaller() -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL_KEY)?;
    let un = uninstaller_path();
    let app = app_path();
    key.set_value("DisplayName", &"Treogram")?;
    key.set_value("DisplayVersion", &VERSION)?;
    key.set_value("Publisher", &"Treogram")?;
    key.set_value("DisplayIcon", &format!("{},0", app.display()))?;
    key.set_value("UninstallString", &format!("\"{}\" --uninstall", un.display()))?;
    key.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --quiet", un.display()))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let kb = (APP_EXE.len() + std::fs::metadata(&un).map(|m| m.len() as usize).unwrap_or(0)) / 1024;
    key.set_value("EstimatedSize", &(kb as u32))?;
    key.set_value("InstallLocation", &install_dir().display().to_string())?;
    Ok(())
}

/// Tells the page which folder Treogram will be installed in.
fn dir_js(dir: &Path, error: Option<&str>) -> String {
    format!(
        "window.setup.dir({}, {}, {})",
        json!(dir.display().to_string()),
        same_path(dir, &default_install_dir()),
        json!(error)
    )
}

/// Same folder, ignoring case and trailing separators (works for folders not made yet).
fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    same_file(a, b) || norm(a) == norm(b)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn uninstall(r: &Reporter, wipe: bool) -> Result<(), String> {
    r.step("close", "run", "", 10);
    check_app_closed(&app_path())?;
    r.step("close", "ok", "", 25);

    remove_retrying(&app_path()).map_err(|e| format!("Couldn't remove Treogram.exe: {e}"))?;
    r.step("shortcuts", "run", "", 30);
    for l in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(l);
    }
    r.beat();
    r.step("shortcuts", "ok", "", 45);

    r.step("files", "run", "", 50);
    remove_update_leftovers(&install_dir());
    if wipe {
        // WebView2 helper processes can hold files for a moment after the app exits.
        for _ in 0..10 {
            if std::fs::remove_dir_all(user_data_dir()).is_ok() || !user_data_dir().exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    r.beat();
    let detail = if wipe { "App, settings and sign-in removed" } else { "Your settings were kept" };
    r.step("files", "ok", detail, 75);

    r.step("registry", "run", "", 80);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
    let _ = hkcu.delete_subkey_all(APP_ID_KEY);
    if let Ok(run) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
        let _ = run.delete_value("Treogram");
    }
    r.beat();
    r.step("registry", "ok", "", 100);
    Ok(())
}

/// The in-app updater keeps the previous version beside the app for rollback
/// (Treogram.exe.old) and sets aside a version that failed to start (Treogram.exe.bad).
fn remove_update_leftovers(dir: &Path) {
    for name in ["Treogram.exe.old", "Treogram.exe.bad", "Treogram.exe.new"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_probe_and_exe_replacement_preserve_other_files() {
        let parent = std::env::temp_dir().join(format!("treogram-setup-test-{}", std::process::id()));
        let dir = parent.join("Treogram");
        std::fs::create_dir_all(&dir).unwrap();
        let old_probe = dir.join(".treogram-write-test");
        let other_tmp = dir.join("Treogram.new");
        let app = dir.join("Treogram.exe");
        std::fs::write(&old_probe, b"other file").unwrap();
        std::fs::write(&other_tmp, b"other file").unwrap();
        std::fs::write(&app, b"old app").unwrap();

        assert_eq!(choose_install_dir(&parent).unwrap(), dir);
        assert_eq!(choose_install_dir(&dir).unwrap(), dir);
        assert!(check_app_closed(&app).is_ok());
        let open = std::fs::File::open(&app).unwrap();
        assert!(check_app_closed(&app).is_err());
        drop(open);
        assert_eq!(download_zone(&app).unwrap(), None);
        let zone = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        write_file_retrying(&app, b"new app", Some(zone)).unwrap();
        assert_eq!(download_zone(&app).unwrap().as_deref(), Some(zone.as_slice()));
        assert_eq!(std::fs::read(&app).unwrap(), b"new app");
        assert_eq!(std::fs::read(&old_probe).unwrap(), b"other file");
        assert_eq!(std::fs::read(&other_tmp).unwrap(), b"other file");

        for file in [&app, &old_probe, &other_tmp] {
            std::fs::remove_file(file).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
        std::fs::remove_dir(&parent).unwrap();
    }
}

fn remove_retrying(p: &Path) -> std::io::Result<()> {
    for _ in 0..10 {
        match std::fs::remove_file(p) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    std::fs::remove_file(p)
}

/// Only the running uninstaller needs deferred cleanup. Keep user-selected paths
/// out of the command text. Remove the directory only if it is empty.
fn schedule_folder_removal() {
    let dir = install_dir();
    let un = uninstaller_path();
    if !std::env::current_exe().is_ok_and(|me| same_file(&me, &un)) {
        let _ = std::fs::remove_file(&un);
        let _ = std::fs::remove_dir(&dir);
        return;
    }
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32");
    let _ = Command::new(system.join("cmd.exe"))
        .current_dir(&system)
        .env("TREOGRAM_UNINSTALL_DIR", &dir)
        .raw_arg(r#"/D /V:OFF /C .\ping.exe 127.0.0.1 -n 3 >NUL & del /Q "%TREOGRAM_UNINSTALL_DIR%\Uninstall Treogram.exe" & rmdir "%TREOGRAM_UNINSTALL_DIR%""#)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn launch_app() {
    let _ = Command::new(app_path()).current_dir(install_dir()).spawn();
}

// ───────────────────────────── main ─────────────────────────────

fn main() {
    let log_dir = std::env::temp_dir().join("Treogram-Setup");
    webview2::install_panic_dialog("Treogram Setup", log_dir.clone());

    let args: Vec<String> = std::env::args().skip(1).collect();
    set_install_dir(initial_install_dir());
    let uninstall_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall"));
    let quiet = args.iter().any(|a| a.eq_ignore_ascii_case("--quiet") || a == "/S");

    if uninstall_mode && (quiet || webview2::version().is_none()) {
        // No UI available (or wanted): plain dialogs only.
        use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO};
        if !quiet
            && webview2::message("Uninstall Treogram", "Remove Treogram from this PC?\n\nYour settings and sign-in are kept.", MB_YESNO | MB_ICONQUESTION)
                != IDYES.0
        {
            return;
        }
        let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
        if let Err(e) = uninstall(&Reporter(event_loop.create_proxy()), false) {
            if !quiet {
                webview2::message("Uninstall Treogram", &e, MB_ICONINFORMATION);
            }
            std::process::exit(1);
        }
        schedule_folder_removal();
        if !quiet {
            webview2::message("Uninstall Treogram", "Treogram was removed.", MB_ICONINFORMATION);
        }
        return;
    }

    if !webview2::ensure("Treogram Setup") {
        return;
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(if uninstall_mode { "Uninstall Treogram" } else { "Treogram Setup" })
        .with_inner_size(LogicalSize::new(880.0, 560.0))
        .with_resizable(false)
        .with_maximizable(false)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_visible(false)
        .with_window_icon(Icon::from_rgba(icon::rgba(32), 32, 32).ok())
        .with_taskbar_icon(Icon::from_rgba(icon::rgba(256), 256, 256).ok())
        .build(&event_loop)
        .expect("could not open the setup window");
    round_corners(window.hwnd());
    if let Some(m) = window.current_monitor() {
        let (ms, mp, ws) = (m.size(), m.position(), window.outer_size());
        window.set_outer_position(tao::dpi::PhysicalPosition::new(
            mp.x + (ms.width as i32 - ws.width as i32) / 2,
            mp.y + (ms.height as i32 - ws.height as i32) / 2,
        ));
    }

    let init = json!({
        "mode": if uninstall_mode { "uninstall" } else { "install" },
        "version": VERSION,
        "installed": installed_version(),
        "dir": install_dir().display().to_string(),
        "isDefault": same_path(&install_dir(), &default_install_dir()),
        "size": format!("{:.1} MB", APP_EXE.len() as f64 / 1_048_576.0),
        "icon": format!("data:image/png;base64,{}", base64(&icon::png_bytes(256).unwrap_or_default())),
        "desktopExists": desktop_link().is_some_and(|p| p.exists()),
    });
    let html = UI.replace("/*__INIT__*/null", &init.to_string().replace('<', "\\u003c"));

    let mut ctx = WebContext::new(Some(log_dir.join("WebView")));
    let ipc = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_html(html)
        .with_background_color((10, 10, 14, 255))
        .with_hotkeys_zoom(false)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req: Request<String>| {
            let _ = ipc.send_event(UserEvent::Ipc(req.into_body()));
        })
        .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .build(&window)
        .expect("could not create the setup page");

    let mut busy = false;
    let mut finished = false;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } if !busy => {
                if finished && uninstall_mode {
                    schedule_folder_removal();
                }
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Exit) => {
                if finished && uninstall_mode {
                    schedule_folder_removal();
                }
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Finished(result)) => {
                busy = false;
                finished = result.is_ok();
                let js = format!("window.setup.finish({finished}, {})", json!(result.err()));
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::Js(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::Ipc(body)) => {
                let msg: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                match msg["t"].as_str().unwrap_or("") {
                    "shown" => window.set_visible(true),
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "min" => window.set_minimized(true),
                    "close" if !busy => {
                        let _ = proxy.send_event(UserEvent::Exit);
                    }
                    "install" if !busy && !finished && !uninstall_mode => {
                        busy = true;
                        let desktop = msg["desktop"].as_bool().unwrap_or(true);
                        let r = Reporter(proxy.clone());
                        std::thread::spawn(move || {
                            let result = install(&r, desktop);
                            r.finish(result);
                        });
                    }
                    "uninstall" if !busy && !finished && uninstall_mode => {
                        busy = true;
                        let wipe = msg["wipe"].as_bool().unwrap_or(false);
                        let r = Reporter(proxy.clone());
                        std::thread::spawn(move || {
                            let result = uninstall(&r, wipe);
                            r.finish(result);
                        });
                    }
                    "launch" if finished && !uninstall_mode => {
                        launch_app();
                        let _ = proxy.send_event(UserEvent::Exit);
                    }
                    "browse" if !busy && !finished && !uninstall_mode => {
                        let current = install_dir();
                        if let Some(picked) = pick_folder(window.hwnd(), &current) {
                            let js = match choose_install_dir(&picked) {
                                Ok(dir) => {
                                    set_install_dir(dir.clone());
                                    dir_js(&dir, None)
                                }
                                Err(e) => dir_js(&current, Some(&e)),
                            };
                            let _ = webview.evaluate_script(&js);
                        }
                    }
                    "resetDir" if !busy && !finished && !uninstall_mode => {
                        set_install_dir(default_install_dir());
                        let _ = webview.evaluate_script(&dir_js(&default_install_dir(), None));
                    }
                    "folder" if finished && !uninstall_mode => {
                        let _ = open::that_detached(install_dir());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    });
}

/// Windows 11 rounded corners for the frameless window (ignored on Windows 10).
fn round_corners(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

