//! The Chromium `Preferences` writer against the in-memory backend. Nothing here touches the
//! machine; paths are built with `join` so the tests run the same on every platform.

use adapters::apply::{
    apply_with, read_state, revert_with, ApplyError, ApplyOptions, FilesSnapshot, MockBackend,
};
use catalog::{Browser, Catalog, Json};
use detect::testing::FakeSystem;
use detect::Scope;
use planner::{Action, BrowserPlan, InstallInfo, PrefOp, ProfilePlan};
use serde_json::json;
use state::{Selector, Status};
use std::path::PathBuf;

fn edge() -> Browser {
    Catalog::embedded()
        .unwrap()
        .browser("edge")
        .unwrap()
        .clone()
}

fn profile_dir() -> PathBuf {
    PathBuf::from("C:/Users/tester/AppData/Local/Microsoft/Edge/User Data/Default")
}

fn prefs_path() -> PathBuf {
    profile_dir().join("Preferences")
}

fn secure_path() -> PathBuf {
    profile_dir().join("Secure Preferences")
}

fn backend(preferences: &str) -> MockBackend {
    let mut b = MockBackend::new();
    b.files.seed_dir(&profile_dir());
    b.files.seed_file(&prefs_path(), preferences);
    b
}

fn op(name: &str, value: Json, existing: Option<Json>, action: Action) -> PrefOp {
    PrefOp {
        features: vec!["look.vertical-tabs".into()],
        name: name.into(),
        desired: value,
        existing,
        action,
        managed: true,
    }
}

fn plan_of(ops: Vec<PrefOp>) -> BrowserPlan {
    BrowserPlan {
        browser: "edge".into(),
        name: "Microsoft Edge".into(),
        engine: "blink".into(),
        detected: true,
        install: Some(InstallInfo {
            scope: Scope::Machine,
            version: Some("158.0".into()),
            dir: PathBuf::from("C:/Program Files (x86)/Microsoft/Edge/Application"),
        }),
        policy_scope: Some(planner::PolicyScope::Machine),
        requires_admin: false,
        policies: Vec::new(),
        policies_json_path: None,
        profiles: vec![ProfilePlan {
            dir: "Default".into(),
            name: Some("Person 1".into()),
            path: profile_dir(),
            ops,
            file: None,
        }],
        skipped: Vec::new(),
        messages: Vec::new(),
        not_applicable: 0,
    }
}

fn run(
    b: &mut MockBackend,
    sys: &FakeSystem,
    plan: &BrowserPlan,
) -> Result<adapters::apply::ApplyOutcome, ApplyError> {
    let opts = ApplyOptions {
        sys: Some(sys),
        ..ApplyOptions::default()
    };
    apply_with(b, &edge(), plan, "0.1.0-test", opts)
}

fn undo(
    b: &mut MockBackend,
    sys: &FakeSystem,
) -> Result<adapters::apply::RevertOutcome, ApplyError> {
    let opts = ApplyOptions {
        sys: Some(sys),
        ..ApplyOptions::default()
    };
    revert_with(
        b,
        &Selector {
            browser: Some("edge".into()),
            ..Selector::default()
        },
        opts,
    )
}

fn idle() -> FakeSystem {
    FakeSystem::windows()
}

fn prefs(b: &MockBackend) -> Json {
    serde_json::from_str(&b.files.text(&prefs_path()).unwrap()).unwrap()
}

fn files(b: &MockBackend) -> FilesSnapshot {
    b.files.snapshot()
}

const ORIGINAL: &str =
    r#"{"browser":{"window_placement":{"top":1}},"edge":{"other":true},"z":[1,2]}"#;

