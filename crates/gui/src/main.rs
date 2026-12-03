#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui;

/// The window icon: the accent colour in a rounded square with a light ring, drawn here so the
/// executable needs no image file.
fn app_icon() -> egui::IconData {
    const N: u32 = 64;
    let (ar, ag, ab) = (0x4C_u8, 0xC2_u8, 0xFF_u8);
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 - c, y as f32 - c);
            // Rounded square: corner radius 14 of 64.
            let r = 14.0;
            let qx = (fx.abs() - (c - r)).max(0.0);
            let qy = (fy.abs() - (c - r)).max(0.0);
            let inside = (qx * qx + qy * qy).sqrt() <= r;
            let d = (fx * fx + fy * fy).sqrt();
            let ring = (13.0..=19.0).contains(&d);
            let px = if !inside {
                [0, 0, 0, 0]
            } else if ring {
                [0xF3, 0xF3, 0xF3, 0xFF]
            } else {
                [ar, ag, ab, 0xFF]
            };
            rgba.extend_from_slice(&px);
        }
    }
    egui::IconData {
        rgba,
        width: N,
        height: N,
    }
}

/// The version of the window (the workspace version).
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `--version` / `-V` and `--help` / `-h`, printed to standard output. The window is a GUI
/// program without a console of its own (and the workspace forbids `unsafe`, so it does not
/// attach one): the answer shows when the output is piped or redirected, as by PowerShell's
/// `browserutil-gui --version | Write-Output` or `cmd /c "browserutil-gui --version | more"`.
fn answer_flags() -> bool {
    let text = match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => format!("browserutil-gui {VERSION}"),
        Some("--help" | "-h") => format!(
            "browserutil-gui {VERSION}: the window of browserutil.\n\n\
             Usage: browserutil-gui [--version | --help]\n\n\
             Without an option it opens the window. The command line is browserutil.exe."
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
            .with_title(browserutil_gui::app::window_title(
                browserutil_gui::i18n::Lang::Cs,
            ))
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "browserutil",
        options,
        Box::new(|_cc| Ok(Box::new(browserutil_gui::app::App::new(cat)))),
    )
}
