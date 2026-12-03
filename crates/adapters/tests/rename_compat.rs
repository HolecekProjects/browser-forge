//! After the rename browserutil -> Browser Forge: the state folder is copied over, and blocks
//! written with the old markers (`// BEGIN browserutil` ... `// END browserutil`) are still found,
//! checked and reverted; the next write replaces them with the new markers.

use adapters::apply::{
    apply_with, migrate_legacy_state, read_state, revert_with, ApplyOptions, MockBackend, Storage,
};
use adapters::check::{check, Drift};
use catalog::{Catalog, Json};
use detect::testing::FakeSystem;
use detect::Scope;
use planner::userjs::{self, LEGACY_BEGIN, LEGACY_END};
use planner::{Action, BrowserPlan, InstallInfo, PrefOp, ProfilePlan};
use serde_json::json;
use state::Selector;
use std::fs;
use std::path::PathBuf;

// ---------------------------------------------------------------- the state folder

#[test]
fn the_old_state_folder_is_copied_and_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("browserutil");
    fs::create_dir_all(old.join("icons")).unwrap();
    fs::write(old.join("state.json"), r#"{"version":1,"records":[]}"#).unwrap();
    fs::write(old.join("backup-20261201T000000Z-edge.reg"), "reg").unwrap();
    fs::write(old.join("icons").join("abc.ico"), "ico").unwrap();

    assert!(migrate_legacy_state(tmp.path()).unwrap());
    let new = tmp.path().join("browser-forge");
    assert_eq!(
        fs::read_to_string(new.join("state.json")).unwrap(),
        r#"{"version":1,"records":[]}"#
    );
    assert_eq!(
        fs::read_to_string(new.join("backup-20261201T000000Z-edge.reg")).unwrap(),
        "reg"
    );
    assert_eq!(
        fs::read_to_string(new.join("icons").join("abc.ico")).unwrap(),
        "ico"
    );
    // The old folder is left as it was.
    assert!(old.join("state.json").is_file());
    assert!(old.join("icons").join("abc.ico").is_file());

    // Once the new state exists it is never overwritten.
    fs::write(new.join("state.json"), "new").unwrap();
    fs::write(old.join("state.json"), "changed").unwrap();
    assert!(!migrate_legacy_state(tmp.path()).unwrap());
    assert_eq!(fs::read_to_string(new.join("state.json")).unwrap(), "new");
}

#[test]
fn nothing_to_copy_without_an_old_state() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(!migrate_legacy_state(tmp.path()).unwrap());
    assert!(!tmp.path().join("browser-forge").exists());
    // An old folder without state.json (only a log) is not copied either.
    fs::create_dir_all(tmp.path().join("browserutil")).unwrap();
    fs::write(tmp.path().join("browserutil").join("gui.log"), "x").unwrap();
    assert!(!migrate_legacy_state(tmp.path()).unwrap());
}

#[test]
fn a_copy_that_stopped_halfway_is_finished_next_time() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("browserutil");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("state.json"), "state").unwrap();
    fs::write(old.join("a.reg"), "a").unwrap();
    // A previous run copied a.reg but not state.json yet.
    let new = tmp.path().join("browser-forge");
    fs::create_dir_all(&new).unwrap();
    fs::write(new.join("a.reg"), "a").unwrap();
    assert!(migrate_legacy_state(tmp.path()).unwrap());
    assert_eq!(fs::read_to_string(new.join("state.json")).unwrap(), "state");
}

// ---------------------------------------------------------------- old markers in files

const OLD_USER_JS: &str =
    "user_pref(\"mine\", 1);\n// BEGIN browserutil\nuser_pref(\"a.b\", true);\n// END browserutil\n";

#[test]
fn old_user_js_markers_are_read() {
    let parsed = userjs::parse(OLD_USER_JS);
    assert_eq!(parsed.inside.get("a.b"), Some(&json!(true)));
    assert_eq!(parsed.outside.get("mine"), Some(&json!(1)));
    let block = adapters::current_block(OLD_USER_JS).unwrap();
    assert!(block.starts_with(LEGACY_BEGIN) && block.trim_end().ends_with(LEGACY_END));
}

#[test]
fn the_next_write_replaces_the_old_markers() {
    let new_block = "// BEGIN browser-forge\nuser_pref(\"a.b\", false);\n// END browser-forge\n";
    let (text, _) = adapters::put_block(OLD_USER_JS, new_block);
    assert!(!text.contains("browserutil"), "{text}");
    assert!(text.starts_with("user_pref(\"mine\", 1);\n"));
    assert_eq!(adapters::current_block(&text), Some(new_block));
    let removed = adapters::remove_block(OLD_USER_JS, "");
    assert_eq!(removed, "user_pref(\"mine\", 1);\n");
}