#[test]
fn a_new_key_is_added_with_a_backup_and_removed_with_its_parents() {
    let mut b = backend(ORIGINAL);
    let before = prefs(&b);
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(true),
        None,
        Action::Add,
    )]);
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.written, 1);
    assert_eq!(out.backups.len(), 1);
    // Only the planned key was added; everything else is as it was.
    let mut want = before.clone();
    want["edge"]["vertical_tabs"] = json!({"opened": true});
    assert_eq!(prefs(&b), want);
    // The file is written the way Chromium writes it: compact.
    assert!(!b.files.text(&prefs_path()).unwrap().contains('\n'));

    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(
        st.version, 3,
        "a Preferences record needs a version-3 state"
    );
    let r = &st.records[0];
    assert!(r.is_file() && r.status == Status::Applied && r.before.is_none());
    assert_eq!(r.name, "prefs:edge.vertical_tabs.opened");
    assert_eq!(r.created_keys, ["edge.vertical_tabs"]);
    assert_eq!(r.process.as_deref(), Some("msedge.exe"));

    let rv = undo(&mut b, &idle()).unwrap();
    assert_eq!(rv.restored, 1);
    assert_eq!(
        prefs(&b),
        before,
        "the key and the parent we created are gone"
    );
}

#[test]
fn a_changed_key_gets_its_old_value_back() {
    let mut b = backend(r#"{"edge":{"vertical_tabs":{"opened":false,"x":1}}}"#);
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(true),
        Some(json!(false)),
        Action::Change,
    )]);
    run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(prefs(&b)["edge"]["vertical_tabs"]["opened"], json!(true));
    undo(&mut b, &idle()).unwrap();
    assert_eq!(
        prefs(&b),
        json!({"edge":{"vertical_tabs":{"opened":false,"x":1}}})
    );
}

#[test]
fn revert_touches_only_its_key_and_leaves_what_the_browser_changed() {
    let mut b = backend(ORIGINAL);
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(true),
        None,
        Action::Add,
    )]);
    run(&mut b, &idle(), &plan).unwrap();
    // The browser ran in between and rewrote the file with other changes.
    let mut now = prefs(&b);
    now["browser"]["window_placement"]["top"] = json!(99);
    now["new_key"] = json!("from the browser");
    b.files
        .seed_file(&prefs_path(), &serde_json::to_string(&now).unwrap());
    undo(&mut b, &idle()).unwrap();
    let mut want = now.clone();
    want["edge"]
        .as_object_mut()
        .unwrap()
        .remove("vertical_tabs");
    assert_eq!(prefs(&b), want);
}

#[test]
fn a_value_changed_since_is_left_and_reported() {
    let mut b = backend(ORIGINAL);
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(true),
        None,
        Action::Add,
    )]);
    run(&mut b, &idle(), &plan).unwrap();
    let mut now = prefs(&b);
    now["edge"]["vertical_tabs"]["opened"] = json!(false);
    b.files
        .seed_file(&prefs_path(), &serde_json::to_string(&now).unwrap());
    let snap = files(&b);
    let rv = undo(&mut b, &idle()).unwrap();
    assert_eq!(rv.restored, 0);
    assert_eq!(rv.changed_files.len(), 1, "{rv:?}");
    assert_eq!(files(&b), snap, "nothing was written");
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.records[0].status, Status::Applied);
}

#[test]
fn a_running_browser_blocks_everything() {
    let mut b = backend(ORIGINAL);
    let snap = files(&b);
    let running = FakeSystem::windows().running("msedge.exe");
    let plan = plan_of(vec![op("edge.x", json!(1), None, Action::Add)]);
    assert!(matches!(
        run(&mut b, &running, &plan).unwrap_err(),
        ApplyError::BrowserRunning { .. }
    ));
    assert_eq!(files(&b), snap);
    // Without the machine view it cannot tell, so it refuses as well.
    assert!(apply_with(&mut b, &edge(), &plan, "t", ApplyOptions::default()).is_err());
    assert_eq!(files(&b), snap);

    // A record that is in the state cannot be reverted while the browser runs either.
    run(&mut b, &idle(), &plan).unwrap();
    let snap = files(&b);
    assert!(matches!(
        undo(&mut b, &running).unwrap_err(),
        ApplyError::BrowserRunning { .. }
    ));
    assert_eq!(files(&b), snap);
}

