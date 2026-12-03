//! Renders the window from fixed sample data (no detection, nothing read from the machine) for
//! the screenshots in `docs/screenshots/`. A developer tool, not part of the app:
//!
//!     cargo run -p browser-forge-gui --example screenshot -- docs/screenshots/main-dark.png en dark
//!
//! Arguments: output file, `en` or `cs`, `dark` or `light`, then optional words: a view
//! (`preview`, `ask`, `revert`, `history`, `check`), `small` for the smallest window, `tall`
//! for a taller window at 90 % zoom that shows all eleven browsers, and
//! `search=<text>` to fill the search box (`search=ai.` opens the AI features).
//!
//! With `hold` it saves the picture of the window's content but stays open, so that the title
//! bar can be captured from outside (`tools/verify/winshot.ps1`) and put on top of it: a capture
//! from outside sees the title bar but not the content, which the GPU draws.
//!
//! The sample machine has the eleven verified browsers with the versions of the verification
//! run. Brave (selected) and Edge have features applied (state.json). The browser logos come from
//! `examples/icons/` (see `examples/icons/README.md`), never from the machine.

use browser_forge_gui::app::App;
use browser_forge_gui::i18n::Lang;
use browser_forge_gui::vm::{self, BrowserRow};
use eframe::egui;

const BRAVE_KEY: &str = r"HKLM\SOFTWARE\Policies\BraveSoftware\Brave";

/// The sample browsers: id, name, version, machine-wide, running, settings applied.
const BROWSERS: &[(&str, &str, &str, bool, bool, usize)] = &[
    ("chrome", "Google Chrome", "158.0.8127.37", true, true, 0),
    ("edge", "Microsoft Edge", "158.0.4370.45", true, true, 8),
    ("brave", "Brave", "158.1.100.62", false, false, 7),
    ("chromium", "Chromium", "158.0.8127.37", false, false, 0),
    ("vivaldi", "Vivaldi", "8.3.4191.47", true, false, 0),
    (
        "firefox",
        "Firefox (Release, Beta)",
        "161.0.1",
        true,
        true,
        0,
    ),
    (
        "firefox-dev",
        "Firefox Developer Edition",
        "162.0",
        true,
        false,
        0,
    ),
    ("librewolf", "LibreWolf", "160.0.1", true, false, 0),
    ("waterfox", "Waterfox", "153.7.0", true, false, 0),
    ("zen", "Zen Browser", "1.24.3b", true, false, 0),
    ("floorp", "Floorp", "12.21.2", true, false, 0),
];

/// Settings Browser Forge wrote: browser, feature, registry value, value written, applied.
const RECORDS: &[(&str, &str, &str, u32, bool)] = &[
    ("brave", "ai.assistant", "BraveAIChatEnabled", 0, true),
    ("brave", "promo.rewards", "BraveRewardsDisabled", 1, true),
    ("brave", "ui.brave-wallet", "BraveWalletDisabled", 1, true),
    ("brave", "ui.brave-vpn", "BraveVPNDisabled", 1, true),
    (
        "brave",
        "telemetry.usage-stats",
        "MetricsReportingEnabled",
        0,
        true,
    ),
    ("brave", "telemetry.usage-stats", "BraveP3AEnabled", 0, true),
    (
        "brave",
        "telemetry.usage-stats",
        "BraveStatsPingEnabled",
        0,
        true,
    ),
    ("brave", "ai.devtools", "DevToolsGenAiSettings", 2, false),
    ("edge", "ai.assistant", "CopilotPageContext", 0, true),
    (
        "edge",
        "ai.assistant",
        "Microsoft365CopilotChatIconEnabled",
        0,
        true,
    ),
    (
        "edge",
        "ai.assistant",
        "ShareBrowsingHistoryWithCopilotSearchAllowed",
        0,
        true,
    ),
    (
        "edge",
        "ai.assistant",
        "CopilotCoworkToolActionsEnabled",
        0,
        true,
    ),
    (
        "edge",
        "ai.assistant",
        "M365LinksAutoOpenCopilotEnabled",
        0,
        true,
    ),
    (
        "edge",
        "ai.address-bar",
        "CopilotAddressBarSuggestionsEnabled",
        0,
        true,
    ),
    (
        "edge",
        "ai.address-bar",
        "CopilotNewTabPageEnabled",
        0,
        true,
    ),
    (
        "edge",
        "ai.address-bar",
        "NewTabPageBingChatEnabled",
        0,
        true,
    ),
];

