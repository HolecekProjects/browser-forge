//! The Gecko writer against the in-memory backend: `policies.json` and the `user.js` block.
//! Nothing here touches the machine; paths are built with `join` so the tests run the same on
//! every platform.

use adapters::apply::{
    apply_with, read_state, revert_with, ApplyError, ApplyOptions, Files, FilesSnapshot,
    MockBackend,
};
use catalog::{Browser, Catalog, Json};
use detect::testing::FakeSystem;
use detect::Scope;
use planner::{Action, BrowserPlan, InstallInfo, PolicyOp, PrefOp, ProfilePlan};
use serde_json::json;
use state::{Selector, Status, StoredValue};
use std::path::PathBuf;

const BLOCK_BEGIN: &str = "// BEGIN browser-forge";
const BLOCK_END: &str = "// END browser-forge";

fn waterfox() -> Browser {
    Catalog::embedded()
        .unwrap()
        .browser("waterfox")
        .unwrap()
        .clone()
}

fn install() -> PathBuf {
    PathBuf::from("C:/Program Files/Waterfox")
}

fn profile_dir() -> PathBuf {
    PathBuf::from("C:/Users/tester/AppData/Roaming/Waterfox/Profiles/abc.default-release")
}

fn policies_path() -> PathBuf {
    install().join("distribution").join("policies.json")
}

fn user_js_path() -> PathBuf {
    profile_dir().join("user.js")
}

fn prefs_js_path() -> PathBuf {
    profile_dir().join("prefs.js")
}

/// A machine with Waterfox installed and one profile, nothing else.
fn backend() -> MockBackend {
    let mut b = MockBackend::new();
    b.files.seed_dir(&install());
    b.files.seed_dir(&profile_dir());
    b
}

fn policy(name: &str, action: Action, existing: Option<Json>, result: Json) -> PolicyOp {
    PolicyOp {
        features: vec!["f.one".into()],
        name: name.into(),
        desired: result.clone(),
        existing,
        result,
        action,
        hive: None,
        level: None,
    }
}

fn pref(name: &str, value: Json, action: Action) -> PrefOp {
    PrefOp {
        features: vec!["f.one".into()],
        name: name.into(),
        desired: value,
        existing: None,
        action,
        managed: true,
    }
}

fn plan_of(policies: Vec<PolicyOp>, prefs: Vec<PrefOp>) -> BrowserPlan {
    BrowserPlan {
        browser: "waterfox".into(),
        name: "Waterfox".into(),
        engine: "gecko".into(),
        detected: true,
        install: Some(InstallInfo {
            scope: Scope::Machine,
            version: Some("153.7.0".into()),
            dir: install(),
        }),
        policy_scope: None,
        requires_admin: true,
        policies_json_path: (!policies.is_empty()).then(policies_path),
        policies,
        profiles: if prefs.is_empty() {
            Vec::new()
        } else {
            vec![ProfilePlan {
                dir: "abc.default-release".into(),
                name: Some("default-release".into()),
                path: profile_dir(),
                ops: prefs,
                file: None,
            }]
        },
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
    apply_with(b, &waterfox(), plan, "0.1.0-test", opts)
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
            browser: Some("waterfox".into()),
            ..Selector::default()
        },
        opts,
    )
}

fn idle() -> FakeSystem {
    FakeSystem::windows()
}

fn files(b: &MockBackend) -> FilesSnapshot {
    b.files.snapshot()
}

fn policies_json(b: &MockBackend) -> Json {
    serde_json::from_str(&b.files.text(&policies_path()).unwrap()).unwrap()
}

// ---------------------------------------------------------------- policies.json

#[test]
fn policies_json_is_created_with_its_directory_and_removed_again() {
    let mut b = backend();
    let original = files(&b);
    let plan = plan_of(
        vec![policy(
            "GenerativeAI",
            Action::Add,
            None,
            json!({"Enabled": false}),
        )],
        vec![],
    );
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.written, 1);
    assert!(out.backups.is_empty(), "there was nothing to back up");
    assert_eq!(
        policies_json(&b),
        json!({"policies": {"GenerativeAI": {"Enabled": false}}})
    );
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.version, 2, "file records need a version-2 state");
    let r = &st.records[0];
    assert!(r.is_file() && r.status == Status::Applied && r.before.is_none());
    assert_eq!(
        r.created_keys,
        [
            install().join("distribution").display().to_string(),
            policies_path().display().to_string()
        ]
    );
    assert_eq!(
        b.events()
            .iter()
            .filter(|e| !e.starts_with("write state"))
            .cloned()
            .collect::<Vec<_>>(),
        [
            format!("create dir {}", install().join("distribution").display()),
            format!("write file {}", policies_path().display()),
        ]
    );

    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!((r.restored, r.keys_removed), (1, 2));
    assert_eq!(files(&b), original, "file and directory are gone again");
    assert!(b.registry.snapshot().is_empty(), "the registry is not used");
}