#[test]
fn a_key_the_profile_protects_is_never_written() {
    // Edge tracks `edge.some_tracked`: its MAC is in Secure Preferences.
    let secure =
        r#"{"protection":{"macs":{"edge":{"some_tracked":"ABC123"}}},"edge":{"some_tracked":1}}"#;
    for (key, why) in [
        ("edge.some_tracked", "has a MAC"),
        ("homepage", "is on the list of tracked prefs"),
    ] {
        let mut b = backend(ORIGINAL);
        b.files.seed_file(&secure_path(), secure);
        let snap = files(&b);
        let plan = plan_of(vec![op(key, json!(true), None, Action::Add)]);
        let e = run(&mut b, &idle(), &plan).unwrap_err();
        assert!(
            e.to_string().contains("protected") || e.to_string().contains("Secure"),
            "{key} {why}: {e}"
        );
        assert_eq!(files(&b), snap, "{key}: nothing was written");
    }
    // A key that lives in Secure Preferences is refused even without a MAC entry.
    let mut b = backend(ORIGINAL);
    b.files
        .seed_file(&secure_path(), r#"{"edge":{"lives_here":1}}"#);
    let snap = files(&b);
    let plan = plan_of(vec![op("edge.lives_here", json!(2), None, Action::Add)]);
    assert!(run(&mut b, &idle(), &plan).is_err());
    assert_eq!(files(&b), snap);
    assert!(b.files.text(&secure_path()).is_some());
}

#[test]
fn secure_preferences_is_never_written() {
    let mut b = backend(ORIGINAL);
    b.files
        .seed_file(&secure_path(), r#"{"protection":{"macs":{}}}"#);
    let secure = b.files.text(&secure_path()).unwrap();
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(true),
        None,
        Action::Add,
    )]);
    run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(b.files.text(&secure_path()).unwrap(), secure);
    undo(&mut b, &idle()).unwrap();
    assert_eq!(b.files.text(&secure_path()).unwrap(), secure);
}

#[test]
fn a_file_that_changed_since_the_plan_stops_the_apply() {
    let mut b = backend(ORIGINAL);
    // The plan saw the key as false, the file now says true.
    let mut now: Json = serde_json::from_str(ORIGINAL).unwrap();
    now["edge"]["vertical_tabs"] = json!({"opened": true});
    b.files
        .seed_file(&prefs_path(), &serde_json::to_string(&now).unwrap());
    let snap = files(&b);
    let plan = plan_of(vec![op(
        "edge.vertical_tabs.opened",
        json!(false),
        Some(json!(false)),
        Action::Change,
    )]);
    assert!(matches!(
        run(&mut b, &idle(), &plan).unwrap_err(),
        ApplyError::FileChangedSincePlan { .. }
    ));
    assert_eq!(files(&b), snap);
}

#[test]
fn a_missing_or_broken_file_is_not_created_or_repaired() {
    let mut b = MockBackend::new();
    b.files.seed_dir(&profile_dir());
    let snap = files(&b);
    let plan = plan_of(vec![op("edge.x", json!(1), None, Action::Add)]);
    assert!(run(&mut b, &idle(), &plan).is_err());
    assert_eq!(files(&b), snap, "no Preferences file is created");

    let mut b = backend("{ not json");
    let snap = files(&b);
    assert!(run(&mut b, &idle(), &plan).is_err());
    assert_eq!(files(&b), snap);
}

#[test]
fn chrome_still_needs_its_flag_for_preferences() {
    let chrome = Catalog::embedded()
        .unwrap()
        .browser("chrome")
        .unwrap()
        .clone();
    let mut b = backend(ORIGINAL);
    let mut plan = plan_of(vec![op("a.b", json!(1), None, Action::Add)]);
    plan.browser = "chrome".into();
    let snap = files(&b);
    let sys = idle();
    let opts = ApplyOptions {
        sys: Some(&sys),
        ..ApplyOptions::default()
    };
    let e = apply_with(&mut b, &chrome, &plan, "t", opts).unwrap_err();
    assert!(matches!(e, ApplyError::ChromeNotConfirmed));
    assert_eq!(files(&b), snap);
}

