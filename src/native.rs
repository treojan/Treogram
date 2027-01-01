//! Small Windows helpers: title-bar colours, save dialogs, process statistics, OS facts.

use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

// ───────────────────────────── title bar ─────────────────────────────

/// Colour the native title bar (Windows 11; older versions ignore it). `None` = system default.
pub fn set_titlebar(hwnd: isize, caption: Option<&str>, text: Option<&str>, dark: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
    };
    const DEFAULT: u32 = 0xFFFF_FFFF;
    let colorref = |hex: Option<&str>| -> u32 {
        match hex.and_then(parse_hex) {
            // COLORREF is 0x00BBGGRR.
            Some((r, g, b)) => (b as u32) << 16 | (g as u32) << 8 | r as u32,
            None => DEFAULT,
        }
    };
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let dark_flag: i32 = dark as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_flag as *const _ as *const _, 4);
        let cap = colorref(caption);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &cap as *const _ as *const _, 4);
        let txt = colorref(text);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &txt as *const _ as *const _, 4);
    }
}

pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Relative luminance (WCAG), for picking readable title text.
pub fn is_light(hex: &str) -> bool {
    let Some((r, g, b)) = parse_hex(hex) else { return false };
    let lin = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.4
}

// ───────────────────────────── save dialog ─────────────────────────────

/// The standard Windows "Save as" dialog. Returns the chosen path (None if cancelled).
pub fn save_dialog(owner: isize, title: &str, file_name: &str, filter_name: &str, ext: &str) -> Option<PathBuf> {
    file_dialog(owner, title, Some(file_name), filter_name, ext)
}

pub fn open_dialog(owner: isize, title: &str, filter_name: &str, ext: &str) -> Option<PathBuf> {
    file_dialog(owner, title, None, filter_name, ext)
}

fn file_dialog(owner: isize, title: &str, save_as: Option<&str>, filter_name: &str, ext: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};
    use windows::core::{HSTRING, PCWSTR};
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let result = (|| {
            let class = if save_as.is_some() { &FileSaveDialog } else { &FileOpenDialog };
            let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()? | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM;
            let opts = if save_as.is_some() { opts | FOS_OVERWRITEPROMPT } else { opts | FOS_FILEMUSTEXIST };
            dialog.SetOptions(opts).ok()?;
            let _ = dialog.SetTitle(&HSTRING::from(title));
            if let Some(name) = save_as {
                let _ = dialog.SetFileName(&HSTRING::from(name));
                let _ = dialog.SetDefaultExtension(&HSTRING::from(ext));
            }
            let label = HSTRING::from(format!("{filter_name} (*.{ext})"));
            let pattern = HSTRING::from(format!("*.{ext}"));
            let filters = [COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }];
            let _ = dialog.SetFileTypes(&filters);
            dialog.Show(Some(HWND(owner as *mut _))).ok()?;
            let item = dialog.GetResult().ok()?;
            let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let result = PathBuf::from(std::ffi::OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.0 as *const _));
            Some(result)
        })();
        CoUninitialize();
        result
    }
}

// ───────────────────────────── process stats ─────────────────────────────

#[derive(Serialize, Clone, Debug)]
pub struct Proc {
    pub name: String,
    pub pid: u32,
    /// Private memory in MB.
    pub mb: f64,
    /// CPU % (of one core) since the previous sample.
    pub cpu: f64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Stats {
    pub total: f64,
    pub app: f64,
    pub webview: f64,
    pub cpu: f64,
    pub processes: Vec<Proc>,
    pub uptime: u64,
}

static CPU_PREV: Mutex<Option<(Instant, HashMap<u32, u64>)>> = Mutex::new(None);

/// Memory and CPU for Treogram and every WebView2 process it started.
pub fn stats(started: Instant) -> Stats {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let me = std::process::id();
    let mut parent: Vec<(u32, u32, String)> = Vec::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    parent.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
    // Our process and all its descendants.
    let mut ours = vec![me];
    let mut i = 0;
    while i < ours.len() {
        let p = ours[i];
        for (pid, ppid, _) in &parent {
            if *ppid == p && !ours.contains(pid) && *pid != 0 {
                ours.push(*pid);
            }
        }
        i += 1;
    }

    let now = Instant::now();
    let mut prev = CPU_PREV.lock().unwrap();
    let (elapsed, old) = match prev.as_ref() {
        Some((t, m)) => (now.duration_since(*t).as_secs_f64(), m.clone()),
        None => (0.0, HashMap::new()),
    };
    let mut cpu_now = HashMap::new();
    let mut out = Stats { uptime: started.elapsed().as_secs(), ..Default::default() };
    for pid in ours {
        let name = parent.iter().find(|(p, _, _)| *p == pid).map(|(_, _, n)| n.clone()).unwrap_or_default();
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
            let mut pmc = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            let mb = if GetProcessMemoryInfo(h, &mut pmc as *mut _ as *mut PROCESS_MEMORY_COUNTERS, pmc.cb).is_ok() {
                pmc.PrivateUsage as f64 / 1_048_576.0
            } else {
                0.0
            };
            let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
            let mut cpu = 0.0;
            if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u).is_ok() {
                let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
                let total = t(k) + t(u); // 100 ns units
                cpu_now.insert(pid, total);
                if let Some(before) = old.get(&pid)
                    && elapsed > 0.2
                {
                    cpu = (total.saturating_sub(*before) as f64 / 1e7) / elapsed * 100.0;
                }
            }
            let _ = CloseHandle(h);
            let label = if pid == me {
                "Treogram".to_string()
            } else if name.eq_ignore_ascii_case("msedgewebview2.exe") {
                "WebView2".to_string()
            } else {
                name.trim_end_matches(".exe").to_string()
            };
            if pid == me {
                out.app += mb;
            } else {
                out.webview += mb;
            }
            out.total += mb;
            out.cpu += cpu;
            out.processes.push(Proc { name: label, pid, mb: (mb * 10.0).round() / 10.0, cpu: (cpu * 10.0).round() / 10.0 });
        }
    }
    *prev = Some((now, cpu_now));
    out.processes.sort_by(|a, b| b.mb.total_cmp(&a.mb));
    out.total = (out.total * 10.0).round() / 10.0;
    out.app = (out.app * 10.0).round() / 10.0;
    out.webview = (out.webview * 10.0).round() / 10.0;
    out.cpu = (out.cpu * 10.0).round() / 10.0;
    out
}