#[test]
fn an_existing_policies_json_is_merged_backed_up_and_restored() {
    let mut b = backend();
    let original = "{\n  \"policies\": {\n    \"DisableTelemetry\": true,\n    \"GenerativeAI\": {\n      \"Enabled\": true,\n      \"Other\": 1\n    }\n  }\n}\n";
    b.files.seed_file(&policies_path(), original);
    let before = files(&b);
    let plan = plan_of(
        vec![
            policy(
                "GenerativeAI",
                Action::Change,
                Some(json!({"Enabled": true, "Other": 1})),
                json!({"Enabled": true, "Other": 1, "Chatbot": false}),
            ),
            policy("DisableAppUpdate", Action::Add, None, json!(true)),
            // The registry wins for this one; the planner keeps it and apply must not write it.
            policy(
                "Homepage",
                Action::KeepExisting,
                Some(json!("x")),
                json!("x"),
            ),
        ],
        vec![],
    );
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.written, 2);
    assert_eq!(
        policies_json(&b),
        json!({"policies": {
            "DisableTelemetry": true,
            "GenerativeAI": {"Enabled": true, "Other": 1, "Chatbot": false},
            "DisableAppUpdate": true
        }}),
        "existing keys stay, ours are added or merged, the registry's is skipped"
    );
    assert_eq!(b.storage.file_backups.len(), 1);
    assert_eq!(
        b.storage.file_backups[0].1, original,
        "the backup is the original, byte for byte"
    );
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.records.len(), 2);
    assert!(
        st.records.iter().all(|r| r.created_keys.is_empty()),
        "nothing was created"
    );

    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!((r.restored, r.keys_removed), (2, 0));
    assert_eq!(files(&b), before, "the file is back as it was");
}

#[test]
fn an_oddly_formatted_original_comes_back_with_the_same_content() {
    let mut b = backend();
    let original = r#"{"policies":{"DisableTelemetry":true}}"#;
    b.files.seed_file(&policies_path(), original);
    let plan = plan_of(
        vec![policy("DisableAppUpdate", Action::Add, None, json!(true))],
        vec![],
    );
    run(&mut b, &idle(), &plan).unwrap();
    undo(&mut b, &idle()).unwrap();
    // Nothing else changed, so the verbatim copy made before the apply is written back.
    assert_eq!(b.files.text(&policies_path()).as_deref(), Some(original));
    assert_eq!(b.storage.file_backups[0].1, original);
}

#[test]
fn a_browsers_own_policies_json_comes_back_byte_for_byte() {
    // LibreWolf 160, 2026-11-29: it ships a policies.json indented with four spaces. The revert
    // used to write it back with two (same content, different bytes).
    let mut b = backend();
    let original = "{
    \"__COMMENT__\": \"keep me\",
    \"policies\": {
        \"DisableTelemetry\": true,
        \"AIControls\": {
            \"Default\": {
                \"Value\": \"blocked\"
            }
        }
    }
}
";
    b.files.seed_file(&policies_path(), original);
    let plan = plan_of(
        vec![
            policy("VisualSearchEnabled", Action::Add, None, json!(false)),
            policy("DisableAppUpdate", Action::Add, None, json!(true)),
        ],
        vec![],
    );
    run(&mut b, &idle(), &plan).unwrap();
    let written = policies_json(&b);
    assert_eq!(
        written["policies"]["DisableTelemetry"],
        json!(true),
        "its own policies stay"
    );
    assert_eq!(written["__COMMENT__"], json!("keep me"));
    undo(&mut b, &idle()).unwrap();
    assert_eq!(b.files.text(&policies_path()).as_deref(), Some(original));
}

#[test]
fn a_policies_json_changed_by_someone_else_is_not_replaced_by_the_backup() {
    let mut b = backend();
    let original = "{
    \"policies\": {
        \"DisableTelemetry\": true
    }
}
";
    b.files.seed_file(&policies_path(), original);
    let plan = plan_of(
        vec![policy("DisableAppUpdate", Action::Add, None, json!(true))],
        vec![],
    );
    run(&mut b, &idle(), &plan).unwrap();
    let mut now = policies_json(&b);
    now["policies"]["Other"] = json!(1); // added by someone else meanwhile
    b.files.seed_file(
        &policies_path(),
        &serde_json::to_string_pretty(&now).unwrap(),
    );
    undo(&mut b, &idle()).unwrap();
    assert_eq!(
        policies_json(&b),
        json!({"policies": {"DisableTelemetry": true, "Other": 1}}),
        "only our policy is removed; the other change is kept"
    );
}

#[test]
fn only_our_values_are_reverted() {
    let mut b = backend();
    let plan = plan_of(
        vec![
            policy("A", Action::Add, None, json!(1)),
            policy("B", Action::Add, None, json!(2)),
        ],
        vec![],
    );
    run(&mut b, &idle(), &plan).unwrap();
    // Somebody changes A and adds C afterwards.
    let mut now = policies_json(&b);
    now["policies"]["A"] = json!(99);
    now["policies"]["C"] = json!(3);
    b.files.seed_file(
        &policies_path(),
        &serde_json::to_string_pretty(&now).unwrap(),
    );
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!((r.restored, r.changed_files.len()), (1, 1));
    assert_eq!(
        policies_json(&b),
        json!({"policies": {"A": 99, "C": 3}}),
        "B is gone, A (changed by someone) and C stay"
    );
    assert!(
        b.files.text(&policies_path()).is_some(),
        "a file with other content is not deleted"
    );
}

#[test]
fn a_directory_with_other_files_is_kept() {
    let mut b = backend();
    let plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]);
    run(&mut b, &idle(), &plan).unwrap();
    b.files
        .seed_file(&install().join("distribution").join("other.txt"), "mine");
    undo(&mut b, &idle()).unwrap();
    assert!(b.files.text(&policies_path()).is_none(), "our file is gone");
    assert_eq!(
        b.files
            .text(&install().join("distribution").join("other.txt"))
            .as_deref(),
        Some("mine")
    );
    assert!(b.files.dir_exists(&install().join("distribution")));
}

#[test]
fn a_changed_or_invalid_policies_json_stops_everything() {
    // Not valid JSON.
    let mut b = backend();
    b.files.seed_file(&policies_path(), "{oops");
    let plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]);
    let before = files(&b);
    assert!(matches!(
        run(&mut b, &idle(), &plan).unwrap_err(),
        ApplyError::BadPlan(_)
    ));
    assert_eq!(files(&b), before);
    assert!(b.events().is_empty() && b.storage.state.is_none());
    assert!(b.storage.file_backups.is_empty());

    // The policy appeared after the plan was made.
    let mut b = backend();
    b.files
        .seed_file(&policies_path(), r#"{"policies":{"A":5}}"#);
    let before = files(&b);
    assert!(matches!(
        run(&mut b, &idle(), &plan).unwrap_err(),
        ApplyError::FileChangedSincePlan { .. }
    ));
    assert_eq!(files(&b), before);
    assert!(b.events().is_empty() && b.storage.state.is_none());
}