/// Read-only check on real files: set `BROWSER_FORGE_PREFS_FILES` to `Preferences` paths separated by
/// `;`. Each must read, be written back compactly and read as the same data.
#[test]
fn real_preferences_files_survive_a_round_trip() {
    let Ok(list) = std::env::var("BROWSER_FORGE_PREFS_FILES") else {
        return;
    };
    for path in list.split(';').filter(|p| !p.is_empty()) {
        let text = std::fs::read_to_string(path).unwrap();
        let v: Json = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let back = serde_json::to_string(&v).unwrap();
        let again: Json = serde_json::from_str(&back).unwrap();
        assert_eq!(v, again, "{path}: data changed on the way");
        // Chromium's own writer is compact too: report whether the bytes are identical.
        println!(
            "{path}: {} bytes, identical after re-serialising: {}",
            text.len(),
            text == back
        );
    }
}

// ------------------------------------------------------------------ chrome://flags (task 0021)

fn user_data() -> PathBuf {
    PathBuf::from("C:/Users/tester/AppData/Local/Microsoft/Edge/User Data")
}

#[test]
fn flags_are_written_to_local_state_and_reverted_byte_for_byte() {
    let original = r#"{"browser":{"enabled_labs_experiments":["smooth-scrolling@2"],"last_redirect_origin":""},"profile":{"info_cache":{}}}"#;
    let ls = user_data().join("Local State");
    let mut b = MockBackend::new();
    b.files.seed_dir(&user_data());
    b.files.seed_file(&ls, original);
    let before = files(&b);
    let mut plan = plan_of(vec![PrefOp {
        features: vec!["look.force-dark-web".into()],
        name: planner::FLAGS_KEY.into(),
        desired: json!(["smooth-scrolling@2", "enable-force-dark@1"]),
        existing: Some(json!(["smooth-scrolling@2"])),
        action: Action::Change,
        managed: true,
    }]);
    plan.profiles[0].dir = "Local State".into();
    plan.profiles[0].path = user_data();
    plan.profiles[0].file = Some("Local State".into());
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.written, 1);
    let now: Json = serde_json::from_str(&b.files.text(&ls).unwrap()).unwrap();
    assert_eq!(
        now["browser"]["enabled_labs_experiments"],
        json!(["smooth-scrolling@2", "enable-force-dark@1"])
    );
    assert_eq!(
        now["profile"],
        json!({"info_cache": {}}),
        "the rest is kept"
    );
    let st = read_state(&mut b).unwrap().0;
    assert_eq!(st.records[0].key, ls.display().to_string());
    assert_eq!(st.records[0].status, Status::Applied);

    undo(&mut b, &idle()).unwrap();
    let back: Json = serde_json::from_str(&b.files.text(&ls).unwrap()).unwrap();
    assert_eq!(back, serde_json::from_str::<Json>(original).unwrap());
    let after = files(&b);
    assert_eq!(after, before, "Local State is byte for byte as before");
}

#[test]
fn local_state_is_not_written_while_the_browser_runs() {
    let ls = user_data().join("Local State");
    let mut b = MockBackend::new();
    b.files.seed_dir(&user_data());
    b.files.seed_file(&ls, "{}");
    let mut plan = plan_of(vec![PrefOp {
        features: vec!["look.force-dark-web".into()],
        name: planner::FLAGS_KEY.into(),
        desired: json!(["enable-force-dark@1"]),
        existing: None,
        action: Action::Add,
        managed: true,
    }]);
    plan.profiles[0].path = user_data();
    plan.profiles[0].file = Some("Local State".into());
    let running = FakeSystem::windows().running("msedge.exe");
    assert!(run(&mut b, &running, &plan).is_err());
    assert_eq!(b.files.text(&ls).unwrap(), "{}");
}
