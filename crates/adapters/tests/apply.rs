//! The write path against an in-memory registry. Nothing here touches the real machine.

use adapters::apply::{
    apply, apply_with, read_state, revert, ApplyError, ApplyOptions, Backend, MockBackend,
    RawValue, WRITABLE_BROWSERS,
};
use catalog::{Catalog, Json};
use detect::{Hive, InstalledBrowser, Level, Scope};
use planner::{plan, Action, BrowserInput, BrowserPlan, PolicyOp, PolicyScope, Selection};
use serde_json::json;
use state::{Selector, State, Status, StoredValue};
use std::path::PathBuf;

const KEY: &str = r"SOFTWARE\Policies\Chromium";

fn browser(id: &str) -> catalog::Browser {
    Catalog::embedded().unwrap().browser(id).unwrap().clone()
}

fn op(
    name: &str,
    features: &[&str],
    desired: Json,
    existing: Option<Json>,
    result: Json,
    action: Action,
) -> PolicyOp {
    PolicyOp {
        features: features.iter().map(|s| (*s).to_owned()).collect(),
        name: name.into(),
        desired,
        existing,
        result,
        action,
        hive: Some(Hive::LocalMachine),
        level: Some(Level::Mandatory),
    }
}

fn add(name: &str, features: &[&str], value: Json) -> PolicyOp {
    op(name, features, value.clone(), None, value, Action::Add)
}

fn plan_of(browser_id: &str, ops: Vec<PolicyOp>) -> BrowserPlan {
    BrowserPlan {
        browser: browser_id.into(),
        name: browser_id.into(),
        engine: "blink".into(),
        detected: true,
        install: None,
        policy_scope: Some(PolicyScope::Machine),
        requires_admin: true,
        policies: ops,
        policies_json_path: None,
        profiles: Vec::new(),
        skipped: Vec::new(),
        messages: Vec::new(),
        not_applicable: 0,
    }
}

fn run_apply(
    b: &mut MockBackend,
    ops: Vec<PolicyOp>,
) -> Result<adapters::apply::ApplyOutcome, ApplyError> {
    apply(
        b,
        &browser("chromium"),
        &plan_of("chromium", ops),
        "0.1.0-test",
    )
}

fn revert_all(b: &mut MockBackend) -> Result<adapters::apply::RevertOutcome, ApplyError> {
    revert(
        b,
        &Selector {
            all: true,
            ..Selector::default()
        },
    )
}

fn state_of(b: &mut MockBackend) -> State {
    read_state(b).unwrap().0
}

/// A machine that already has unrelated policies of other browsers.
fn backend() -> MockBackend {
    let mut b = MockBackend::new();
    b.registry.seed_key(r"SOFTWARE\Policies");
    b.registry.seed_value(
        r"SOFTWARE\Policies\Google\Chrome",
        "ShowHomeButton",
        RawValue::Dword(1),
    );
    b.registry.seed_value(
        r"SOFTWARE\Policies\Google\Chrome",
        "HomepageLocation",
        RawValue::Str("https://example.org".into()),
    );
    b
}

#[test]
fn apply_then_revert_restores_an_identical_registry() {
    let mut b = backend();
    let original = b.registry.snapshot();
    let out = run_apply(
        &mut b,
        vec![
            add("GeminiSettings", &["ai.assistant"], json!(1)),
            add("HideWebStoreIcon", &["ui.chrome-clutter"], json!(true)),
            add("Text", &["f"], json!("a\\b")),
        ],
    )
    .unwrap();
    assert_eq!(out.written, 3);
    assert_ne!(b.registry.snapshot(), original);
    assert_eq!(
        b.registry.snapshot()[&KEY.to_lowercase()]["geminisettings"],
        RawValue::Dword(1)
    );
    assert_eq!(
        b.registry.snapshot()[&KEY.to_lowercase()]["hidewebstoreicon"],
        RawValue::Dword(1)
    );

    let st = state_of(&mut b);
    assert_eq!(st.records.len(), 3);
    assert!(st.records.iter().all(|r| r.status == Status::Applied
        && r.before.is_none()
        && r.hive == "HKLM"
        && r.browser == "chromium"));
    assert_eq!(
        st.records[0].created_keys,
        [KEY],
        "only the key that did not exist is listed"
    );
    assert!(
        st.records[1].created_keys.is_empty(),
        "created once, by the first record"
    );

    let r = revert_all(&mut b).unwrap();
    assert_eq!((r.restored, r.keys_removed), (3, 1));
    assert_eq!(
        b.registry.snapshot(),
        original,
        "registry is exactly as before, including no leftover key"
    );
    assert!(state_of(&mut b)
        .records
        .iter()
        .all(|r| r.status == Status::Reverted && r.reverted_at.is_some()));
}

