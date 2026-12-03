//! Puts the version, product name and copyright into the properties of browser-forge-gui.exe
//! (Explorer: Properties -> Details), and the icon that Explorer, the Start menu and the taskbar
//! show for it (`assets/browser-forge.ico`, drawn by `tools/make-icon.py`; the window icon is read
//! from the same file). Only when building for Windows; other targets skip it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/browser-forge.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/browser-forge.ico")
        .set("ProductName", "Browser Forge")
        .set("FileDescription", "Browser Forge - browser settings")
        .set("CompanyName", "Browser Forge")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Kryštof Holeček. MIT License.",
        )
        .set("OriginalFilename", "browser-forge-gui.exe")
        .set("InternalName", "browser-forge-gui");
    if let Err(e) = res.compile() {
        // A missing resource compiler must not stop the build; the exe then has no details.
        println!("cargo:warning=no version resource in browser-forge-gui.exe: {e}");
    }
}
