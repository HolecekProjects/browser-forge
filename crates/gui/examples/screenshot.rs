//! Renders the window from fixed rows (no detection, nothing read from the machine) and saves a
//! PNG, for `docs/screenshots/`. A developer tool, not part of the app:
//!
//!     cargo run -p browserutil-gui --example screenshot -- docs/screenshots/main-dark.png en dark
//!
//! Arguments: output file, `en` or `cs`, `dark` or `light`, then an optional view (`preview`,
//! `ask`, `revert`, `history`, `check`) and `small` for the smallest window size.
//! Brave has two features applied (state.json), so their switches are on with an "applied"
//! chip; two more are switched on and not applied yet (what Apply would write).

use browserutil_gui::app::App;
use browserutil_gui::i18n::Lang;
use browserutil_gui::vm::{self, Availability, BrowserRow};
use eframe::egui;

fn row(
    id: &str,
    name: &str,
    version: &str,
    dir: &str,
    running: bool,
    applied: usize,
) -> BrowserRow {
    BrowserRow {
        id: id.into(),
        name: name.into(),
        version: Some(version.into()),
        install_dir: dir.into(),
        scope: "machine-wide",
        running,
        applied,
        verified: true,
    }
}

struct Shot {
    app: App,
    out: String,
    frames: u32,
}