// ───────────────────────────── facts ─────────────────────────────

/// "Windows 11 23H2 (build 22631.5335)".
pub fn windows_label() -> String {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return "Windows".into();
    };
    let build: String = k.get_value("CurrentBuild").unwrap_or_default();
    let ubr: u32 = k.get_value("UBR").unwrap_or(0);
    let release: String = k.get_value("DisplayVersion").unwrap_or_default();
    let name = if build.parse::<u32>().unwrap_or(0) >= 22000 { "Windows 11" } else { "Windows 10" };
    format!("{name} {release} (build {build}.{ubr})").replace("  ", " ")
}

/// Total size of a file or folder (bytes), best effort.
pub fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 200_000 {
                return total;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// Minutes after local midnight.
pub fn local_minute() -> u32 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u32 * 60 + t.wMinute as u32
}

// ───────────────────────────── images ─────────────────────────────

/// Decode a PNG to RGBA8 (any colour type the png crate expands).
pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Rgb => data.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((w, h, rgba))
}

/// Box-filter resize of RGBA8 (good enough for icons).
pub fn resize_rgba(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let y0 = y * sh / dh;
        let y1 = ((y + 1) * sh / dh).max(y0 + 1);
        for x in 0..dw {
            let x0 = x * sw / dw;
            let x1 = ((x + 1) * sw / dw).max(x0 + 1);
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for yy in y0..y1.min(sh) {
                for xx in x0..x1.min(sw) {
                    let i = ((yy * sw + xx) * 4) as usize;
                    let a = src[i + 3] as u64;
                    // Premultiply so transparent pixels don't darken edges.
                    acc[0] += src[i] as u64 * a;
                    acc[1] += src[i + 1] as u64 * a;
                    acc[2] += src[i + 2] as u64 * a;
                    acc[3] += a;
                    n += 1;
                }
            }
            let o = ((y * dw + x) * 4) as usize;
            if acc[3] > 0 {
                out[o] = (acc[0] / acc[3]) as u8;
                out[o + 1] = (acc[1] / acc[3]) as u8;
                out[o + 2] = (acc[2] / acc[3]) as u8;
            }
            out[o + 3] = (acc[3] / n.max(1)) as u8;
        }
    }
    out
}

/// Encode RGBA8 as PNG.
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_luminance() {
        assert_eq!(parse_hex("#ff8000"), Some((255, 128, 0)));
        assert_eq!(parse_hex("ff8000"), None);
        assert!(is_light("#ffffff") && !is_light("#101012"));
    }

    #[test]
    fn png_roundtrip_and_resize() {
        let rgba: Vec<u8> = (0..16 * 16).flat_map(|i| [i as u8, 0, 255, 255]).collect();
        let png = encode_png(16, 16, &rgba).unwrap();
        let (w, h, back) = decode_png(&png).unwrap();
        assert_eq!((w, h), (16, 16));
        assert_eq!(back, rgba);
        let small = resize_rgba(&back, 16, 16, 4, 4);
        assert_eq!(small.len(), 4 * 4 * 4);
        assert!(small.chunks(4).all(|p| p[2] == 255 && p[3] == 255));
    }

    #[test]
    fn stats_include_this_process() {
        let s = stats(Instant::now());
        assert!(s.processes.iter().any(|p| p.pid == std::process::id()));
        assert!(s.total > 0.0);
    }
}
