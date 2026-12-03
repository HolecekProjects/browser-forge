#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui;

/// The window icon: the same picture as the executable's icon (`assets/browser-forge.ico`, drawn
/// by `tools/make-icon.py`), built into the program. If the image cannot be read, the window
/// gets the default icon.
fn app_icon() -> egui::IconData {
    const ICO: &[u8] = include_bytes!("../assets/browser-forge.ico");
    match image::load_from_memory_with_format(ICO, image::ImageFormat::Ico) {
        Ok(img) => {
            let img = img.to_rgba8();
            egui::IconData {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// The version of the window (the workspace version).
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `--version` / `-V` and `--help` / `-h`, printed to standard output. The window is a GUI
/// program without a console of its own (and the workspace forbids `unsafe`, so it does not
/// attach one): the answer shows when the output is piped or redirected, as by PowerShell's
/// `browser-forge-gui --version | Write-Output` or `cmd /c "browser-forge-gui --version | more"`.
fn answer_flags() -> bool {
    let text = match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => format!("browser-forge-gui {VERSION}"),
        Some("--help" | "-h") => format!(
            "browser-forge-gui {VERSION}: the window of Browser Forge.\n\n\
             Usage: browser-forge-gui [--version | --help]\n\n\
             Without an option it opens the window. The command line is browser-forge.exe."
        ),
        _ => return false,
    };
    println!("{text}");
    true
}

fn main() -> eframe::Result {
    if answer_flags() {
        return Ok(());
    }
    let cat = match catalog::Catalog::embedded() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: the built-in catalog is broken: {e}");
            std::process::exit(1);
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([880.0, 560.0])
            .with_title(browser_forge_gui::app::window_title(
                browser_forge_gui::i18n::Lang::Cs,
            ))
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Browser Forge",
        options,
        Box::new(|_cc| Ok(Box::new(browser_forge_gui::app::App::new(cat)))),
    )
}