#[test]
fn the_policies_json_path_must_be_the_install_dirs_distribution_file() {
    let mut b = backend();
    let mut plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]);
    plan.policies_json_path = Some(PathBuf::from("C:/Windows/System32/policies.json"));
    assert!(matches!(
        run(&mut b, &idle(), &plan).unwrap_err(),
        ApplyError::BadPlan(_)
    ));
    assert!(b.events().is_empty());
}

// ---------------------------------------------------------------- user.js

fn prefs() -> Vec<PrefOp> {
    vec![
        pref("browser.ml.chat.enabled", json!(false), Action::Add),
        pref("app.update.auto", json!(true), Action::Add),
    ]
}

fn block(nl: &str) -> String {
    render_block(nl)
}

fn render_block(nl: &str) -> String {
    adapters::render_user_js_block_with(&prefs(), nl).unwrap()
}

#[test]
fn user_js_is_created_and_deleted_again() {
    let mut b = backend();
    let original = files(&b);
    let out = run(&mut b, &idle(), &plan_of(vec![], prefs())).unwrap();
    assert_eq!(out.written, 1);
    let text = b.files.text(&user_js_path()).unwrap();
    assert_eq!(text, block("\n"));
    assert!(text.starts_with(BLOCK_BEGIN) && text.trim_end().ends_with(BLOCK_END));
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.records[0].process.as_deref(), Some("waterfox.exe"));
    assert_eq!(
        st.records[0].created_keys,
        [user_js_path().display().to_string()]
    );
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!((r.restored, r.keys_removed), (1, 1));
    assert_eq!(files(&b), original, "no user.js left behind");
}

#[test]
fn user_js_outside_the_block_is_never_touched() {
    for (label, original) in [
        ("with a trailing newline", "user_pref(\"mine\", 1);\n"),
        ("without a trailing newline", "user_pref(\"mine\", 1);"),
        (
            "with CRLF",
            "user_pref(\"mine\", 1);\r\nuser_pref(\"x\", 2);\r\n",
        ),
        (
            "with CRLF and no trailing newline",
            "user_pref(\"mine\", 1);\r\nuser_pref(\"x\", 2);",
        ),
        ("empty", ""),
    ] {
        let mut b = backend();
        b.files.seed_file(&user_js_path(), original);
        b.files
            .seed_file(&prefs_js_path(), "// prefs.js of the browser\n");
        let before = files(&b);
        run(&mut b, &idle(), &plan_of(vec![], prefs())).unwrap();
        let now = b.files.text(&user_js_path()).unwrap();
        assert!(
            now.starts_with(original),
            "{label}: the user's text stays first"
        );
        let nl = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        assert!(
            now.contains(&block(nl)),
            "{label}: block uses the file's line ending"
        );
        assert_eq!(
            b.storage
                .file_backups
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .len(),
            2,
            "{label}: user.js and prefs.js are both copied"
        );
        assert!(
            b.storage.file_backups.iter().any(|(_, t)| t == original),
            "{label}: verbatim copy of user.js"
        );
        assert!(
            b.storage
                .file_backups
                .iter()
                .any(|(_, t)| t == "// prefs.js of the browser\n"),
            "{label}: verbatim copy of prefs.js"
        );
        undo(&mut b, &idle()).unwrap();
        assert_eq!(files(&b), before, "{label}: byte-identical after revert");
    }
}

#[test]
fn an_older_block_is_replaced_and_comes_back() {
    let mut b = backend();
    let old = format!("{BLOCK_BEGIN}\nuser_pref(\"old.pref\", 1);\n{BLOCK_END}\n");
    let original = format!("before();\n{old}after();\n");
    b.files.seed_file(&user_js_path(), &original);
    let before = files(&b);
    run(&mut b, &idle(), &plan_of(vec![], prefs())).unwrap();
    let now = b.files.text(&user_js_path()).unwrap();
    assert!(now.starts_with("before();\n") && now.ends_with("after();\n"));
    assert!(!now.contains("old.pref") && now.contains("browser.ml.chat.enabled"));
    undo(&mut b, &idle()).unwrap();
    assert_eq!(files(&b), before);
}

#[test]
fn a_block_that_is_already_as_planned_is_not_rewritten() {
    let mut b = backend();
    b.files.seed_file(&user_js_path(), &block("\n"));
    let out = run(&mut b, &idle(), &plan_of(vec![], prefs())).unwrap();
    assert_eq!(out.written, 0);
    assert!(b.events().is_empty() && b.storage.state.is_none());
}

#[test]
fn a_running_browser_blocks_user_js_before_anything_is_read_or_written() {
    let mut b = backend();
    let before = files(&b);
    let running = FakeSystem::windows().running("Waterfox.exe");
    let e = run(&mut b, &running, &plan_of(vec![], prefs())).unwrap_err();
    assert!(matches!(e, ApplyError::BrowserRunning { .. }), "{e}");
    assert!(e.to_string().contains("Nothing was changed"));
    // Policies are in the same plan: the whole apply is refused, not half of it.
    let plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], prefs());
    assert!(matches!(
        run(&mut b, &running, &plan).unwrap_err(),
        ApplyError::BrowserRunning { .. }
    ));
    assert_eq!(files(&b), before);
    assert!(b.events().is_empty() && b.storage.state.is_none());
    assert!(b.storage.file_backups.is_empty());

    // Without a way to ask, it is refused too.
    let e = apply_with(
        &mut b,
        &waterfox(),
        &plan_of(vec![], prefs()),
        "t",
        ApplyOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::BadPlan(_)));

    // policies.json alone does not need the browser to be closed.
    let only = plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]);
    assert!(run(&mut b, &running, &only).is_ok());
}

