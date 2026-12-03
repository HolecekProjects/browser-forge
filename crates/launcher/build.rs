//! Gives browserutil-launcher.exe the icon of the app (the same `.ico` as the window,
//! `crates/gui/assets/browserutil.ico`) and its version details. Windows only.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../gui/assets/browserutil.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../gui/assets/browserutil.ico")
        .set("ProductName", "browserutil")
        .set("FileDescription", "browserutil - start and update")
        .set("CompanyName", "browserutil")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Kryštof Holeček. MIT License.",
        )
        .set("OriginalFilename", "browserutil-launcher.exe")
        .set("InternalName", "browserutil-launcher");
    if let Err(e) = res.compile() {
        println!("cargo:warning=no resources in browserutil-launcher.exe: {e}");
    }
}
