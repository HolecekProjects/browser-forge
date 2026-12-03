use state::{Record, Selector, State, StateError, Status, StoredValue, FILE_HIVE};

fn record(browser: &str, name: &str, features: &[&str], status: Status) -> Record {
    Record {
        time: "2026-11-24T10:00:00Z".into(),
        tool_version: "0.1.0".into(),
        browser: browser.into(),
        hive: "HKLM".into(),
        key: r"SOFTWARE\Policies\Chromium".into(),
        name: name.into(),
        features: features.iter().map(|s| (*s).to_owned()).collect(),
        before: None,
        after: StoredValue::Dword(1),
        created_keys: vec![],
        status,
        reverted_at: None,
        backup: None,
        process: None,
    }
}

fn state(records: Vec<Record>) -> State {
    State {
        version: 1,
        records,
    }
}

#[test]
fn round_trip_keeps_everything() {
    let mut r = record("chromium", "A", &["ai.assistant"], Status::Applied);
    r.before = Some(StoredValue::String("old".into()));
    r.created_keys = vec![r"SOFTWARE\Policies\Chromium".into()];
    r.backup = Some("backup-1.reg".into());
    let original = state(vec![r]);
    let text = original.to_json();
    assert!(text.ends_with('\n') && text.contains("\"before\"") && text.contains("\"dword\""));
    assert_eq!(State::parse(&text).unwrap(), original);
}

#[test]
fn json_layout_is_stable() {
    let text = state(vec![record("chromium", "A", &["f"], Status::Pending)]).to_json();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(
        v["records"][0]["after"],
        serde_json::json!({"type": "dword", "value": 1})
    );
    assert_eq!(
        v["records"][0]["before"],
        serde_json::Value::Null,
        "absent is null, not missing"
    );
    assert_eq!(v["records"][0]["status"], "pending");
}

#[test]
fn bad_input_is_an_error() {
    assert!(matches!(State::parse("{oops"), Err(StateError::Invalid(_))));
    assert!(matches!(
        State::parse(r#"{"version":99,"records":[]}"#),
        Err(StateError::TooNew(99))
    ));
    assert!(State::parse("").is_err());
}

#[test]
fn selection_all_browser_and_feature() {
    let s = state(vec![
        record("chromium", "A", &["f1"], Status::Applied),
        record("chromium", "B", &["f2"], Status::Applied),
        record("chromium", "C", &["f1", "f2"], Status::Applied),
        record("chromium", "D", &["f1"], Status::Reverted),
        record("other", "E", &["f1"], Status::Applied),
    ]);
    let names = |idx: &[usize]| {
        idx.iter()
            .map(|i| s.records[*i].name.clone())
            .collect::<Vec<_>>()
    };

    let all = s.select_for_revert(&Selector {
        all: true,
        ..Selector::default()
    });
    assert_eq!(
        names(&all.chosen),
        ["E", "C", "B", "A"],
        "latest first, reverted records skipped"
    );

    let browser = s.select_for_revert(&Selector {
        browser: Some("chromium".into()),
        ..Selector::default()
    });
    assert_eq!(names(&browser.chosen), ["C", "B", "A"]);

    let f1 = s.select_for_revert(&Selector {
        features: vec!["f1".into()],
        ..Selector::default()
    });
    assert_eq!(names(&f1.chosen), ["E", "A"]);
    assert_eq!(
        names(&f1.shared),
        ["C"],
        "C also belongs to f2, so it is not reverted by f1 alone"
    );

    let both = s.select_for_revert(&Selector {
        features: vec!["f1".into(), "f2".into()],
        browser: Some("chromium".into()),
        all: false,
    });
    assert_eq!(names(&both.chosen), ["C", "B", "A"]);
    assert!(both.shared.is_empty());
}

#[test]
fn empty_selector_selects_nothing() {
    let s = state(vec![record("chromium", "A", &["f"], Status::Applied)]);
    let sel = Selector::default();
    assert!(sel.is_empty());
    assert!(s.select_for_revert(&sel).chosen.is_empty());
    assert_eq!(s.active().count(), 1);
}

/// Six records copied from the real `%LOCALAPPDATA%\browser-forge\state.json` of the machine this
/// was developed on (version 1, written before file records and JSON values existed).
const REAL_V1_STATE: &str = include_str!("fixtures/state-v1-real.json");

#[test]
fn a_state_file_written_by_the_first_version_still_loads() {
    let st = State::parse(REAL_V1_STATE).expect("the old format must keep loading");
    assert_eq!(st.version, 1);
    assert_eq!(st.records.len(), 6);
    assert!(st.records.iter().all(|r| r.hive == "HKLM" && !r.is_file()));
    assert!(st.records.iter().all(|r| r.process.is_none()));
    assert!(st
        .records
        .iter()
        .any(|r| matches!(r.after, StoredValue::String(_))));
    assert!(st.records.iter().any(|r| r.status == Status::Applied));
    assert!(st.records.iter().any(|r| r.status == Status::Reverted));
}

#[test]
fn an_old_state_is_rewritten_as_version_1_unless_it_needs_more() {
    let old = State::parse(REAL_V1_STATE).unwrap();
    let again = State::parse(&old.to_json()).unwrap();
    assert_eq!(again, old, "load and save loses nothing");
    assert!(old.to_json().contains("\"version\": 1"));
    assert!(
        !old.to_json().contains("process"),
        "the new field is not written when empty"
    );
}

#[test]
fn file_records_and_json_values_make_a_version_2_file() {
    let mut st = State::parse(REAL_V1_STATE).unwrap();
    let mut r = record(
        "waterfox",
        "GenerativeAI",
        &["ai.assistant"],
        Status::Applied,
    );
    r.hive = FILE_HIVE.into();
    r.key = "C:/Program Files/Waterfox/distribution/policies.json".into();
    r.before = Some(StoredValue::Json(serde_json::json!({"Enabled": true})));
    r.after = StoredValue::Json(serde_json::json!({"Enabled": false}));
    r.process = Some("waterfox.exe".into());
    st.records.push(r.clone());
    let text = st.to_json();
    assert!(text.contains("\"version\": 2") && text.contains("\"json\""));
    let back = State::parse(&text).unwrap();
    assert_eq!(back.version, 2);
    assert_eq!(back.records.last().unwrap(), &r);
    assert!(back.records.last().unwrap().is_file());
    // The old records are untouched by the upgrade.
    assert_eq!(
        back.records[..6],
        State::parse(REAL_V1_STATE).unwrap().records[..]
    );
}

#[test]
fn a_state_from_the_future_is_still_refused() {
    let text = REAL_V1_STATE.replacen("\"version\": 1", "\"version\": 4", 1);
    assert!(matches!(State::parse(&text), Err(StateError::TooNew(4))));
}