#[test]
fn revert_of_user_js_is_refused_while_the_browser_runs() {
    let mut b = backend();
    run(&mut b, &idle(), &plan_of(vec![], prefs())).unwrap();
    let after_apply = files(&b);
    let running = FakeSystem::windows().running("waterfox.exe");
    assert!(matches!(
        undo(&mut b, &running).unwrap_err(),
        ApplyError::BrowserRunning { .. }
    ));
    assert_eq!(files(&b), after_apply);
    assert!(undo(&mut b, &idle()).is_ok());
}

// ---------------------------------------------------------------- both, and the rules around

#[test]
fn policies_and_user_js_round_trip_together() {
    let mut b = backend();
    b.files
        .seed_file(&user_js_path(), "user_pref(\"mine\", 1);");
    b.files.seed_file(
        &policies_path(),
        "{\n  \"policies\": {\n    \"DisableTelemetry\": true\n  }\n}\n",
    );
    let before = files(&b);
    let plan = plan_of(
        vec![policy(
            "GenerativeAI",
            Action::Add,
            None,
            json!({"Enabled": false}),
        )],
        prefs(),
    );
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.written, 2);
    assert_eq!(
        out.backups.len(),
        2,
        "policies.json and user.js (no prefs.js here)"
    );
    let (st, _) = read_state(&mut b).unwrap();
    assert!(st.records.iter().all(|r| r.status == Status::Applied));
    // The state is written before the first file and after the last.
    let events = b.events();
    let first_state = events.iter().position(|e| e == "write state").unwrap();
    let first_file = events
        .iter()
        .position(|e| e.starts_with("write file ") && !e.starts_with("write file backup"))
        .unwrap();
    assert!(first_state < first_file);
    undo(&mut b, &idle()).unwrap();
    assert_eq!(files(&b), before);
    let (st, _) = read_state(&mut b).unwrap();
    assert!(st.records.iter().all(|r| r.status == Status::Reverted));
    // A second revert has nothing to do.
    assert!(undo(&mut b, &idle()).unwrap().nothing_selected);
}

#[test]
fn a_failure_half_way_is_reported_and_can_be_reverted() {
    let mut b = backend();
    let before = files(&b);
    let plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], prefs());
    b.files.fail_writes_after(1); // policies.json is written, user.js fails
    let e = run(&mut b, &idle(), &plan).unwrap_err();
    assert!(
        matches!(
            e,
            ApplyError::Partial {
                done: 1,
                total: 2,
                ..
            }
        ),
        "{e}"
    );
    assert!(e.to_string().contains("revert --browser waterfox"));
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.records[0].status, Status::Applied);
    assert_eq!(st.records[1].status, Status::Pending);
    b.files.fail_writes_after(1000); // the disk works again
    undo(&mut b, &idle()).unwrap();
    assert_eq!(files(&b), before);
}

#[test]
fn administrator_rights_are_needed_for_a_machine_install_only() {
    let plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]);
    let mut b = backend();
    b.elevated = false;
    assert!(matches!(
        run(&mut b, &idle(), &plan).unwrap_err(),
        ApplyError::NotElevated
    ));
    assert!(b.events().is_empty());
    // A per-user install (the plan says no administrator is needed) can be written.
    let mut per_user = plan.clone();
    per_user.requires_admin = false;
    assert!(run(&mut b, &idle(), &per_user).is_ok());
    // And reverted, since only files are involved.
    assert!(undo(&mut b, &idle()).is_ok());
}

#[test]
fn other_gecko_browsers_are_refused() {
    let cat = Catalog::embedded().unwrap();
    for id in ["firefox-nightly", "firefox-esr", "icecat"] {
        let mut b = backend();
        let mut plan = plan_of(vec![policy("A", Action::Add, None, json!(1))], prefs());
        plan.browser = id.into();
        let e = apply_with(
            &mut b,
            cat.browser(id).unwrap(),
            &plan,
            "t",
            ApplyOptions {
                sys: Some(&idle()),
                ..ApplyOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::Unsupported(_)), "{id}: {e}");
        assert!(e.to_string().contains("zatím nepodporováno"));
        assert!(b.events().is_empty() && b.storage.state.is_none(), "{id}");
    }
}

#[test]
fn a_gecko_record_of_another_browser_is_never_reverted() {
    let mut b = backend();
    run(
        &mut b,
        &idle(),
        &plan_of(vec![policy("A", Action::Add, None, json!(1))], vec![]),
    )
    .unwrap();
    let mut st = read_state(&mut b).unwrap().0;
    st.records[0].browser = "icecat".into();
    b.storage.state = Some(st.to_json());
    let before = files(&b);
    assert!(matches!(
        undo_all(&mut b).unwrap_err(),
        ApplyError::Unsupported(_)
    ));
    assert_eq!(files(&b), before);
}

fn undo_all(b: &mut MockBackend) -> Result<adapters::apply::RevertOutcome, ApplyError> {
    revert_with(
        b,
        &Selector {
            all: true,
            ..Selector::default()
        },
        ApplyOptions {
            sys: Some(&idle()),
            ..ApplyOptions::default()
        },
    )
}

