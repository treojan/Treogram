//! Build step: draw Treogram's icon into an .ico and embed it in the .exe, so Windows
//! shows it on the taskbar, in Explorer and when pinned (instead of the default icon).

#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("treogram.ico");
    let ico = icon::ico_bytes().expect("draw icon");
    std::fs::write(&out, ico).expect("write icon");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(out.to_str().expect("utf-8 path"));
    res.set("ProductName", "Treogram");
    res.set("FileDescription", "Treogram");
    if let Err(e) = res.compile() {
        // Still build without the embedded icon (the window icon is set at runtime too).
        println!("cargo:warning=could not embed the app icon: {e}");
    }
}