fn rows() -> Vec<BrowserRow> {
    BROWSERS
        .iter()
        .map(
            |&(id, name, version, machine, running, applied)| BrowserRow {
                id: id.into(),
                name: name.into(),
                version: Some(version.into()),
                install_dir: String::new(),
                scope: if machine { "machine-wide" } else { "per-user" },
                running,
                applied,
                verified: true,
            },
        )
        .collect()
}

fn state() -> state::State {
    let records = RECORDS
        .iter()
        .enumerate()
        .map(
            |(i, &(browser, feature, name, value, applied))| state::Record {
                // Applied on 2 December, the reverted one a day before.
                time: if applied {
                    format!("2026-12-02T18:02:{:02}Z", 10 + i)
                } else {
                    "2026-12-01T10:15:40Z".into()
                },
                tool_version: env!("CARGO_PKG_VERSION").into(),
                browser: browser.into(),
                hive: "HKLM".into(),
                key: if browser == "edge" {
                    r"SOFTWARE\Policies\Microsoft\Edge".into()
                } else {
                    r"SOFTWARE\Policies\BraveSoftware\Brave".into()
                },
                name: name.into(),
                features: vec![feature.into()],
                before: None,
                after: state::StoredValue::Dword(value),
                created_keys: Vec::new(),
                status: if applied {
                    state::Status::Applied
                } else {
                    state::Status::Reverted
                },
                reverted_at: (!applied).then(|| "2026-12-01T10:20:02Z".into()),
                backup: None,
                process: None,
            },
        )
        .collect();
    state::State {
        version: 2,
        records,
    }
}

/// The plan for Brave: two AI features switched on, the applied ones unchanged.
fn plan() -> vm::PlanView {
    let line = |name: &str, old: &str, new: &str, action, feature: &str| vm::DiffLine {
        place: BRAVE_KEY.into(),
        name: name.into(),
        old: old.into(),
        new: new.into(),
        action,
        features: feature.into(),
    };
    let add = planner::Action::Add;
    let same = planner::Action::Unchanged;
    vm::PlanView {
        browser: "brave".into(),
        name: "Brave".into(),
        requires_admin: true,
        writes: vec![
            line("DevToolsGenAiSettings", "(absent)", "2", add, "ai.devtools"),
            line(
                "GenAILocalFoundationalModelSettings",
                "(absent)",
                "1",
                add,
                "ai.on-device-model",
            ),
            line(
                "BuiltInAIAPIsEnabled",
                "(absent)",
                "false",
                add,
                "ai.on-device-model",
            ),
        ],
        other: RECORDS
            .iter()
            .filter(|r| r.0 == "brave" && r.4)
            .map(|&(_, feature, name, value, _)| {
                let v = value.to_string();
                line(name, &v, &v, same, feature)
            })
            .collect(),
        warnings: Vec::new(),
        reverts: Vec::new(),
    }
}

fn check_rows() -> Vec<vm::CheckRow> {
    RECORDS
        .iter()
        .filter(|r| r.0 == "brave" && r.4)
        .map(|&(browser, feature, name, value, _)| {
            // After a Brave update the VPN button came back: the policy value was reset.
            let changed = name == "BraveVPNDisabled";
            vm::CheckRow {
                browser: browser.into(),
                what: format!("{BRAVE_KEY}/{name}"),
                status: if changed { "CHANGED" } else { "ok" },
                expected: value.to_string(),
                found: if changed {
                    "0".into()
                } else {
                    value.to_string()
                },
                features: feature.into(),
            }
        })
        .collect()
}