#[test]
fn the_registry_and_file_records_do_not_get_in_each_others_way() {
    use adapters::apply::RawValue;
    let mut b = backend();
    b.registry
        .seed_value(r"SOFTWARE\Policies\Chromium", "Keep", RawValue::Dword(1));
    let reg_before = b.registry.snapshot();
    run(
        &mut b,
        &idle(),
        &plan_of(vec![policy("A", Action::Add, None, json!(1))], prefs()),
    )
    .unwrap();
    assert_eq!(
        b.registry.snapshot(),
        reg_before,
        "a Gecko apply does not touch the registry"
    );
    undo_all(&mut b).unwrap();
    assert_eq!(b.registry.snapshot(), reg_before);
}

// ---------------------------------------------------------------- prefs.js

const PREFS_ORIGINAL: &str = "// Mozilla User Preferences\n\nuser_pref(\"app.update.auto\", false);\nuser_pref(\"browser.ml.chat.enabled\", true);\nuser_pref(\"browser.startup.page\", 3);\n";

fn three_prefs() -> Vec<PrefOp> {
    vec![
        pref("app.update.auto", json!(true), Action::Add),
        pref("browser.ml.chat.enabled", json!(false), Action::Add),
        pref("browser.zzz.new", json!("blocked"), Action::Add),
    ]
}

/// What starting the browser does to prefs.js: every pref of the user.js block is copied in, in
/// the browser's sorted order, replacing a line that is already there.
fn start_browser(b: &mut MockBackend) {
    let user_js = b.files.text(&user_js_path()).unwrap();
    let mut prefs = b.files.text(&prefs_js_path()).unwrap_or_default();
    for (name, value) in planner::userjs::parse(&user_js).inside {
        if let Some(updated) = adapters::replace_pref(&prefs, &name, &value) {
            prefs = updated;
            continue;
        }
        let line = format!("user_pref({}, {value});\n", json!(name));
        let at = prefs
            .split_inclusive('\n')
            .scan(0, |pos, l| {
                let start = *pos;
                *pos += l.len();
                Some((start, l))
            })
            .find(|(_, l)| {
                planner::userjs::parse_pref(l.trim())
                    .is_some_and(|(n, _)| n.as_str() > name.as_str())
            })
            .map_or(prefs.len(), |(start, _)| start);
        prefs.insert_str(at, &line);
    }
    b.files.seed_file(&prefs_js_path(), &prefs);
}

fn with_prefs_js(original: &str) -> MockBackend {
    let mut b = backend();
    b.files.seed_file(&prefs_js_path(), original);
    b
}

#[test]
fn apply_start_revert_gives_back_the_original_prefs_js() {
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    let before = files(&b);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    // The original value of each of our prefs, or "not set", is in the state.
    let (st, _) = read_state(&mut b).unwrap();
    let recorded = st.records[0].before.clone().unwrap();
    let StoredValue::Json(recorded) = recorded else {
        panic!("{recorded:?}")
    };
    assert_eq!(
        recorded["prefs"],
        json!({"app.update.auto": false, "browser.ml.chat.enabled": true, "browser.zzz.new": null})
    );
    assert!(recorded["prefs_backup"]
        .as_str()
        .unwrap()
        .ends_with("prefs.js"));

    start_browser(&mut b);
    let started = b.files.text(&prefs_js_path()).unwrap();
    assert!(started.contains("user_pref(\"browser.zzz.new\", \"blocked\");"));
    assert!(started.contains("user_pref(\"app.update.auto\", true);"));

    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 3);
    assert!(r.pref_warnings.is_empty(), "{:?}", r.pref_warnings);
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(PREFS_ORIGINAL),
        "prefs.js is byte-identical again"
    );
    assert_eq!(files(&b), before, "user.js is gone, prefs.js as it was");
}

#[test]
fn a_pref_the_user_changed_since_is_left_and_reported() {
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    start_browser(&mut b);
    // The user changes one of our prefs to something else in about:config.
    let prefs = b.files.text(&prefs_js_path()).unwrap();
    let edited = adapters::replace_pref(&prefs, "browser.ml.chat.enabled", &json!(42)).unwrap();
    b.files.seed_file(&prefs_js_path(), &edited);

    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 2);
    assert_eq!(r.pref_warnings.len(), 1);
    assert!(
        r.pref_warnings[0].contains("browser.ml.chat.enabled")
            && r.pref_warnings[0].contains("42")
            && r.pref_warnings[0].contains("left as it is"),
        "{:?}",
        r.pref_warnings
    );
    let now = b.files.text(&prefs_js_path()).unwrap();
    assert_eq!(
        adapters::pref_value(&now, "browser.ml.chat.enabled"),
        Some(json!(42))
    );
    assert_eq!(
        adapters::pref_value(&now, "app.update.auto"),
        Some(json!(false))
    );
    assert_eq!(adapters::pref_value(&now, "browser.zzz.new"), None);
    assert_eq!(
        adapters::pref_value(&now, "browser.startup.page"),
        Some(json!(3))
    );
    assert!(
        b.files.text(&user_js_path()).is_none(),
        "the block is gone regardless"
    );
}

#[test]
fn prefs_the_browser_never_copied_or_that_vanished_are_left_alone() {
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    // The browser never started: prefs.js still has the original values.
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 0);
    assert!(r.pref_warnings.is_empty(), "{:?}", r.pref_warnings);
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(PREFS_ORIGINAL)
    );

    // A pref that was copied and then removed again: nothing to put back, no complaint.
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    start_browser(&mut b);
    let prefs = b.files.text(&prefs_js_path()).unwrap();
    b.files.seed_file(
        &prefs_js_path(),
        &adapters::remove_pref(&prefs, "browser.zzz.new").unwrap(),
    );
    let r = undo(&mut b, &idle()).unwrap();
    assert!(r.pref_warnings.is_empty(), "{:?}", r.pref_warnings);
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(PREFS_ORIGINAL)
    );
}

