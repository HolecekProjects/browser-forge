//! View-model: detected browsers and a plan from `engine` become the rows the window shows.

use browser_forge_gui::vm::{self, Availability};
use catalog::Catalog;
use detect::testing::FakeSystem;
use state::{Record, State, Status, StoredValue};

const BRAVE: &str = r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\Application";
const CHROMIUM: &str = r"C:\Users\tester\AppData\Local\Chromium\Application";

fn cat() -> Catalog {
    Catalog::embedded().unwrap()
}

fn record(browser: &str, status: Status) -> Record {
    Record {
        time: "2026-11-29T12:00:00Z".into(),
        tool_version: "test".into(),
        browser: browser.into(),
        hive: "HKLM".into(),
        key: r"SOFTWARE\Policies\BraveSoftware\Brave".into(),
        name: "X".into(),
        features: vec!["f".into()],
        before: None,
        after: StoredValue::Dword(1),
        created_keys: Vec::new(),
        status,
        reverted_at: None,
        backup: None,
        process: None,
    }
}

#[test]
fn a_browser_row_shows_running_state_and_what_is_applied() {
    let cat = cat();
    let sys = FakeSystem::windows().file(&format!(r"{BRAVE}\brave.exe"), "");
    let installed = detect::detect_browsers(&cat, &sys);
    let st = State {
        version: 1,
        records: vec![
            record("brave", Status::Applied),
            record("brave", Status::Reverted),
            record("edge", Status::Applied),
        ],
    };
    let rows = vm::browser_rows(&cat, &installed, &st, &|exe| exe.ends_with("brave.exe"));
    assert_eq!(rows.len(), 1, "{rows:?}");
    let b = &rows[0];
    assert_eq!((b.id.as_str(), b.scope), ("brave", "per-user"));
    assert!(b.running, "brave.exe runs");
    assert_eq!(b.applied, 1, "only Brave's applied record counts");
    assert!(b.verified, "Brave is verified in the catalog");
    // Joined with `/` when the tests run on Linux; the end of the path is what matters here.
    assert!(
        b.install_dir.ends_with("Brave-Browser\\Application"),
        "{}",
        b.install_dir
    );
}

#[test]
fn features_the_browser_cannot_take_are_unavailable_with_a_reason() {
    let cat = cat();
    let sys = FakeSystem::windows().file(&format!(r"{CHROMIUM}\chrome.exe"), "");
    let plans: Vec<_> = vm::availability_requests(&cat, "chromium")
        .iter()
        .map(|r| engine::compute_plan(&cat, &sys, r).unwrap())
        .collect();
    assert!(plans.len() >= 2, "conflicting features are planned apart");
    let mine: Vec<_> = plans.iter().flat_map(|p| p.browsers.iter()).collect();
    let rows = vm::feature_rows(&cat, &mine);
    let find = |id: &str| {
        rows.iter()
            .flat_map(|c| &c.features)
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("{id} missing"))
            .clone()
    };
    assert_eq!(
        find("ai.devtools").availability,
        Availability::Available,
        "a Chromium policy"
    );
    match find("look.firefox-newtab-widgets").availability {
        Availability::Unavailable(why) => assert!(!why.is_empty()),
        other => panic!("a Firefox-only feature is available for Chromium: {other:?}"),
    }
}

#[test]
fn without_a_plan_every_catalog_feature_is_listed_by_category() {
    let cat = cat();
    let rows = vm::feature_rows(&cat, &[]);
    assert_eq!(rows.len(), cat.categories.len());
    let listed: usize = rows.iter().map(|c| c.features.len()).sum();
    assert_eq!(listed, cat.features().count());
    assert!(rows
        .iter()
        .flat_map(|c| &c.features)
        .all(|f| f.availability == Availability::Available));
}

// ------------------------------------------------------------------ plan preview (stage B)

const CHROMIUM_DATA: &str = r"C:\Users\tester\AppData\Local\Chromium\User Data";

/// Chromium installed per user, with a default profile and a policy of someone else.
fn chromium_with_profile(running: bool) -> FakeSystem {
    let sys = FakeSystem::windows()
        .file(&format!(r"{CHROMIUM}\chrome.exe"), "")
        .file(
            &format!(r"{CHROMIUM_DATA}\Local State"),
            r#"{"profile":{"last_used":"Default","info_cache":{"Default":{"name":"Person 1"}}}}"#,
        )
        .file(&format!(r"{CHROMIUM_DATA}\Default\Preferences"), "{}")
        .reg_dword(
            detect::Hive::LocalMachine,
            r"SOFTWARE\Policies\Chromium",
            "DevToolsGenAiSettings",
            0,
        );
    if running {
        sys.running("chrome.exe")
    } else {
        sys
    }
}