#[test]
fn a_key_that_already_existed_is_never_deleted() {
    let mut b = backend();
    b.registry
        .seed_value(&KEY.to_lowercase(), "Unrelated", RawValue::Dword(7));
    let original = b.registry.snapshot();
    run_apply(&mut b, vec![add("GeminiSettings", &["f"], json!(1))]).unwrap();
    assert!(
        state_of(&mut b).records[0].created_keys.is_empty(),
        "case-insensitive: the lower-case key counts as existing"
    );
    let r = revert_all(&mut b).unwrap();
    assert_eq!(r.keys_removed, 0);
    assert_eq!(b.registry.snapshot(), original);
}

#[test]
fn an_existing_value_is_recorded_and_restored_byte_for_byte() {
    let mut b = backend();
    b.registry
        .seed_value(KEY, "ObjP", RawValue::Str(r#"{"a":1}"#.into()));
    b.registry.seed_value(KEY, "Num", RawValue::Dword(5));
    let original = b.registry.snapshot();
    let changed = op(
        "ObjP",
        &["f"],
        json!({"b": 2}),
        Some(json!({"a": 1})),
        json!({"a": 1, "b": 2}),
        Action::Change,
    );
    let num = op(
        "Num",
        &["f"],
        json!(6),
        Some(json!(5)),
        json!(6),
        Action::Change,
    );
    run_apply(&mut b, vec![changed, num]).unwrap();
    assert_eq!(
        b.registry.snapshot()[&KEY.to_lowercase()]["objp"],
        RawValue::Str(r#"{"a":1,"b":2}"#.into())
    );
    let st = state_of(&mut b);
    assert_eq!(
        st.records[0].before,
        Some(StoredValue::String(r#"{"a":1}"#.into())),
        "the old value is in the state"
    );
    assert_eq!(st.records[1].before, Some(StoredValue::Dword(5)));
    assert!(st.records.iter().all(|r| r.created_keys.is_empty()));
    revert_all(&mut b).unwrap();
    assert_eq!(b.registry.snapshot(), original);
}

#[test]
fn list_policies_are_written_as_a_subkey_and_removed_again() {
    let mut b = backend();
    let original = b.registry.snapshot();
    let out = run_apply(&mut b, vec![add("ListP", &["f"], json!(["x", "y"]))]).unwrap();
    assert_eq!(out.written, 2);
    let snap = b.registry.snapshot();
    let list_key = format!(r"{KEY}\ListP").to_lowercase();
    assert_eq!(snap[&list_key]["1"], RawValue::Str("x".into()));
    assert_eq!(snap[&list_key]["2"], RawValue::Str("y".into()));
    let st = state_of(&mut b);
    assert_eq!(
        st.records[0].created_keys,
        [KEY.to_string(), format!(r"{KEY}\ListP")]
    );
    let r = revert_all(&mut b).unwrap();
    assert_eq!(r.keys_removed, 2);
    assert_eq!(b.registry.snapshot(), original);
}

#[test]
fn only_listed_browsers_may_be_written() {
    for id in [
        "ungoogled-chromium",
        "firefox-nightly",
        "firefox-esr",
        "icecat",
    ] {
        let mut b = backend();
        let before = b.registry.snapshot();
        let e = apply(
            &mut b,
            &browser(id),
            &plan_of(id, vec![add("X", &["f"], json!(1))]),
            "t",
        )
        .unwrap_err();
        assert!(
            matches!(e, ApplyError::Unsupported(ref s) if s == id),
            "{id}: {e}"
        );
        assert!(e.to_string().contains("zatím nepodporováno"), "{e}");
        assert!(
            b.events().is_empty() && b.storage.state.is_none() && b.registry.snapshot() == before,
            "{id}: nothing may be touched"
        );
    }
    assert_eq!(
        WRITABLE_BROWSERS,
        [
            "chromium",
            "edge",
            "brave",
            "vivaldi",
            "chrome",
            "waterfox",
            "floorp",
            "zen",
            "librewolf",
            "firefox",
            "firefox-dev"
        ]
    );
}

#[test]
fn a_record_of_another_browser_is_never_reverted() {
    let mut b = backend();
    run_apply(&mut b, vec![add("GeminiSettings", &["f"], json!(1))]).unwrap();
    let mut st = state_of(&mut b);
    st.records[0].browser = "firefox-nightly".into();
    b.storage.state = Some(st.to_json());
    let before = b.registry.snapshot();
    assert!(matches!(
        revert_all(&mut b).unwrap_err(),
        ApplyError::Unsupported(_)
    ));
    assert_eq!(b.registry.snapshot(), before);
}

#[test]
fn administrator_rights_are_required() {
    let mut b = backend();
    b.elevated = false;
    assert!(matches!(
        run_apply(&mut b, vec![add("X", &["f"], json!(1))]).unwrap_err(),
        ApplyError::NotElevated
    ));
    assert!(matches!(
        revert_all(&mut b).unwrap_err(),
        ApplyError::NotElevated
    ));
    assert!(b.events().is_empty());
    assert!(ApplyError::NotElevated
        .to_string()
        .contains("administrator"));
}

#[test]
fn bad_plans_are_refused_before_anything_happens() {
    let mut b = backend();
    let chromium = browser("chromium");

    let mut p = plan_of("chromium", vec![add("X", &["f"], json!(1))]);
    p.detected = false;
    assert!(matches!(
        apply(&mut b, &chromium, &p, "t"),
        Err(ApplyError::NotDetected(_))
    ));

    let mut p = plan_of("chromium", vec![add("X", &["f"], json!(1))]);
    p.policy_scope = Some(PolicyScope::User);
    assert!(matches!(
        apply(&mut b, &chromium, &p, "t"),
        Err(ApplyError::BadPlan(_))
    ));

    let mut hkcu = add("X", &["f"], json!(1));
    hkcu.hive = Some(Hive::CurrentUser);
    assert!(matches!(
        run_apply(&mut b, vec![hkcu]),
        Err(ApplyError::BadPlan(_))
    ));

    let mut rec = add("X", &["f"], json!(1));
    rec.level = Some(Level::Recommended);
    assert!(matches!(
        run_apply(&mut b, vec![rec]),
        Err(ApplyError::BadPlan(_))
    ));

    assert!(matches!(
        apply(&mut b, &chromium, &plan_of("chrome", vec![]), "t"),
        Err(ApplyError::BadPlan(_))
    ));
    assert!(b.events().is_empty());
}

#[test]
fn a_value_that_appeared_after_the_plan_aborts_with_nothing_written() {
    let mut b = backend();
    b.registry
        .seed_value(KEY, "GeminiSettings", RawValue::Dword(0));
    let before = b.registry.snapshot();
    let e = run_apply(
        &mut b,
        vec![
            add("Fine", &["f"], json!(1)),
            add("GeminiSettings", &["f"], json!(1)),
        ],
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::ChangedSincePlan { .. }), "{e}");
    assert!(
        b.events().is_empty(),
        "no backup, no state, no write: {:?}",
        b.events()
    );
    assert_eq!(b.registry.snapshot(), before);
}

#[test]
fn a_value_of_an_unknown_type_is_never_overwritten() {
    let mut b = backend();
    b.registry
        .seed_value(KEY, "Bin", RawValue::Other("REG_BINARY".into()));
    let c = op(
        "Bin",
        &["f"],
        json!(1),
        Some(json!(1)),
        json!(1),
        Action::Change,
    );
    let e = run_apply(&mut b, vec![c]).unwrap_err();
    assert!(
        matches!(e, ApplyError::UnsupportedExisting { ref kind, .. } if kind == "REG_BINARY"),
        "{e}"
    );
    assert!(b.events().is_empty());
}

#[test]
fn backup_comes_first_then_state_then_registry() {
    let mut b = backend();
    b.registry.seed_value(KEY, "Old", RawValue::Dword(255));
    b.registry
        .seed_value(KEY, "OldText", RawValue::Str("a\"b".into()));
    run_apply(&mut b, vec![add("GeminiSettings", &["f"], json!(1))]).unwrap();
    let events = b.events();
    assert!(
        events[0].starts_with("write backup backup-20261124T1000"),
        "{events:?}"
    );
    assert_eq!(
        events[1], "write state",
        "intent is recorded before the first registry write"
    );
    assert!(events[2].starts_with("set "), "{events:?}");
    assert_eq!(events.last().unwrap(), "write state");
    let (name, text) = b.storage.backups[0].clone();
    assert!(name.ends_with("-chromium.reg"), "{name}");
    assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n"));
    assert!(text.contains(&format!("[HKEY_LOCAL_MACHINE\\{KEY}]\r\n")));
    assert!(
        text.contains("\"Old\"=dword:000000ff\r\n") && text.contains("\"OldText\"=\"a\\\"b\"\r\n")
    );
    assert!(
        !text.contains("GeminiSettings"),
        "the backup holds the state before the write"
    );
    assert_eq!(
        state_of(&mut b).records[0].backup.as_deref(),
        Some(name.as_str())
    );
}

#[test]
fn a_key_that_does_not_exist_yet_is_noted_in_the_backup() {
    let mut b = backend();
    run_apply(&mut b, vec![add("GeminiSettings", &["f"], json!(1))]).unwrap();
    assert!(b.storage.backups[0].1.contains(&format!(
        "; key did not exist: HKEY_LOCAL_MACHINE\\{KEY}\r\n"
    )));
}

#[test]
fn if_the_state_cannot_be_saved_the_registry_is_not_touched() {
    let mut b = backend();
    b.storage.fail_state_writes = true;
    let before = b.registry.snapshot();
    let e = run_apply(&mut b, vec![add("GeminiSettings", &["f"], json!(1))]).unwrap_err();
    assert!(matches!(e, ApplyError::Io(_)), "{e}");
    assert_eq!(b.registry.snapshot(), before);
    assert!(
        b.events()
            .iter()
            .all(|e| !e.starts_with("set ") && !e.starts_with("create ")),
        "{:?}",
        b.events()
    );
}

#[test]
fn a_corrupt_state_file_stops_everything() {
    let mut b = backend();
    b.storage.state = Some("{not json".into());
    let before = b.registry.snapshot();
    assert!(matches!(
        run_apply(&mut b, vec![add("X", &["f"], json!(1))]),
        Err(ApplyError::State(_))
    ));
    assert!(matches!(revert_all(&mut b), Err(ApplyError::State(_))));
    assert_eq!(b.registry.snapshot(), before);
    assert_eq!(
        b.storage.state.as_deref(),
        Some("{not json"),
        "the broken file is left alone"
    );
}

#[test]
fn a_half_done_apply_can_be_reverted() {
    let mut b = backend();
    let original = b.registry.snapshot();
    b.registry.fail_sets_after(2);
    let e = run_apply(
        &mut b,
        vec![
            add("A", &["f"], json!(1)),
            add("B", &["f"], json!(2)),
            add("C", &["f"], json!(3)),
            add("D", &["f"], json!(4)),
        ],
    )
    .unwrap_err();
    assert!(
        matches!(
            e,
            ApplyError::Partial {
                done: 2,
                total: 4,
                ..
            }
        ),
        "{e}"
    );
    assert!(
        e.to_string()
            .contains("Run 'browser-forge revert --browser chromium --feature f' to undo"),
        "the hint names the features of this apply, not the whole browser: {e}"
    );
    let st = state_of(&mut b);
    let status: Vec<_> = st.records.iter().map(|r| r.status).collect();
    assert_eq!(
        status,
        [
            Status::Applied,
            Status::Applied,
            Status::Pending,
            Status::Pending
        ]
    );

    let r = revert_by_browser(&mut b);
    assert_eq!(
        (r.restored, r.already_original),
        (2, 2),
        "never-written values are recognised as original"
    );
    assert_eq!(b.registry.snapshot(), original);
}

fn revert_by_browser(b: &mut MockBackend) -> adapters::apply::RevertOutcome {
    revert(
        b,
        &Selector {
            browser: Some("chromium".into()),
            ..Selector::default()
        },
    )
    .unwrap()
}

#[test]
fn a_value_changed_since_the_apply_is_left_alone() {
    let mut b = backend();
    run_apply(
        &mut b,
        vec![add("A", &["f"], json!(1)), add("B", &["f"], json!(2))],
    )
    .unwrap();
    b.registry.seed_value(KEY, "A", RawValue::Dword(99));
    let r = revert_all(&mut b).unwrap();
    assert_eq!(
        (r.restored, r.keys_removed),
        (1, 0),
        "the key still holds the foreign value"
    );
    assert_eq!(r.changed_since, [format!(r"{KEY}\A")]);
    assert_eq!(
        b.registry.snapshot()[&KEY.to_lowercase()]["a"],
        RawValue::Dword(99)
    );
    assert!(!b.registry.snapshot()[&KEY.to_lowercase()].contains_key("b"));
    let st = state_of(&mut b);
    assert_eq!(
        st.records[0].status,
        Status::Applied,
        "still pending a revert"
    );
    assert_eq!(st.records[1].status, Status::Reverted);
}

#[test]
fn revert_by_feature_leaves_shared_settings() {
    let mut b = backend();
    run_apply(
        &mut b,
        vec![
            add("OnlyOne", &["f1"], json!(1)),
            add("Shared", &["f1", "f2"], json!(2)),
            add("OnlyTwo", &["f2"], json!(3)),
        ],
    )
    .unwrap();
    let r = revert(
        &mut b,
        &Selector {
            features: vec!["f1".into()],
            ..Selector::default()
        },
    )
    .unwrap();
    assert_eq!(r.restored, 1);
    assert_eq!(r.shared, [format!(r"{KEY}\Shared")]);
    let snap = b.registry.snapshot();
    let ours = &snap[&KEY.to_lowercase()];
    assert!(
        !ours.contains_key("onlyone")
            && ours.contains_key("shared")
            && ours.contains_key("onlytwo")
    );
    // reverting the second feature too finishes the job
    let r = revert(
        &mut b,
        &Selector {
            features: vec!["f1".into(), "f2".into()],
            ..Selector::default()
        },
    )
    .unwrap();
    assert_eq!((r.restored, r.keys_removed), (2, 1));
    assert!(!b.registry.snapshot().contains_key(&KEY.to_lowercase()));
}

#[test]
fn apply_twice_changes_nothing_the_second_time() {
    let mut b = backend();
    run_apply(&mut b, vec![add("A", &["f"], json!(1))]).unwrap();
    let after_first = b.registry.snapshot();
    let events = b.events().len();
    let out = run_apply(&mut b, vec![add("A", &["f"], json!(1))]).unwrap();
    assert_eq!((out.written, out.unchanged), (0, 1));
    assert_eq!(
        b.events().len(),
        events,
        "no backup, no state write, no registry write"
    );
    assert_eq!(b.registry.snapshot(), after_first);
    assert_eq!(state_of(&mut b).records.len(), 1);
}

#[test]
fn revert_needs_a_selector_and_handles_an_empty_state() {
    let mut b = backend();
    assert!(matches!(
        revert(&mut b, &Selector::default()),
        Err(ApplyError::EmptySelector)
    ));
    let r = revert_all(&mut b).unwrap();
    assert!(r.nothing_selected);
    assert!(
        b.events().iter().all(|e| e == "write state"),
        "{:?}",
        b.events()
    );
}

#[test]
fn unchanged_and_kept_policies_are_not_written() {
    let mut b = backend();
    let keep = op(
        "Kept",
        &["f"],
        json!(1),
        Some(json!(0)),
        json!(0),
        Action::KeepExisting,
    );
    let same = op(
        "Same",
        &["f"],
        json!(1),
        Some(json!(1)),
        json!(1),
        Action::Unchanged,
    );
    let out = run_apply(&mut b, vec![keep, same]).unwrap();
    assert_eq!(out.written, 0);
    assert!(b.events().is_empty());
}

#[test]
fn real_catalog_minimal_preset_round_trips() {
    let cat = Catalog::embedded().unwrap();
    let installed = InstalledBrowser {
        id: "chromium".into(),
        name: "Chromium".into(),
        engine: "blink".into(),
        scope: Scope::User,
        install_dir: PathBuf::from(r"C:\x"),
        exe: PathBuf::from(r"C:\x\chrome.exe"),
        version: Some("1".into()),
        found_via: vec![],
        user_data: None,
        profiles: vec![],
    };
    let input = BrowserInput {
        browser: cat.browser("chromium").unwrap(),
        installed: Some(&installed),
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let p = plan(
        &cat,
        &Selection {
            preset: "minimal".into(),
            ..Selection::default()
        },
        &[input],
    )
    .unwrap();
    let mut b = backend();
    let original = b.registry.snapshot();
    let out = apply(
        &mut b,
        cat.browser("chromium").unwrap(),
        &p.browsers[0],
        "t",
    )
    .unwrap();
    assert!(out.written > 5, "{} values", out.written);
    assert!(
        out.records
            .iter()
            .all(|r| r.features.iter().all(|f| cat.feature(f).is_some())),
        "records carry real feature ids"
    );
    revert_all(&mut b).unwrap();
    assert_eq!(b.registry.snapshot(), original);
    let _ = b.parts();
}

/// Every browser that may be written, with the key its policies go to (from the catalog).
const WRITABLE: [(&str, &str); 4] = [
    ("chromium", r"SOFTWARE\Policies\Chromium"),
    ("edge", r"SOFTWARE\Policies\Microsoft\Edge"),
    ("brave", r"SOFTWARE\Policies\BraveSoftware\Brave"),
    ("chrome", r"SOFTWARE\Policies\Google\Chrome"),
];

fn apply_to(
    id: &str,
    b: &mut MockBackend,
    ops: Vec<PolicyOp>,
) -> Result<adapters::apply::ApplyOutcome, ApplyError> {
    let opts = ApplyOptions {
        chrome_confirmed: true,
        ..ApplyOptions::default()
    };
    apply_with(b, &browser(id), &plan_of(id, ops), "0.1.0-test", opts)
}

#[test]
fn each_writable_browser_round_trips_on_its_own_key() {
    for (id, key) in WRITABLE {
        let mut b = MockBackend::new();
        // Other vendors' policies, and the shared parent key of Edge, already exist.
        b.registry.seed_key(r"SOFTWARE\Policies");
        b.registry.seed_value(
            r"SOFTWARE\Policies\Microsoft",
            "SomethingElse",
            RawValue::Dword(3),
        );
        if id != "chrome" {
            b.registry.seed_value(
                r"SOFTWARE\Policies\Google\Chrome",
                "Untouched",
                RawValue::Dword(4),
            );
        }
        let original = b.registry.snapshot();
        let out = apply_to(
            id,
            &mut b,
            vec![
                add("A", &["f1"], json!(1)),
                add("Text", &["f2"], json!("x")),
                add("ListP", &["f3"], json!(["a", "b"])),
            ],
        )
        .unwrap();
        assert_eq!(out.written, 4, "{id}");
        let snap = b.registry.snapshot();
        assert_eq!(
            snap[&key.to_lowercase()]["a"],
            RawValue::Dword(1),
            "{id}: written below {key}"
        );
        assert_eq!(
            snap[&format!(r"{key}\ListP").to_lowercase()]["2"],
            RawValue::Str("b".into())
        );
        let st = state_of(&mut b);
        assert!(
            st.records
                .iter()
                .all(|r| r.browser == id && r.key.starts_with(key) && r.status == Status::Applied),
            "{id}"
        );
        assert_eq!(
            st.records[0].created_keys.last().map(String::as_str),
            Some(key),
            "{id}: only the Edge/Brave key itself is new, not Microsoft"
        );
        assert!(
            b.storage.backups[0].0.ends_with(&format!("-{id}.reg")),
            "{id}: {}",
            b.storage.backups[0].0
        );

        let r = revert(
            &mut b,
            &Selector {
                browser: Some(id.into()),
                ..Selector::default()
            },
        )
        .unwrap();
        assert_eq!(r.restored, 4, "{id}");
        assert_eq!(
            b.registry.snapshot(),
            original,
            "{id}: registry identical to the original"
        );
    }
}

#[test]
fn reverting_one_browser_leaves_the_other_alone() {
    let mut b = backend();
    for (id, _) in WRITABLE {
        apply_to(id, &mut b, vec![add("A", &["f"], json!(1))]).unwrap();
    }
    let after_all = b.registry.snapshot();
    revert(
        &mut b,
        &Selector {
            browser: Some("edge".into()),
            ..Selector::default()
        },
    )
    .unwrap();
    let snap = b.registry.snapshot();
    assert!(!snap.contains_key(&r"SOFTWARE\Policies\Microsoft\Edge".to_lowercase()));
    assert!(
        snap.contains_key(&r"SOFTWARE\Policies\Chromium".to_lowercase())
            && snap.contains_key(&r"SOFTWARE\Policies\BraveSoftware\Brave".to_lowercase())
    );
    assert_ne!(snap, after_all);
    revert_all(&mut b).unwrap();
    assert!(!b
        .registry
        .snapshot()
        .contains_key(&r"SOFTWARE\Policies\Chromium".to_lowercase()));
}

#[test]
fn existing_values_are_kept_for_every_writable_browser() {
    for (id, key) in WRITABLE {
        let mut b = backend();
        b.registry.seed_value(key, "Mine", RawValue::Dword(7));
        b.registry
            .seed_value(key, "ObjP", RawValue::Str(r#"{"a":1}"#.into()));
        let original = b.registry.snapshot();
        let change = op(
            "ObjP",
            &["f"],
            json!({"b": 2}),
            Some(json!({"a": 1})),
            json!({"a": 1, "b": 2}),
            Action::Change,
        );
        apply_to(id, &mut b, vec![change, add("New", &["f"], json!(1))]).unwrap();
        let st = state_of(&mut b);
        assert_eq!(
            st.records[0].before,
            Some(StoredValue::String(r#"{"a":1}"#.into())),
            "{id}"
        );
        assert!(
            st.records.iter().all(|r| r.created_keys.is_empty()),
            "{id}: the key already existed"
        );
        revert_all(&mut b).unwrap();
        assert_eq!(b.registry.snapshot(), original, "{id}");
    }
}

#[test]
fn the_real_catalog_minimal_preset_round_trips_for_every_writable_browser() {
    let cat = Catalog::embedded().unwrap();
    for (id, key) in WRITABLE {
        let def = cat.browser(id).unwrap();
        let installed = InstalledBrowser {
            id: id.into(),
            name: def.name.clone(),
            engine: "blink".into(),
            scope: Scope::Machine,
            install_dir: PathBuf::from(r"C:\x"),
            exe: PathBuf::from(r"C:\x\b.exe"),
            version: Some("1".into()),
            found_via: vec![],
            user_data: None,
            profiles: vec![],
        };
        let input = BrowserInput {
            browser: def,
            installed: Some(&installed),
            scope: PolicyScope::Machine,
            chromium_policies: &[],
            gecko: None,
            profiles: &[],
            local_state: None,
        };
        let p = plan(
            &cat,
            &Selection {
                preset: "minimal".into(),
                ..Selection::default()
            },
            &[input],
        )
        .unwrap();
        let mut b = backend();
        let original = b.registry.snapshot();
        let opts = ApplyOptions {
            chrome_confirmed: true,
            ..ApplyOptions::default()
        };
        let out = apply_with(&mut b, def, &p.browsers[0], "t", opts).unwrap();
        assert!(out.written >= 5, "{id}: {} values", out.written);
        assert!(
            b.registry.snapshot().contains_key(&key.to_lowercase()),
            "{id}"
        );
        revert_all(&mut b).unwrap();
        assert_eq!(b.registry.snapshot(), original, "{id}");
    }
}

#[test]
fn chrome_needs_the_flag_and_nothing_is_touched_without_it() {
    let mut b = backend();
    let before = b.registry.snapshot();
    let plan = plan_of("chrome", vec![add("A", &["f"], json!(1))]);
    let e = apply(&mut b, &browser("chrome"), &plan, "t").unwrap_err();
    assert!(matches!(e, ApplyError::ChromeNotConfirmed), "{e}");
    assert!(e
        .to_string()
        .contains("--i-know-chrome-is-my-daily-browser"));
    let e = apply_with(
        &mut b,
        &browser("chrome"),
        &plan,
        "t",
        ApplyOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::ChromeNotConfirmed));
    assert!(b.events().is_empty() && b.storage.state.is_none() && b.registry.snapshot() == before);
    assert_eq!(
        adapters::apply::CHROME_FLAG,
        "--i-know-chrome-is-my-daily-browser"
    );

    // The flag opens only Chrome; it does not let anything else through.
    let opts = ApplyOptions {
        chrome_confirmed: true,
        ..ApplyOptions::default()
    };
    for id in ["ungoogled-chromium", "icecat", "firefox-nightly"] {
        let p = plan_of(id, vec![add("A", &["f"], json!(1))]);
        let e = apply_with(&mut b, &browser(id), &p, "t", opts).unwrap_err();
        assert!(matches!(e, ApplyError::Unsupported(_)), "{id}");
    }
    assert!(b.events().is_empty());
}

#[test]
fn chrome_can_be_reverted_without_the_flag() {
    let mut b = backend();
    let original = b.registry.snapshot();
    apply_to("chrome", &mut b, vec![add("A", &["f"], json!(1))]).unwrap();
    assert!(b.registry.snapshot()[r"software\policies\google\chrome"].contains_key("a"));
    // `revert` takes no options: putting back what we wrote is never gated.
    revert(
        &mut b,
        &Selector {
            browser: Some("chrome".into()),
            ..Selector::default()
        },
    )
    .unwrap();
    assert_eq!(b.registry.snapshot(), original);
}

/// The window's "switch an applied feature off" (task 0021): a setting the switched-off feature
/// shares with a feature that stays on is left as it is; when both go off it is restored.
#[test]
fn switching_one_of_two_features_off_keeps_their_shared_setting() {
    let mut b = backend();
    let original = b.registry.snapshot();
    let both = ["hard.https-strict", "security.https-only"];
    run_apply(
        &mut b,
        vec![add("HttpsOnlyMode", &both, json!("force_enabled"))],
    )
    .unwrap();
    let off = |features: &[&str]| Selector {
        features: features.iter().map(|s| (*s).to_owned()).collect(),
        browser: Some("chromium".into()),
        all: false,
    };
    revert(&mut b, &off(&["security.https-only"])).unwrap();
    assert_eq!(
        b.registry.snapshot()[&KEY.to_lowercase()]["httpsonlymode"],
        RawValue::Str("force_enabled".into()),
        "hard.https-strict still needs it"
    );
    // The window then writes what stays on: nothing new.
    let out = run_apply(
        &mut b,
        vec![op(
            "HttpsOnlyMode",
            &["hard.https-strict"],
            json!("force_enabled"),
            Some(json!("force_enabled")),
            json!("force_enabled"),
            Action::Unchanged,
        )],
    )
    .unwrap();
    assert_eq!(out.written, 0);
    revert(&mut b, &off(&both)).unwrap();
    assert_eq!(b.registry.snapshot(), original, "both off: restored");
}
