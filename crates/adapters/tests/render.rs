//! Rendering is pure: these tests compare produced data and text with expected values.

use adapters::{
    policy_key, registry_entries, render_policies_json, render_reg_file, render_user_js,
    render_user_js_block, RegData,
};
use catalog::{Catalog, Json};
use detect::{Hive, Level};
use planner::{plan, Action, BrowserInput, BrowserPlan, PolicyOp, PolicyScope, PrefOp, Selection};
use serde_json::json;

fn op(name: &str, result: Json, action: Action, hive: Hive) -> PolicyOp {
    PolicyOp {
        features: vec!["f".into()],
        name: name.into(),
        desired: result.clone(),
        existing: None,
        result,
        action,
        hive: Some(hive),
        level: Some(Level::Mandatory),
    }
}

fn empty_plan(policies: Vec<PolicyOp>) -> BrowserPlan {
    BrowserPlan {
        browser: "chrome".into(),
        name: "Chrome".into(),
        engine: "blink".into(),
        detected: true,
        install: None,
        policy_scope: Some(PolicyScope::Machine),
        requires_admin: true,
        policies,
        policies_json_path: None,
        profiles: Vec::new(),
        skipped: Vec::new(),
        messages: Vec::new(),
        not_applicable: 0,
    }
}

fn chrome() -> catalog::Browser {
    Catalog::embedded()
        .unwrap()
        .browser("chrome")
        .unwrap()
        .clone()
}