fn views(sys: &FakeSystem, checked: &[&str]) -> Vec<vm::PlanView> {
    let cat = cat();
    let checked: Vec<String> = checked.iter().map(|s| (*s).to_owned()).collect();
    let req = vm::selection_request("chromium", &checked);
    let plan = engine::compute_plan(&cat, sys, &req).unwrap();
    let shortcuts = engine::compute_shortcuts(&cat, sys, &req, &plan).unwrap();
    vm::plan_views(&cat, &plan, &shortcuts, &|exe| {
        detect::System::is_process_running(sys, exe)
    })
}

#[test]
fn the_selection_is_the_same_request_as_the_command_line() {
    let req = vm::selection_request("edge", &["ai.devtools".into(), "look.vertical-tabs".into()]);
    assert_eq!(req.preset, "none");
    assert_eq!(req.browsers, ["edge"]);
    assert_eq!(req.enable, ["ai.devtools", "look.vertical-tabs"]);
    assert!(req.disable.is_empty() && req.addons.is_empty());
}

#[test]
fn the_preview_shows_where_what_and_from_what_to_what() {
    let v = views(&chromium_with_profile(false), &["ai.devtools"]);
    assert_eq!(v.len(), 1);
    let line = v[0]
        .writes
        .iter()
        .chain(&v[0].other)
        .find(|l| l.name == "DevToolsGenAiSettings")
        .unwrap_or_else(|| panic!("{v:?}"));
    assert!(
        line.place.ends_with(r"SOFTWARE\Policies\Chromium"),
        "{}",
        line.place
    );
    assert!(line.place.starts_with("HKLM"), "{}", line.place);
    assert_eq!(line.old, "0", "the value someone else set");
    assert_eq!(line.features, "ai.devtools");
    assert!(v[0].requires_admin, "HKLM needs an administrator");
}

#[test]
fn a_running_browser_is_a_warning_when_its_profile_would_change() {
    let closed = views(&chromium_with_profile(false), &["look.vertical-tabs"]);
    let profile_line = closed[0]
        .writes
        .iter()
        .find(|l| l.place.ends_with("Preferences"))
        .unwrap_or_else(|| panic!("vertical tabs write Preferences: {closed:?}"));
    assert!(
        profile_line.name.contains("vertical_tabs"),
        "{profile_line:?}"
    );
    assert!(
        !closed[0].warnings.iter().any(|w| w.contains("is running")),
        "{:?}",
        closed[0].warnings
    );

    let running = views(&chromium_with_profile(true), &["look.vertical-tabs"]);
    assert!(
        running[0]
            .warnings
            .iter()
            .any(|w| w.contains("is running") && w.contains("chrome.exe")),
        "{:?}",
        running[0].warnings
    );
}

// ------------------------------------------------------- applied, history, check (stage C)

fn rec(browser: &str, features: &[&str], status: Status, time: &str) -> Record {
    let mut r = record(browser, status);
    r.features = features.iter().map(|s| (*s).to_owned()).collect();
    r.time = time.into();
    r
}

#[test]
fn the_revert_panel_groups_applied_settings_by_browser_and_feature() {
    let st = State {
        version: 1,
        records: vec![
            rec("edge", &["ai.copilot"], Status::Applied, "t1"),
            rec("edge", &["ai.copilot"], Status::Applied, "t1"),
            rec("edge", &["look.newtab"], Status::Reverted, "t2"),
            rec("brave", &["ai.leo", "ai.devtools"], Status::Applied, "t3"),
        ],
    };
    let a = vm::applied(&st);
    assert_eq!(a.len(), 2);
    assert_eq!(a[0].browser, "edge");
    assert_eq!(a[0].features, [("ai.copilot".to_owned(), 2)]);
    assert_eq!(a[1].browser, "brave");
    assert_eq!(
        a[1].features.len(),
        2,
        "a shared record counts for both features"
    );
}

#[test]
fn the_history_is_latest_first_with_its_status() {
    let st = State {
        version: 1,
        records: vec![
            rec("edge", &["a"], Status::Reverted, "2026-11-01T00:00:00Z"),
            rec("edge", &["b"], Status::Applied, "2026-11-02T00:00:00Z"),
        ],
    };
    let h = vm::history(&st);
    assert_eq!(h[0].time, "2026-11-02T00:00:00Z");
    assert_eq!((h[0].status, h[1].status), ("applied", "reverted"));
    assert_eq!(h[0].before, "(absent)");
    assert_eq!(h[0].after, "1");
}

#[test]
fn the_undo_of_a_write_reverts_only_its_features() {
    let s = vm::undo_selector("edge", &["ai.copilot".into(), "look.newtab".into()]);
    assert_eq!(s.browser.as_deref(), Some("edge"));
    assert_eq!(s.features, ["ai.copilot", "look.newtab"]);
    assert!(!s.all);
    assert!(
        !engine::write::reverts_everything(&s),
        "no whole-browser confirmation needed for an undo"
    );
}