impl eframe::App for Shot {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.draw(ui);
        self.frames += 1;
        if self.frames == 15 {
            let out = self.out.clone();
            let ctx = ui.ctx().clone();
            ui.ctx().request_screenshot(move |img| {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                image::save_buffer(&out, &rgba, w as u32, h as u32, image::ColorType::Rgba8)
                    .expect("save the screenshot");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "main.png".into());
    let lang = if args.get(1).map(String::as_str) == Some("en") {
        Lang::En
    } else {
        Lang::Cs
    };
    let dark = args.get(2).map(String::as_str) != Some("light");
    let cat = catalog::Catalog::embedded().expect("catalog");
    let mut features = vm::feature_rows(&cat, &[]);
    for f in features.iter_mut().flat_map(|c| c.features.iter_mut()) {
        if f.id.starts_with("ai.edge") || f.id.starts_with("ai.firefox") {
            f.availability = Availability::Unavailable("the browser has no such setting".into());
        }
    }
    let browsers = vec![
        row(
            "edge",
            "Microsoft Edge",
            "158.0.4370.45",
            r"C:\Program Files (x86)\Microsoft\Edge\Application",
            true,
            0,
        ),
        row(
            "brave",
            "Brave",
            "158.1.100.59",
            r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\Application",
            false,
            2,
        ),
        row(
            "firefox",
            "Firefox (Release, Beta)",
            "161.0",
            r"C:\Program Files\Mozilla Firefox",
            false,
            0,
        ),
    ];
    let mut app = App::with_data(
        cat,
        browsers,
        Some("brave".into()),
        features,
        &[
            "ai.assistant",
            "promo.rewards",
            "ai.devtools",
            "look.vertical-tabs",
        ],
    );
    // What browserutil wrote before (state.json): two features applied, one reverted.
    let rec = |browser: &str, feature: &str, name: &str, time: &str, status| state::Record {
        time: time.into(),
        tool_version: env!("CARGO_PKG_VERSION").into(),
        browser: browser.into(),
        hive: "HKLM".into(),
        key: r"SOFTWARE\Policies\BraveSoftware\Brave".into(),
        name: name.into(),
        features: vec![feature.into()],
        before: None,
        after: state::StoredValue::Dword(0),
        created_keys: Vec::new(),
        status,
        reverted_at: None,
        backup: None,
        process: None,
    };
    app.with_state(&state::State {
        version: 2,
        records: vec![
            rec(
                "brave",
                "ai.assistant",
                "BraveAIChatEnabled",
                "2026-12-02T18:02:11Z",
                state::Status::Applied,
            ),
            rec(
                "brave",
                "promo.rewards",
                "BraveRewardsDisabled",
                "2026-12-02T18:02:11Z",
                state::Status::Applied,
            ),
            rec(
                "brave",
                "ai.devtools",
                "DevToolsGenAiSettings",
                "2026-12-01T10:15:40Z",
                state::Status::Reverted,
            ),
        ],
    });
    let mode = args.get(3).map(String::as_str).unwrap_or("");
    if mode == "check" {
        let check =
            |status, what: String, expected: &str, found: &str, feature: &str| vm::CheckRow {
                browser: "brave".into(),
                what,
                status,
                expected: expected.into(),
                found: found.into(),
                features: feature.into(),
            };
        let key = r"HKLM\SOFTWARE\Policies\BraveSoftware\Brave";
        app.show_check(vec![
            check(
                "ok",
                format!("{key}/BraveAIChatEnabled"),
                "0",
                "0",
                "ai.assistant",
            ),
            check(
                "ok",
                format!("{key}/BraveRewardsDisabled"),
                "1",
                "1",
                "promo.rewards",
            ),
            check(
                "CHANGED",
                format!("{key}/BraveVPNDisabled"),
                "1",
                "0",
                "promo.vpn",
            ),
        ]);
    }
    if mode == "preview" || mode == "ask" {
        let line =
            |place: &str, name: &str, old: &str, new: &str, action, feature: &str| vm::DiffLine {
                place: place.into(),
                name: name.into(),
                old: old.into(),
                new: new.into(),
                action,
                features: feature.into(),
            };
        let key = r"HKLM\SOFTWARE\Policies\BraveSoftware\Brave";
        let prefs = r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\User Data\Default\Preferences";
        let view = vm::PlanView {
            browser: "brave".into(),
            name: "Brave".into(),
            requires_admin: true,
            writes: vec![
                line(
                    key,
                    "DevToolsGenAiSettings",
                    "(absent)",
                    "2",
                    planner::Action::Add,
                    "ai.devtools",
                ),
                line(
                    prefs,
                    "brave.tabs.vertical_tabs_enabled",
                    "(absent)",
                    "true",
                    planner::Action::Add,
                    "look.vertical-tabs",
                ),
            ],
            other: vec![
                line(
                    key,
                    "BraveAIChatEnabled",
                    "false",
                    "false",
                    planner::Action::Unchanged,
                    "ai.assistant",
                ),
                line(
                    key,
                    "BraveRewardsDisabled",
                    "true",
                    "true",
                    planner::Action::Unchanged,
                    "promo.rewards",
                ),
            ],
            warnings: Vec::new(),
            reverts: Vec::new(),
        };
        if mode == "ask" {
            app.show_apply_ask(&view);
        }
        app.show_preview(vec![view]);
    }
    if let Some(tab @ ("revert" | "history")) = args.get(3).map(String::as_str) {
        app.open_tab(tab);
    }
    app.set_lang(lang);
    // `search=<text>` fills the search box (e.g. `search=ai.` opens the AI features).
    if let Some(q) = args.iter().find_map(|a| a.strip_prefix("search=")) {
        app.set_search(q);
    }
    app.set_profile_path(r"C:\Users\tester\Documents\browserutil.yaml");
    // `small` renders the smallest window size the app allows.
    let size = if args.iter().any(|a| a == "small") {
        [880.0, 560.0]
    } else {
        [1180.0, 760.0]
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(size),
        ..Default::default()
    };
    eframe::run_native(
        "browserutil-screenshot",
        options,
        Box::new(move |cc| {
            app.set_dark(&cc.egui_ctx, dark);
            // Real icons where the browser is installed machine-wide (no user paths).
            for (id, exe) in [
                (
                    "edge",
                    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                ),
                ("firefox", r"C:\Program Files\Mozilla Firefox\firefox.exe"),
                (
                    "brave",
                    r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
                ),
            ] {
                app.load_icon(&cc.egui_ctx, id, std::path::Path::new(exe));
            }
            Ok(Box::new(Shot {
                app,
                out,
                frames: 0,
            }))
        }),
    )
}