#[test]
fn old_user_chrome_markers_are_read_and_replaced() {
    let old = "#x { }\n/* BEGIN browserutil */\n#nav-bar { }\n/* END browserutil */\n";
    assert_eq!(
        adapters::current_css_block(old),
        Some("/* BEGIN browserutil */\n#nav-bar { }\n/* END browserutil */\n")
    );
    let (text, _) = adapters::put_css_block(
        old,
        "/* BEGIN browser-forge */\n#nav-bar { }\n/* END browser-forge */\n",
    );
    assert!(!text.contains("browserutil") && text.starts_with("#x { }\n"));
    assert_eq!(adapters::remove_css_block(old, ""), "#x { }\n");
}

#[test]
fn blocks_compare_equal_whatever_their_markers() {
    let old = "// BEGIN browserutil\r\nuser_pref(\"a\", 1);\r\n// END browserutil\r\n";
    let new = "// BEGIN browser-forge\r\nuser_pref(\"a\", 1);\r\n// END browser-forge\r\n";
    assert!(adapters::same_block(Some(old), Some(new)));
    assert!(!adapters::same_block(
        Some(old),
        Some("// BEGIN browser-forge\r\nuser_pref(\"a\", 2);\r\n// END browser-forge\r\n")
    ));
    assert!(adapters::same_block(None, None));
    assert!(!adapters::same_block(Some(old), None));
}

// ---------------------------------------------------------------- an old state record

fn profile_dir() -> PathBuf {
    PathBuf::from("C:/Users/tester/AppData/Roaming/Waterfox/Profiles/abc.default-release")
}

fn plan() -> BrowserPlan {
    BrowserPlan {
        browser: "waterfox".into(),
        name: "Waterfox".into(),
        engine: "gecko".into(),
        detected: true,
        install: Some(InstallInfo {
            scope: Scope::Machine,
            version: Some("153.7.0".into()),
            dir: PathBuf::from("C:/Program Files/Waterfox"),
        }),
        policy_scope: None,
        requires_admin: true,
        policies_json_path: None,
        policies: Vec::new(),
        profiles: vec![ProfilePlan {
            dir: "abc.default-release".into(),
            name: Some("default-release".into()),
            path: profile_dir(),
            ops: vec![PrefOp {
                features: vec!["f.one".into()],
                name: "a.b".into(),
                desired: Json::Bool(true),
                existing: None,
                action: Action::Add,
                managed: true,
            }],
            file: None,
        }],
        skipped: Vec::new(),
        messages: Vec::new(),
        not_applicable: 0,
    }
}

fn opts(sys: &FakeSystem) -> ApplyOptions<'_> {
    ApplyOptions {
        sys: Some(sys),
        ..ApplyOptions::default()
    }
}

/// Applies the plan, then rewrites `user.js` and `state.json` as browserutil 1.0.0 left them:
/// the same block, with the old markers.
fn as_written_by_browserutil() -> (MockBackend, String) {
    let browser = Catalog::embedded()
        .unwrap()
        .browser("waterfox")
        .unwrap()
        .clone();
    let mut b = MockBackend::new();
    b.files
        .seed_dir(&PathBuf::from("C:/Program Files/Waterfox"));
    b.files.seed_dir(&profile_dir());
    b.files
        .seed_file(&profile_dir().join("user.js"), "user_pref(\"mine\", 1);\n");
    let sys = FakeSystem::windows();
    apply_with(&mut b, &browser, &plan(), "1.0.0", opts(&sys)).unwrap();
    let to_old = |s: &str| {
        s.replace("BEGIN browser-forge", "BEGIN browserutil")
            .replace("END browser-forge", "END browserutil")
    };
    let path = profile_dir().join("user.js");
    let text = to_old(&b.files.text(&path).unwrap());
    b.files.seed_file(&path, &text);
    let state = b.storage.read_state().unwrap().unwrap();
    assert!(state.contains("BEGIN browser-forge"));
    b.storage.write_state(&to_old(&state)).unwrap();
    (b, text)
}

#[test]
fn an_old_record_is_checked_as_intact() {
    let (mut b, text) = as_written_by_browserutil();
    let (st, _) = read_state(&mut b).unwrap();
    let sys =
        FakeSystem::windows().file(&profile_dir().join("user.js").display().to_string(), &text);
    let findings = check(&st, &sys);
    assert!(!findings.is_empty());
    for f in &findings {
        assert_eq!(f.drift, Drift::Intact, "{}: {}", f.what, f.found);
    }
}

#[test]
fn an_old_record_is_reverted() {
    let (mut b, _) = as_written_by_browserutil();
    let sys = FakeSystem::windows();
    let out = revert_with(
        &mut b,
        &Selector {
            browser: Some("waterfox".into()),
            ..Selector::default()
        },
        opts(&sys),
    )
    .unwrap();
    assert_eq!(out.restored, 1);
    assert_eq!(
        b.files.text(&profile_dir().join("user.js")).unwrap(),
        "user_pref(\"mine\", 1);\n"
    );
}