#[test]
fn check_rows_show_problems_first_with_the_cli_labels() {
    use adapters::check::{Drift, Finding};
    let f = |drift| Finding {
        browser: "edge".into(),
        what: "x".into(),
        features: vec!["f".into()],
        drift,
        expected: "1".into(),
        found: "0".into(),
        applied_at: "t".into(),
    };
    let rows = vm::check_rows(&[f(Drift::Intact), f(Drift::CameBack), f(Drift::Changed)]);
    let labels: Vec<_> = rows.iter().map(|r| r.status).collect();
    assert_eq!(labels, ["CAME BACK", "CHANGED", "ok"]);
}

// ------------------------------------------------- presets, parameters, profiles (stage D)

#[test]
fn a_preset_selects_what_the_command_line_preset_selects() {
    let cat = cat();
    let ids: Vec<String> = vm::presets(&cat).into_iter().map(|(id, _)| id).collect();
    assert!(ids.contains(&"minimal".to_owned()) && ids.contains(&"hardened".to_owned()));
    let minimal = vm::preset_features(&cat, "minimal").unwrap();
    let cli = planner::select_features(
        &cat,
        &planner::Selection {
            preset: "minimal".into(),
            addons: vec![],
            enable: vec![],
            disable: vec![],
        },
    )
    .unwrap();
    assert_eq!(minimal, cli);
    let hardened = vm::preset_features(&cat, "hardened").unwrap();
    assert!(
        hardened.len() > minimal.len(),
        "hardened extends the others"
    );
    assert!(vm::preset_features(&cat, "no-such-preset").is_err());
}

#[test]
fn parameters_go_into_the_request_only_for_checked_features() {
    let cat = cat();
    let specs = vm::feature_params(&cat, "app.custom-icon");
    assert_eq!(specs[0].key, "app.custom-icon.icon");
    let mut params = std::collections::BTreeMap::new();
    params.insert(
        "app.custom-icon.icon".to_owned(),
        "C:/icons/work.ico".to_owned(),
    );
    params.insert("app.custom-name.name".to_owned(), "Work".to_owned());
    params.insert("look.empty.x".to_owned(), "   ".to_owned());
    let req = vm::selection_request_with("floorp", &["app.custom-icon".into()], &params);
    assert_eq!(req.params, ["app.custom-icon.icon=C:/icons/work.ico"]);
}

#[test]
fn a_profile_round_trips_through_the_yaml_file_format() {
    use std::collections::{BTreeMap, BTreeSet};
    let cat = cat();
    let mut checked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    checked.insert(
        "floorp".into(),
        ["app.custom-name".to_owned(), "ai.assistant".to_owned()].into(),
    );
    checked.insert("edge".into(), BTreeSet::new());
    let mut params: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    params.insert(
        "floorp".into(),
        [("app.custom-name.name".to_owned(), "Work".to_owned())].into(),
    );
    let doc = vm::profile_of(&checked, &params);
    assert_eq!(
        doc.browsers.len(),
        1,
        "a browser with nothing checked is left out"
    );
    let text = engine::profile::to_text(&doc).unwrap();
    let back = engine::profile::parse(&cat, &text).unwrap();
    assert_eq!(back, doc);
    let (c2, p2) = vm::selection_of(&cat, &back).unwrap();
    assert_eq!(c2["floorp"], checked["floorp"]);
    assert_eq!(p2["floorp"], params["floorp"]);
}