#[test]
fn without_a_prefs_js_at_apply_time_none_is_created_at_revert() {
    let mut b = backend();
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    let (st, _) = read_state(&mut b).unwrap();
    let StoredValue::Json(before) = st.records[0].before.clone().unwrap() else {
        panic!()
    };
    assert_eq!(before["prefs"], Json::Null, "prefs.js is not tracked");
    start_browser(&mut b);
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 0);
    // The browser made prefs.js itself; it is not ours to touch.
    assert!(b
        .files
        .text(&prefs_js_path())
        .unwrap()
        .contains("browser.zzz.new"));
}

#[test]
fn without_the_prefs_js_backup_prefs_js_is_not_touched() {
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    start_browser(&mut b);
    let started = b.files.text(&prefs_js_path()).unwrap();
    b.storage.file_backups.clear(); // the backups were deleted
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 0);
    assert_eq!(r.pref_warnings.len(), 1);
    assert!(
        r.pref_warnings[0].contains("backup of prefs.js"),
        "{:?}",
        r.pref_warnings
    );
    assert_eq!(b.files.text(&prefs_js_path()), Some(started));
    assert!(
        b.files.text(&user_js_path()).is_none(),
        "the block itself is still reverted"
    );
}

#[test]
fn prefs_js_with_crlf_keeps_its_line_endings() {
    let original = PREFS_ORIGINAL.replace('\n', "\r\n");
    let mut b = with_prefs_js(&original);
    run(&mut b, &idle(), &plan_of(vec![], three_prefs())).unwrap();
    start_browser(&mut b);
    undo(&mut b, &idle()).unwrap();
    // The simulated browser writes LF for the lines it adds; what matters is that the lines that
    // were there keep their CRLF and the added ones are gone again.
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(original.as_str())
    );
}

// ---------------------------------------------------------------- the other browsers

fn browser_of(id: &str) -> Browser {
    Catalog::embedded().unwrap().browser(id).unwrap().clone()
}

fn plan_for(id: &str, policies: Vec<PolicyOp>, prefs: Vec<PrefOp>) -> BrowserPlan {
    let mut plan = plan_of(policies, prefs);
    plan.browser = id.into();
    plan
}

#[test]
fn floorp_and_zen_are_written_like_waterfox() {
    for id in ["floorp", "zen"] {
        let mut b = backend();
        let original = files(&b);
        let plan = plan_for(
            id,
            vec![policy(
                "GenerativeAI",
                Action::Add,
                None,
                json!({"Enabled": false}),
            )],
            prefs(),
        );
        let out = apply_with(
            &mut b,
            &browser_of(id),
            &plan,
            "t",
            ApplyOptions {
                sys: Some(&idle()),
                ..ApplyOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(out.written, 2, "{id}");
        assert!(
            b.files.text(&policies_path()).is_some() && b.files.text(&user_js_path()).is_some()
        );
        let (st, _) = read_state(&mut b).unwrap();
        assert!(st.records.iter().all(|r| r.browser == id));
        let r = revert_with(
            &mut b,
            &Selector {
                browser: Some(id.into()),
                ..Selector::default()
            },
            ApplyOptions {
                sys: Some(&idle()),
                ..ApplyOptions::default()
            },
        )
        .unwrap();
        assert_eq!(r.restored, 2, "{id}");
        assert_eq!(files(&b), original, "{id}");
    }
}

#[test]
fn floorp_and_zen_are_blocked_by_their_own_process_only() {
    for (id, exe, other) in [
        ("floorp", "floorp.exe", "zen.exe"),
        ("zen", "zen.exe", "floorp.exe"),
    ] {
        let plan = plan_for(id, vec![], prefs());
        let mut b = backend();
        let running = FakeSystem::windows().running(exe);
        let e = apply_with(
            &mut b,
            &browser_of(id),
            &plan,
            "t",
            ApplyOptions {
                sys: Some(&running),
                ..ApplyOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::BrowserRunning { .. }), "{id}: {e}");
        let unrelated = FakeSystem::windows().running(other);
        assert!(
            apply_with(
                &mut b,
                &browser_of(id),
                &plan,
                "t",
                ApplyOptions {
                    sys: Some(&unrelated),
                    ..ApplyOptions::default()
                },
            )
            .is_ok(),
            "{id}: another browser running does not matter"
        );
    }
}

#[test]
fn firefox_and_developer_edition_need_their_flag_to_apply_but_not_to_revert() {
    for id in ["firefox", "firefox-dev"] {
        let mut b = backend();
        let before = files(&b);
        let plan = plan_for(id, vec![policy("A", Action::Add, None, json!(1))], prefs());
        let without = ApplyOptions {
            sys: Some(&idle()),
            ..ApplyOptions::default()
        };
        let e = apply_with(&mut b, &browser_of(id), &plan, "t", without).unwrap_err();
        assert!(matches!(e, ApplyError::FirefoxNotConfirmed(_)), "{id}: {e}");
        assert!(e
            .to_string()
            .contains("--i-know-firefox-is-my-daily-browser"));
        assert_eq!(files(&b), before);
        assert!(b.events().is_empty() && b.storage.state.is_none(), "{id}");

        // The Chrome flag does not open Firefox.
        let chrome_flag = ApplyOptions {
            chrome_confirmed: true,
            ..without
        };
        assert!(matches!(
            apply_with(&mut b, &browser_of(id), &plan, "t", chrome_flag).unwrap_err(),
            ApplyError::FirefoxNotConfirmed(_)
        ));

        let with = ApplyOptions {
            firefox_confirmed: true,
            ..without
        };
        apply_with(&mut b, &browser_of(id), &plan, "t", with).unwrap();
        // Reverting what we wrote needs no flag.
        let r = revert_with(
            &mut b,
            &Selector {
                browser: Some(id.into()),
                ..Selector::default()
            },
            without,
        )
        .unwrap();
        assert_eq!(r.restored, 2, "{id}");
        assert_eq!(files(&b), before, "{id}");
    }
}

#[test]
fn a_running_firefox_blocks_user_js_for_firefox_and_the_developer_edition_alike() {
    // Both use firefox.exe, so either running is enough to refuse (conservative on purpose).
    for id in ["firefox", "firefox-dev"] {
        let mut b = backend();
        let running = FakeSystem::windows().running("firefox.exe");
        let e = apply_with(
            &mut b,
            &browser_of(id),
            &plan_for(id, vec![], prefs()),
            "t",
            ApplyOptions {
                sys: Some(&running),
                firefox_confirmed: true,
                ..ApplyOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::BrowserRunning { .. }), "{id}: {e}");
    }
}

#[test]
fn a_pref_the_browser_dropped_is_put_back_with_its_original_value() {
    // Firefox Developer Edition, 2026-11-29: prefs.js had uploadEnabled = false; Browser Forge wrote
    // the same false to user.js and DisableTelemetry to policies.json. The policy makes false the
    // locked default, so the browser dropped the now redundant user value from prefs.js; the
    // revert found no line and left telemetry at the default, true.
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    let before = files(&b);
    let ops = vec![
        pref("app.update.auto", json!(false), Action::Add),
        pref("browser.ml.chat.enabled", json!(false), Action::Add),
    ];
    run(&mut b, &idle(), &plan_of(vec![], ops)).unwrap();
    start_browser(&mut b);
    let prefs = b.files.text(&prefs_js_path()).unwrap();
    let dropped = adapters::remove_pref(&prefs, "app.update.auto").unwrap();
    b.files.seed_file(&prefs_js_path(), &dropped);

    let r = undo(&mut b, &idle()).unwrap();
    assert!(r.pref_warnings.is_empty(), "{:?}", r.pref_warnings);
    assert_eq!(r.prefs_restored, 2, "the dropped pref counts as restored");
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(PREFS_ORIGINAL),
        "the dropped line is back, in its sorted place"
    );
    assert_eq!(files(&b), before);
}

#[test]
fn a_pref_that_was_not_set_before_is_not_added_by_the_revert() {
    let mut b = with_prefs_js(PREFS_ORIGINAL);
    run(
        &mut b,
        &idle(),
        &plan_of(
            vec![],
            vec![pref("browser.zzz.new", json!("x"), Action::Add)],
        ),
    )
    .unwrap();
    // The browser never copied it (or the user reset it): nothing to put back.
    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.prefs_restored, 0);
    assert_eq!(
        b.files.text(&prefs_js_path()).as_deref(),
        Some(PREFS_ORIGINAL)
    );
}

