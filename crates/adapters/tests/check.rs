//! The drift check against a fake machine: each kind of record, intact and drifted.

use adapters::check::{check, Drift, Finding};
use detect::testing::FakeSystem;
use detect::Hive;
use serde_json::json;
use shortcut::sha256_hex;
use state::{Record, State, Status, StoredValue, FILE_HIVE};

fn record(hive: &str, key: &str, name: &str, after: StoredValue) -> Record {
    Record {
        time: "2026-11-26T12:00:00Z".into(),
        tool_version: "test".into(),
        browser: "b".into(),
        hive: hive.into(),
        key: key.into(),
        name: name.into(),
        features: vec!["f.one".into()],
        before: None,
        after,
        created_keys: Vec::new(),
        status: Status::Applied,
        reverted_at: None,
        backup: None,
        process: None,
    }
}

fn state(records: Vec<Record>) -> State {
    State {
        version: 3,
        records,
    }
}

fn one(r: Record, sys: &FakeSystem) -> Finding {
    let mut f = check(&state(vec![r]), sys);
    assert_eq!(f.len(), 1);
    f.remove(0)
}

const KEY: &str = r"SOFTWARE\Policies\Test";

#[test]
fn registry_values() {
    let dword = || record("HKLM", KEY, "P", StoredValue::Dword(1));
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "P", 1);
    assert_eq!(one(dword(), &sys).drift, Drift::Intact);
    // Registry names are case-insensitive.
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "p", 1);
    assert_eq!(one(dword(), &sys).drift, Drift::Intact);
    // An update brought another value back.
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "P", 0);
    let f = one(dword(), &sys);
    assert_eq!((f.drift, f.found.as_str()), (Drift::Changed, "0"));
    // A string where a number was written.
    let sys = FakeSystem::windows().reg_str(Hive::LocalMachine, KEY, "P", "1");
    assert_eq!(one(dword(), &sys).drift, Drift::Changed);
    // The value, or the whole key, is gone.
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "Other", 1);
    assert_eq!(one(dword(), &sys).drift, Drift::Missing);
    assert_eq!(one(dword(), &FakeSystem::windows()).drift, Drift::Missing);
    let s = record("HKLM", KEY, "S", StoredValue::String("x".into()));
    let sys = FakeSystem::windows().reg_str(Hive::LocalMachine, KEY, "S", "x");
    assert_eq!(one(s, &sys).drift, Drift::Intact);
}

#[test]
fn only_applied_records_are_checked() {
    let r = record("HKLM", KEY, "P", StoredValue::Dword(1));
    let mut reverted = r.clone();
    reverted.status = Status::Reverted;
    let mut pending = r.clone();
    pending.status = Status::Pending;
    let found = check(&state(vec![reverted, pending]), &FakeSystem::windows());
    assert!(found.is_empty());
    assert_eq!(check(&state(vec![r]), &FakeSystem::windows()).len(), 1);
}

#[test]
fn policies_json() {
    let path = r"C:\Program Files\Waterfox\distribution\policies.json";
    let r = || {
        record(
            FILE_HIVE,
            path,
            "GenerativeAI",
            StoredValue::Json(json!({"Enabled": false})),
        )
    };
    let with = |text: &str| FakeSystem::windows().file(path, text);
    assert_eq!(
        one(
            r(),
            &with(r#"{"policies":{"GenerativeAI":{"Enabled":false}}}"#)
        )
        .drift,
        Drift::Intact
    );
    let f = one(
        r(),
        &with(r#"{"policies":{"GenerativeAI":{"Enabled":true}}}"#),
    );
    assert_eq!(f.drift, Drift::Changed);
    assert!(f.found.contains("true"), "{}", f.found);
    assert_eq!(one(r(), &with(r#"{"policies":{}}"#)).drift, Drift::Missing);
    let gone = one(r(), &FakeSystem::windows());
    assert_eq!(gone.drift, Drift::Missing);
    assert!(gone.found.contains("update or reinstall"), "{}", gone.found);
    assert_eq!(one(r(), &with("{ nope")).drift, Drift::Unreadable);
}

#[test]
fn user_js_block() {
    let path = r"C:\Profiles\abc\user.js";
    let block = "// BEGIN browser-forge\nuser_pref(\"a\", true);\n// END browser-forge\n";
    let r = || {
        record(
            FILE_HIVE,
            path,
            "user.js block",
            StoredValue::Json(json!({"block": block, "separator": "", "prefs": {}})),
        )
    };
    let with = |text: &str| FakeSystem::windows().file(path, text);
    assert_eq!(
        one(r(), &with(&format!("user_pref(\"x\", 1);\n{block}"))).drift,
        Drift::Intact
    );
    let edited = block.replace("true", "false");
    assert_eq!(one(r(), &with(&edited)).drift, Drift::Changed);
    assert_eq!(
        one(r(), &with("user_pref(\"x\", 1);\n")).drift,
        Drift::Missing
    );
    assert_eq!(one(r(), &FakeSystem::windows()).drift, Drift::Missing);
}

#[test]
fn chromium_preferences_keys() {
    let path = r"C:\Users\t\Edge\User Data\Default\Preferences";
    let r = || {
        record(
            FILE_HIVE,
            path,
            "prefs:edge.vertical_tabs.opened",
            StoredValue::Json(json!(true)),
        )
    };
    let with = |text: &str| FakeSystem::windows().file(path, text);
    let on = r#"{"edge":{"vertical_tabs":{"opened":true}}}"#;
    assert_eq!(one(r(), &with(on)).drift, Drift::Intact);
    // The browser changed it, or the profile was reset.
    assert_eq!(
        one(r(), &with(r#"{"edge":{"vertical_tabs":{"opened":false}}}"#)).drift,
        Drift::Changed
    );
    assert_eq!(one(r(), &with(r#"{"edge":{}}"#)).drift, Drift::Missing);
    assert_eq!(one(r(), &FakeSystem::windows()).drift, Drift::Missing);
    assert_eq!(one(r(), &with("garbage")).drift, Drift::Unreadable);
}

#[test]
fn shortcuts_by_hash() {
    let path = r"C:\Users\t\Desktop\Browser.lnk";
    let written: &[u8] = b"the shortcut as Browser Forge wrote it";
    let r = || {
        record(
            FILE_HIVE,
            path,
            "shortcut",
            StoredValue::Json(json!({"sha256": sha256_hex(written)})),
        )
    };
    let sys = FakeSystem::windows().file_bytes(path, written);
    assert_eq!(one(r(), &sys).drift, Drift::Intact);
    // The installer rewrote it after an update.
    let sys = FakeSystem::windows().file_bytes(path, b"a fresh shortcut from the installer");
    assert_eq!(one(r(), &sys).drift, Drift::Changed);
    assert_eq!(one(r(), &FakeSystem::windows()).drift, Drift::Missing);
}
