//! `check` end to end: exit code and report, with a fake machine and a mock state file.

use adapters::apply::{MockBackend, Storage};
use browser_forge_cli::run_with;
use detect::testing::FakeSystem;
use detect::Hive;
use state::{Record, State, Status, StoredValue};
use std::io::Cursor;

const KEY: &str = r"SOFTWARE\Policies\Microsoft\Edge";

fn record(browser: &str, name: &str, value: u32) -> Record {
    Record {
        time: "2026-11-26T12:00:00Z".into(),
        tool_version: "test".into(),
        browser: browser.into(),
        hive: "HKLM".into(),
        key: KEY.into(),
        name: name.into(),
        features: vec!["f.one".into()],
        before: None,
        after: StoredValue::Dword(value),
        created_keys: Vec::new(),
        status: Status::Applied,
        reverted_at: None,
        backup: None,
        process: None,
    }
}

fn backend() -> MockBackend {
    let mut b = MockBackend::new();
    let st = State {
        version: 1,
        records: vec![record("edge", "A", 1), record("brave", "B", 0)],
    };
    b.storage.write_state(&st.to_json()).unwrap();
    b
}

fn check(args: &[&str], sys: &FakeSystem) -> (i32, String) {
    let mut b = backend();
    let writes_before = b.events().len();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut argv = vec!["browser-forge", "check"];
    argv.extend_from_slice(args);
    let mut stdin = Cursor::new(Vec::new());
    let code = run_with(argv, sys, &mut b, &mut stdin, false, &mut out, &mut err);
    assert!(err.is_empty(), "{}", String::from_utf8_lossy(&err));
    assert_eq!(b.events().len(), writes_before, "check reads only");
    (code, String::from_utf8(out).unwrap())
}

fn machine(a: u32, b: u32) -> FakeSystem {
    FakeSystem::windows()
        .reg_dword(Hive::LocalMachine, KEY, "A", a)
        .reg_dword(Hive::LocalMachine, KEY, "B", b)
}

#[test]
fn nothing_drifted_exits_zero() {
    let (code, out) = check(&[], &machine(1, 0));
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("edge: 1 checked, 1 as written, 0 drifted"),
        "{out}"
    );
    assert!(out.contains("Summary: 2 checked, 2 as written"), "{out}");
}

#[test]
fn a_value_an_update_brought_back_is_reported_with_exit_code_3() {
    // Edge's A went back to 0 and Brave's B vanished.
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "A", 0);
    let (code, out) = check(&[], &sys);
    assert_eq!(code, 3, "{out}");
    assert!(
        out.contains("CHANGED HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge\\A"),
        "{out}"
    );
    assert!(out.contains("expected 1, found 0"), "{out}");
    assert!(out.contains("MISSING"), "{out}");
    assert!(out.contains("1 changed, 1 missing"), "{out}");
    assert!(out.contains("apply"), "{out}");
}

#[test]
fn a_browser_can_be_picked_and_json_is_available() {
    let sys = FakeSystem::windows().reg_dword(Hive::LocalMachine, KEY, "A", 0);
    let (code, out) = check(&["--browser", "brave"], &sys);
    assert_eq!(code, 3);
    assert!(!out.contains("edge:"), "{out}");
    let (code, json) = check(&["--json"], &machine(0, 0));
    assert_eq!(code, 3);
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["checked"], 2);
    assert_eq!(doc["drifted"], 1);
    assert_eq!(doc["findings"][0]["status"], "CHANGED");
}

#[test]
fn an_empty_state_has_nothing_to_check() {
    let mut b = MockBackend::new();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut stdin = Cursor::new(Vec::new());
    let code = run_with(
        ["browser-forge", "check"],
        &FakeSystem::windows(),
        &mut b,
        &mut stdin,
        false,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    assert!(String::from_utf8(out).unwrap().contains("nothing to check"));
}

/// The Floorp case (2026-11-25): policies.json was reverted, then a staged browser update that
/// had copied the install directory before the revert put our file back.
#[test]
fn a_reverted_policy_that_came_back_is_drift() {
    let path = r"C:\Program Files\Ablaze Floorp\distribution\policies.json";
    let mut reverted = Record {
        browser: "floorp".into(),
        hive: state::FILE_HIVE.into(),
        key: path.into(),
        name: "DisableAppUpdate".into(),
        after: StoredValue::Json(serde_json::json!(true)),
        status: Status::Reverted,
        reverted_at: Some("2026-11-25T19:28:52Z".into()),
        ..record("floorp", "x", 0)
    };
    reverted.features = vec!["f.updates".into()];
    let mut b = MockBackend::new();
    let st = State {
        version: 1,
        records: vec![reverted.clone()],
    };
    b.storage.write_state(&st.to_json()).unwrap();
    let run_check = |b: &mut MockBackend, sys: &FakeSystem| {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut stdin = Cursor::new(Vec::new());
        let code = run_with(
            vec!["browser-forge", "check"],
            sys,
            b,
            &mut stdin,
            false,
            &mut out,
            &mut err,
        );
        (code, String::from_utf8(out).unwrap())
    };

    let back = FakeSystem::windows().file(path, r#"{"policies":{"DisableAppUpdate":true}}"#);
    let (code, out) = run_check(&mut b, &back);
    assert_eq!(code, 3, "{out}");
    assert!(
        out.contains("CAME BACK")
            && out.contains("DisableAppUpdate")
            && out.contains("reverted 2026-11-25T19:28:52Z"),
        "{out}"
    );
    assert!(out.contains("1 reverted value(s) came back"), "{out}");

    // Gone again (or never back): nothing to report.
    let (code, out) = run_check(&mut b, &FakeSystem::windows());
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Nothing is applied"), "{out}");
}