#[test]
fn only_a_yaml_profile_is_saved() {
    let dir = std::env::temp_dir().join(format!("browser-forge-gui-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ok = dir.join("p.yaml");
    adapters::apply::save_profile(&ok, "version: 1\nbrowsers: {}\n").unwrap();
    assert!(ok.is_file());
    let bad = dir.join("p.txt");
    assert!(adapters::apply::save_profile(&bad, "x").is_err());
    assert!(!bad.exists());
    let missing = dir.join("nope").join("p.yaml");
    assert!(adapters::apply::save_profile(&missing, "x").is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ window actions

#[test]
fn the_switches_start_as_what_is_applied() {
    let st = State {
        version: 1,
        records: vec![
            rec("brave", &["look.dark-mode"], Status::Applied, "t1"),
            rec(
                "brave",
                &["ai.assistant", "promo.rewards"],
                Status::Applied,
                "t1",
            ),
            rec("brave", &["look.vertical-tabs"], Status::Reverted, "t2"),
            rec("edge", &["ai.devtools"], Status::Applied, "t3"),
        ],
    };
    let brave = vm::applied_features(&vm::applied(&st), "brave");
    assert_eq!(
        brave.into_iter().collect::<Vec<_>>(),
        ["ai.assistant", "look.dark-mode", "promo.rewards"],
        "reverted records and other browsers do not count"
    );
}

#[test]
fn switching_an_applied_feature_off_shows_its_revert() {
    let mut r = rec("brave", &["look.dark-mode"], Status::Applied, "t1");
    r.name = "browser.theme.color_scheme2".into();
    let lines = vm::revert_lines(&[r]);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].contains("browser.theme.color_scheme2") && lines[0].contains("[look.dark-mode]"),
        "{lines:?}"
    );
    let empty = vm::PlanView {
        browser: "brave".into(),
        name: "Brave".into(),
        requires_admin: false,
        writes: Vec::new(),
        other: Vec::new(),
        warnings: Vec::new(),
        reverts: Vec::new(),
    };
    assert!(empty.is_empty());
    let revert_only = vm::PlanView {
        reverts: lines,
        ..empty
    };
    assert!(
        !revert_only.is_empty(),
        "a plan that only reverts is not \"nothing to write\""
    );
}

#[test]
fn shortcut_features_are_available_not_unimplemented() {
    let cat = cat();
    let brave = vm::shortcut_features(&cat, "brave");
    for id in [
        "app.custom-icon",
        "app.custom-name",
        "app.profile-launchers",
    ] {
        assert!(brave.contains(id), "{id}: {brave:?}");
    }
    let sys = FakeSystem::windows().file(&format!(r"{CHROMIUM}\chrome.exe"), "");
    let plans: Vec<_> = vm::availability_requests(&cat, "chromium")
        .iter()
        .map(|r| engine::compute_plan(&cat, &sys, r).unwrap())
        .collect();
    let mine: Vec<_> = plans.iter().flat_map(|p| p.browsers.iter()).collect();
    // The planner no longer skips shortcut settings as "not planned in this phase".
    assert!(
        !mine
            .iter()
            .flat_map(|p| &p.skipped)
            .any(|s| s.detail.contains("'shortcut' is not planned")),
        "the phase gate is gone"
    );
    let rows = vm::feature_rows_with(&cat, &mine, &vm::shortcut_features(&cat, "chromium"));
    for f in rows.iter().flat_map(|c| &c.features) {
        if f.id.starts_with("app.custom") || f.id == "app.profile-launchers" {
            assert_eq!(f.availability, Availability::Available, "{}", f.id);
        }
    }
}

#[test]
fn applied_features_start_switched_on_and_switching_one_off_reverts_it() {
    let row = vm::BrowserRow {
        id: "brave".into(),
        name: "Brave".into(),
        version: Some("1.100".into()),
        install_dir: BRAVE.into(),
        scope: "per-user",
        running: false,
        applied: 2,
        verified: true,
    };
    let mut app = browser_forge_gui::app::App::with_data(cat(), vec![row], None, Vec::new(), &[]);
    app.with_state(&State {
        version: 1,
        records: vec![
            rec("brave", &["look.dark-mode"], Status::Applied, "t1"),
            rec("brave", &["ai.assistant"], Status::Applied, "t1"),
        ],
    });
    let (on, off, add) = app.switches("brave");
    assert_eq!(
        on.into_iter().collect::<Vec<_>>(),
        ["ai.assistant", "look.dark-mode"],
        "the switches show what is applied"
    );
    assert!(off.is_empty() && add.is_empty(), "nothing to do yet");
    app.set_switch("brave", "look.dark-mode", false);
    app.set_switch("brave", "ai.devtools", true);
    let (_, off, add) = app.switches("brave");
    assert_eq!(off, ["look.dark-mode"], "switched off: reverted");
    assert_eq!(add, ["ai.devtools"], "switched on: written");
}

#[test]
fn extension_features_carry_the_uninstall_warning_in_both_languages() {
    let cat = cat();
    assert!(vm::installs_extension(&cat, "ext.adblock"));
    assert!(vm::installs_extension(&cat, "ext.custom"));
    assert!(
        !vm::installs_extension(&cat, "ext.edge-manifest-v2"),
        "a policy, not an install"
    );
    assert!(!vm::installs_extension(&cat, "ai.devtools"));
    use browser_forge_gui::i18n::{t, Lang};
    assert_eq!(
        t(Lang::Cs, "ext_policy_warning"),
        "Rozšíření nainstalované politikou nejde odinstalovat, dokud se funkce nevrátí."
    );
    assert_eq!(
        browser_forge_gui::tr::message(Lang::Cs, &planner::policy_extension_warning("ext.adblock")),
        "ext.adblock: rozšíření nainstalované politikou nejde odinstalovat, dokud se funkce nevrátí"
    );
}