// ------------------------------------------- prefs the browser drops or changes (audit, 0008)
//
// Firefox keeps a user value in prefs.js only while it differs from the default. A policy
// (DisableTelemetry, LibreWolf's own policies.json) or an autoconfig file (librewolf.cfg) can
// change or lock the default, so after a start the browser may have dropped a line Browser Forge
// relies on. The prefs.js revert is the same for every Gecko browser; these run it for each.

const GECKO_WRITABLE: [&str; 6] = [
    "waterfox",
    "floorp",
    "zen",
    "librewolf",
    "firefox",
    "firefox-dev",
];

fn gecko(id: &str) -> Browser {
    Catalog::embedded().unwrap().browser(id).unwrap().clone()
}

fn run_for(
    b: &mut MockBackend,
    id: &str,
    prefs: Vec<PrefOp>,
) -> Result<adapters::apply::ApplyOutcome, ApplyError> {
    let def = gecko(id);
    let mut plan = plan_of(vec![], prefs);
    plan.browser = def.id.clone();
    plan.name = def.name.clone();
    let opts = ApplyOptions {
        sys: Some(&idle()),
        chrome_confirmed: false,
        firefox_confirmed: true,
    };
    apply_with(b, &def, &plan, "0.1.0-test", opts)
}

fn drop_pref(b: &mut MockBackend, name: &str) {
    let text = b.files.text(&prefs_js_path()).unwrap();
    let dropped = adapters::remove_pref(&text, name).unwrap();
    b.files.seed_file(&prefs_js_path(), &dropped);
}

fn set_pref(b: &mut MockBackend, name: &str, value: Json) {
    let text = b.files.text(&prefs_js_path()).unwrap();
    let changed = adapters::replace_pref(&text, name, &value).unwrap();
    b.files.seed_file(&prefs_js_path(), &changed);
}

#[test]
fn every_gecko_browser_gets_back_prefs_the_browser_dropped() {
    for id in GECKO_WRITABLE {
        let mut b = with_prefs_js(PREFS_ORIGINAL);
        let before = files(&b);
        let ops = vec![
            // Same value as before; a policy makes it the locked default, the line is dropped.
            pref("app.update.auto", json!(false), Action::Add),
            // A non-default value before; ours is the default, so the browser drops our line.
            pref("browser.ml.chat.enabled", json!(false), Action::Add),
            // Not set before; copied in by the browser and kept.
            pref("browser.zzz.new", json!("blocked"), Action::Add),
        ];
        run_for(&mut b, id, ops).unwrap_or_else(|e| panic!("{id}: {e}"));
        start_browser(&mut b);
        drop_pref(&mut b, "app.update.auto");
        drop_pref(&mut b, "browser.ml.chat.enabled");

        let r = undo_all(&mut b).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(r.pref_warnings.is_empty(), "{id}: {:?}", r.pref_warnings);
        assert_eq!(r.prefs_restored, 3, "{id}");
        assert_eq!(
            b.files.text(&prefs_js_path()).as_deref(),
            Some(PREFS_ORIGINAL),
            "{id}: prefs.js is byte-identical again"
        );
        assert_eq!(files(&b), before, "{id}");
    }
}

