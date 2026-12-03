//! Puts the version, product name and copyright into the properties of browserutil-gui.exe
//! (Explorer: Properties -> Details), and the icon that Explorer, the Start menu and the taskbar
//! show for it (`assets/browserutil.ico`, drawn by `tools/make-icon.py`; the window icon is read
//! from the same file). Only when building for Windows; other targets skip it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/browserutil.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/browserutil.ico")
        .set("ProductName", "browserutil")
        .set("FileDescription", "browserutil - browser settings")
        .set("CompanyName", "browserutil")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Kryštof Holeček. MIT License.",
        )
        .set("OriginalFilename", "browserutil-gui.exe")
        .set("InternalName", "browserutil-gui");
    if let Err(e) = res.compile() {
        // A missing resource compiler must not stop the build; the exe then has no details.
        println!("cargo:warning=no version resource in browserutil-gui.exe: {e}");
    }
}
