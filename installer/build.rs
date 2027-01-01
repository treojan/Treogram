//! Build step for Treogram-Setup.exe: give it Treogram's icon, and make sure the app
//! it carries inside has been built (it is embedded with include_bytes!).

#[allow(dead_code)]
#[path = "../src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=../src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
    let app = root.join(target).join("dist/treogram.exe");
    println!("cargo:rustc-env=TREOGRAM_APP_EXE={}", app.display());
    println!("cargo:rerun-if-changed={}", app.display());
    if !app.exists() {
        panic!(
            "\n\nBuild the app before the installer:\n    cargo build --profile dist -p treogram\n\
             (or just run build-installer.ps1, which does both)\n"
        );
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("setup.ico");
    std::fs::write(&out, icon::ico_bytes().expect("draw icon")).expect("write icon");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(out.to_str().expect("utf-8 path"));
    res.set("ProductName", "Treogram");
    res.set("FileDescription", "Treogram Setup");
    res.set("CompanyName", "Treogram");
    res.set("LegalCopyright", "Treogram");
    if let Err(e) = res.compile() {
        println!("cargo:warning=could not embed the setup icon: {e}");
    }
}