#[test]
fn a_dropped_pref_after_the_last_line_is_appended_with_the_files_line_ending() {
    let original = PREFS_ORIGINAL.replace('\n', "\r\n");
    let mut b = with_prefs_js(&original);
    run_for(
        &mut b,
        "librewolf",
        vec![pref("browser.startup.page", json!(1), Action::Add)],
    )
    .unwrap();
    start_browser(&mut b);
    drop_pref(&mut b, "browser.startup.page"); // the last pref of the file

    let r = undo_all(&mut b).unwrap();
    assert_eq!(r.prefs_restored, 1, "{:?}", r.pref_warnings);
    assert_eq!(b.files.text(&prefs_js_path()), Some(original));
}

#[test]
fn a_pref_a_policy_changed_to_another_value_is_reported_and_left() {
    // Developer Edition, 2026-11-29: dataSubmissionEnabled was not set, Browser Forge wrote false,
    // and after a start with DisableTelemetry prefs.js held true. That may be the user or the
    // browser; Browser Forge cannot tell, so it leaves the value and says so.
    for id in GECKO_WRITABLE {
        let mut b = with_prefs_js(PREFS_ORIGINAL);
        run_for(
            &mut b,
            id,
            vec![pref("browser.zzz.new", json!(false), Action::Add)],
        )
        .unwrap();
        start_browser(&mut b);
        set_pref(&mut b, "browser.zzz.new", json!(true));

        let r = undo_all(&mut b).unwrap();
        assert_eq!(r.prefs_restored, 0, "{id}");
        assert_eq!(r.pref_warnings.len(), 1, "{id}");
        assert!(
            r.pref_warnings[0].contains("browser.zzz.new is true now (Browser Forge wrote false)"),
            "{id}: {:?}",
            r.pref_warnings
        );
        assert!(b
            .files
            .text(&prefs_js_path())
            .unwrap()
            .contains("user_pref(\"browser.zzz.new\", true);"));
    }
}

// ------------------------- a revert that leaves our value on disk; a reverted value that comes back

#[test]
fn a_revert_that_leaves_our_policy_on_disk_keeps_the_record_applied() {
    let mut b = backend();
    let plan = plan_of(
        vec![policy("DisableAppUpdate", Action::Add, None, json!(true))],
        vec![],
    );
    run(&mut b, &idle(), &plan).unwrap();
    let written = b.files.text(&policies_path());
    b.files.ignore_writes_to(&policies_path()); // something keeps putting the file back

    let r = undo(&mut b, &idle()).unwrap();
    assert_eq!(r.still_present.len(), 1, "{r:?}");
    assert!(r.still_present[0].contains("DisableAppUpdate"));
    assert_eq!(b.files.text(&policies_path()), written);
    let (st, _) = read_state(&mut b).unwrap();
    assert_eq!(st.records[0].status, Status::Applied, "not marked reverted");
    assert!(st.records[0].reverted_at.is_none());
}

// ---------------------------------------------------------------- userChrome.css (task 0021)

fn css_plan(snippets: Json) -> BrowserPlan {
    let mut plan = plan_of(vec![], vec![pref("userChrome.css", snippets, Action::Add)]);
    plan.profiles[0].file = Some(planner::USER_CHROME_FILE.into());
    plan
}

fn user_chrome_path() -> PathBuf {
    profile_dir().join("chrome").join("userChrome.css")
}

#[test]
fn user_chrome_css_is_created_with_its_folder_and_removed_again() {
    let mut b = backend();
    let original = files(&b);
    let plan = css_plan(json!([
        "#firefox-view-button { display: none !important; }"
    ]));
    assert_eq!(run(&mut b, &idle(), &plan).unwrap().written, 1);
    let css = b.files.text(&user_chrome_path()).unwrap();
    assert_eq!(
        css,
        "/* BEGIN browser-forge */\n#firefox-view-button { display: none !important; }\n/* END browser-forge */\n"
    );
    assert!(
        b.files.text(&user_js_path()).is_none(),
        "the CSS never goes into user.js"
    );
    // The same plan again: nothing to write.
    assert_eq!(run(&mut b, &idle(), &plan).unwrap().written, 0);
    undo(&mut b, &idle()).unwrap();
    assert_eq!(files(&b), original, "file and chrome folder are gone again");
}

#[test]
fn the_users_own_css_is_kept_and_restored_byte_for_byte() {
    let mut b = backend();
    let own = "/* mine */\r\n#nav-bar { height: 30px; }";
    b.files.seed_dir(&profile_dir().join("chrome"));
    b.files.seed_file(&user_chrome_path(), own);
    let original = files(&b);
    let plan = css_plan(json!(["#alltabs-button { display: none !important; }"]));
    let out = run(&mut b, &idle(), &plan).unwrap();
    assert_eq!(out.backups.len(), 1, "a verbatim copy of the user's file");
    let css = b.files.text(&user_chrome_path()).unwrap();
    assert!(css.starts_with(own), "{css}");
    assert!(
        css.ends_with("/* END browser-forge */\r\n"),
        "the file's own line ends: {css:?}"
    );
    undo(&mut b, &idle()).unwrap();
    assert_eq!(files(&b), original);
}

#[test]
fn user_chrome_css_is_not_written_while_the_browser_runs() {
    let mut b = backend();
    let plan = css_plan(json!(["#alltabs-button { display: none !important; }"]));
    let running = FakeSystem::windows().running("waterfox.exe");
    assert!(run(&mut b, &running, &plan).is_err());
    assert!(b.files.text(&user_chrome_path()).is_none());
}
