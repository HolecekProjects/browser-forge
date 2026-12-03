//! Gives browser-forge-launcher.exe the icon of the app (the same `.ico` as the window,
//! `crates/gui/assets/browser-forge.ico`) and its version details. Windows only.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../gui/assets/browser-forge.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../gui/assets/browser-forge.ico")
        .set("ProductName", "Browser Forge")
        .set("FileDescription", "Browser Forge - start and update")
        .set("CompanyName", "Browser Forge")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Kryštof Holeček. MIT License.",
        )
        .set("OriginalFilename", "browser-forge-launcher.exe")
        .set("InternalName", "browser-forge-launcher");
    if let Err(e) = res.compile() {
        println!("cargo:warning=no resources in browser-forge-launcher.exe: {e}");
    }
}