#[test]
fn value_encoding_follows_chromium() {
    let p = empty_plan(vec![
        op("Bool", json!(true), Action::Add, Hive::LocalMachine),
        op("Int", json!(7), Action::Add, Hive::LocalMachine),
        op(
            "Text",
            json!("a\\b \"q\""),
            Action::Change,
            Hive::LocalMachine,
        ),
        op("List", json!(["x", "y"]), Action::Add, Hive::LocalMachine),
        op("Dict", json!({"k": [1]}), Action::Add, Hive::CurrentUser),
        op("Negative", json!(-1), Action::Add, Hive::LocalMachine),
        op("Same", json!(1), Action::Unchanged, Hive::LocalMachine),
        op("Kept", json!(1), Action::KeepExisting, Hive::LocalMachine),
    ]);
    let entries = registry_entries(&chrome(), &p);
    let key = r"SOFTWARE\Policies\Google\Chrome";
    let find = |name: &str| {
        entries
            .iter()
            .filter(|e| e.name == name)
            .map(|e| (e.hive, e.key.clone(), e.data.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        find("Bool"),
        [(Hive::LocalMachine, key.into(), RegData::Dword(1))]
    );
    assert_eq!(
        find("Int"),
        [(Hive::LocalMachine, key.into(), RegData::Dword(7))]
    );
    assert_eq!(
        find("Text"),
        [(
            Hive::LocalMachine,
            key.into(),
            RegData::String("a\\b \"q\"".into())
        )]
    );
    assert_eq!(
        find("Dict"),
        [(
            Hive::CurrentUser,
            key.into(),
            RegData::String(r#"{"k":[1]}"#.into())
        )]
    );
    assert_eq!(
        find("Negative")[0].2,
        RegData::String("-1".into()),
        "DWORD is unsigned"
    );
    let list_key = format!(r"{key}\List");
    assert_eq!(find("1")[0].1, list_key);
    assert_eq!(find("2")[0].2, RegData::String("y".into()));
    assert!(
        find("Same").is_empty() && find("Kept").is_empty(),
        "only add / change are rendered"
    );
}

#[test]
fn reg_file_golden() {
    let p = empty_plan(vec![
        op("Bool", json!(true), Action::Add, Hive::LocalMachine),
        op("Text", json!("a\\b \"q\""), Action::Add, Hive::LocalMachine),
        op("List", json!(["x"]), Action::Add, Hive::LocalMachine),
        op("Big", json!(255), Action::Add, Hive::CurrentUser),
    ]);
    let text = render_reg_file(&registry_entries(&chrome(), &p));
    let expected = "Windows Registry Editor Version 5.00\r\n\
\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Policies\\Google\\Chrome]\r\n\"Bool\"=dword:00000001\r\n\"Text\"=\"a\\\\b \\\"q\\\"\"\r\n\
\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Policies\\Google\\Chrome\\List]\r\n\"1\"=\"x\"\r\n\
\r\n[HKEY_CURRENT_USER\\SOFTWARE\\Policies\\Google\\Chrome]\r\n\"Big\"=dword:000000ff\r\n";
    assert_eq!(text, expected);
}

#[test]
fn recommended_policy_key() {
    assert_eq!(
        policy_key(&chrome(), Level::Recommended).as_deref(),
        Some(r"SOFTWARE\Policies\Google\Chrome\Recommended")
    );
}

fn gecko_plan(policies: Vec<PolicyOp>) -> BrowserPlan {
    let mut p = empty_plan(policies);
    p.policy_scope = None;
    p
}

fn gecko_op(name: &str, result: Json, action: Action) -> PolicyOp {
    PolicyOp {
        hive: None,
        level: None,
        ..op(name, result, action, Hive::LocalMachine)
    }
}

#[test]
fn policies_json_merges_into_existing() {
    let p = gecko_plan(vec![
        gecko_op("GenerativeAI", json!({"Enabled": false}), Action::Add),
        gecko_op("Skip", json!(1), Action::KeepExisting),
    ]);
    let fresh = render_policies_json(None, &p).unwrap();
    assert_eq!(
        fresh,
        "{\n  \"policies\": {\n    \"GenerativeAI\": {\n      \"Enabled\": false\n    }\n  }\n}\n"
    );
    let existing =
        r#"{"other":1,"policies":{"DisableTelemetry":true,"GenerativeAI":{"Enabled":true}}}"#;
    let merged: Json =
        serde_json::from_str(&render_policies_json(Some(existing), &p).unwrap()).unwrap();
    assert_eq!(
        merged,
        json!({"other": 1, "policies": {"DisableTelemetry": true, "GenerativeAI": {"Enabled": false}}})
    );
    assert!(render_policies_json(Some("{oops"), &p).is_err());
    assert!(render_policies_json(Some("[]"), &p).is_err());
    assert!(render_policies_json(Some(r#"{"policies": 3}"#), &p).is_err());
}

fn pref(name: &str, value: Json, managed: bool) -> PrefOp {
    PrefOp {
        features: vec!["f".into()],
        name: name.into(),
        desired: value,
        existing: None,
        action: Action::Add,
        managed,
    }
}

#[test]
fn user_js_block_and_replacement() {
    let ops = [
        pref("a.b", json!(false), true),
        pref("c.d", json!("x\"y"), true),
        pref("e.f", json!(3), false),
    ];
    let block = render_user_js_block(&ops).unwrap();
    assert!(
        block.starts_with("// BEGIN browser-forge\n") && block.ends_with("// END browser-forge\n")
    );
    assert!(
        block.contains("user_pref(\"a.b\", false);\nuser_pref(\"c.d\", \"x\\\"y\");\n")
            && !block.contains("e.f")
    );

    let fresh = render_user_js(None, &ops);
    assert_eq!(fresh, block);
    let appended = render_user_js(Some("user_pref(\"mine\", 1);"), &ops);
    assert!(appended.starts_with("user_pref(\"mine\", 1);\n// BEGIN browser-forge\n"));

    let old = format!(
        "before();\n{}after();\n",
        render_user_js_block(&[pref("old.pref", json!(1), true)]).unwrap()
    );
    let replaced = render_user_js(Some(&old), &ops);
    assert!(
        replaced.starts_with("before();\n// BEGIN browser-forge\n")
            && replaced.ends_with("// END browser-forge\nafter();\n")
    );
    assert!(!replaced.contains("old.pref") && replaced.contains("a.b"));
    assert_eq!(
        render_user_js(Some(&replaced), &ops),
        replaced,
        "rendering is idempotent"
    );

    assert_eq!(
        render_user_js(Some("keep\n"), &[pref("x", json!(1), false)]),
        "keep\n",
        "nothing managed: unchanged"
    );
    assert!(render_user_js_block(&[]).is_none());
}

#[test]
fn real_catalog_end_to_end() {
    let c = Catalog::embedded().unwrap();
    let sel = Selection {
        preset: "balanced".into(),
        ..Selection::default()
    };
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope: PolicyScope::User,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let p = plan(&c, &sel, &[input]).unwrap();
    let entries = registry_entries(c.browser("chrome").unwrap(), &p.browsers[0]);
    assert!(entries.len() > 20 && entries.iter().all(|e| e.hive == Hive::CurrentUser));
    assert!(render_reg_file(&entries).starts_with("Windows Registry Editor Version 5.00\r\n"));

    let input = BrowserInput {
        browser: c.browser("firefox").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let p = plan(&c, &sel, &[input]).unwrap();
    let text = render_policies_json(None, &p.browsers[0]).unwrap();
    let parsed: Json = serde_json::from_str(&text).unwrap();
    assert!(parsed["policies"].as_object().is_some_and(|m| m.len() > 5));
}
