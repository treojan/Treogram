//! Windows app identity. Treogram draws its own pop-ups (see popup.rs), but it still
//! registers an AppUserModelID so the taskbar groups it under its own name and icon.

use std::path::Path;
use windows::core::HSTRING;

pub const APP_ID: &str = "Treogram.Desktop";

/// Register our AppUserModelID (HKCU, no admin needed) and use it for this process.
pub fn register_app_id(icon_png: &Path) {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let path = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path) {
        let _ = key.set_value("DisplayName", &"Treogram");
        let _ = key.set_value("IconUri", &icon_png.to_string_lossy().to_string());
    }
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            &HSTRING::from(APP_ID),
        );
    }
}