/// The feature list as the window computes it for Brave: each feature planned against a sample
/// Brave install (a fake system, nothing read from the machine), so a feature Brave has no
/// setting for shows as unavailable with its reason.
fn brave_features(cat: &catalog::Catalog) -> Vec<vm::CategoryRows> {
    let app = r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\Application";
    let data = r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\User Data";
    let sys = detect::testing::FakeSystem::windows()
        .file(&format!(r"{app}\brave.exe"), "")
        .file(
            &format!(r"{data}\Local State"),
            r#"{"profile":{"last_used":"Default","info_cache":{"Default":{"name":"Person 1"}}}}"#,
        )
        .file(&format!(r"{data}\Default\Preferences"), "{}");
    let plans: Vec<_> = vm::availability_requests(cat, "brave")
        .iter()
        .filter_map(|r| engine::compute_plan(cat, &sys, r).ok())
        .collect();
    let mine: Vec<_> = plans
        .iter()
        .flat_map(|p| p.browsers.iter())
        .filter(|p| p.browser == "brave")
        .collect();
    vm::feature_rows_with(cat, &mine, &vm::shortcut_features(cat, "brave"))
}

/// The window icon, from `assets/browser-forge.ico` (the picture of the app's own icon).
fn app_icon() -> egui::IconData {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("browser-forge.ico");
    let img = image::open(path).expect("app icon").to_rgba8();
    egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}

/// A logo from `examples/icons/`.
fn logo(id: &str) -> Option<egui::ColorImage> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("icons")
        .join(format!("{id}.png"));
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

struct Shot {
    app: App,
    out: String,
    /// Stay open after saving (`hold`).
    hold: bool,
    frames: u32,
}

impl eframe::App for Shot {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.draw(ui);
        self.frames += 1;
        if self.frames == 15 {
            let out = self.out.clone();
            let hold = self.hold;
            let ctx = ui.ctx().clone();
            ui.ctx().request_screenshot(move |img| {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                image::save_buffer(&out, &rgba, w as u32, h as u32, image::ColorType::Rgba8)
                    .expect("save the screenshot");
                if !hold {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        }
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |w: &str| args.iter().any(|a| a == w);
    let out = args.first().cloned().unwrap_or_else(|| "main.png".into());
    let lang = if args.get(1).map(String::as_str) == Some("cs") {
        Lang::Cs
    } else {
        Lang::En
    };
    let dark = args.get(2).map(String::as_str) != Some("light");
    let cat = catalog::Catalog::embedded().expect("catalog");
    let features = brave_features(&cat);
    let applied: Vec<&str> = RECORDS
        .iter()
        .filter(|r| r.0 == "brave" && r.4)
        .map(|r| r.1)
        .collect();
    let mut checked = applied.clone();
    checked.extend(["ai.devtools", "ai.on-device-model"]);
    checked.dedup();
    let mut app = App::with_data(cat, rows(), Some("brave".into()), features, &checked);
    app.with_state(&state());
    if has("check") {
        app.show_check(check_rows());
    }
    if has("preview") || has("ask") {
        let view = plan();
        if has("ask") {
            app.show_apply_ask(&view);
        }
        app.show_preview(vec![view]);
    }
    for tab in ["revert", "history"] {
        if has(tab) {
            app.open_tab(tab);
        }
    }
    app.set_lang(lang);
    if let Some(q) = args.iter().find_map(|a| a.strip_prefix("search=")) {
        app.set_search(q);
    }
    app.set_profile_path("browser-forge.yaml");
    // `small` renders the smallest window size the app allows.
    let tall = has("tall");
    let size = if has("small") {
        [880.0, 560.0]
    } else if tall {
        [1180.0, 1300.0]
    } else {
        [1180.0, 760.0]
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_title(browser_forge_gui::app::window_title(lang))
            .with_icon(app_icon()),
        ..Default::default()
    };
    let hold = has("hold");
    eframe::run_native(
        "browser-forge-screenshot",
        options,
        Box::new(move |cc| {
            app.set_dark(&cc.egui_ctx, dark);
            if tall {
                cc.egui_ctx.set_zoom_factor(0.9);
            }
            for &(id, ..) in BROWSERS {
                if let Some(image) = logo(id) {
                    app.set_icon(&cc.egui_ctx, id, image);
                }
            }
            Ok(Box::new(Shot {
                app,
                out,
                hold,
                frames: 0,
            }))
        }),
    )
}
