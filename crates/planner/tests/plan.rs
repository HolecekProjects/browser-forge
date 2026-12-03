//! Planner behaviour on a small inline catalog, plus invariants over the real catalog.

use catalog::{Catalog, Json, Param, SafetyRules, Sources};
use detect::{GeckoState, Hive, Level, PolicyEntry, Profile, RegistryPolicy};
use planner::{
    plan, plan_browser, resolve, select_features, Action, BrowserInput, BrowserPlan, PlanError,
    PolicyScope, Resolved, Selection, Severity, SkipKind,
};
use serde_json::json;
use std::path::PathBuf;

const BROWSERS: &str = r#"
browsers:
  - { id: chrome, name: Chrome, engine: blink, adapter: chromium-policy, inherits: [chromium, chrome],
      capabilities: [policies, prefs_file], phase: 1, verified: true,
      policy_store: { windows: 'HKLM\SOFTWARE\Policies\Google\Chrome' } }
  - { id: firefox, name: Firefox, engine: gecko, adapter: gecko, inherits: [gecko, firefox],
      capabilities: [policies, prefs], phase: 1, verified: true }
"#;

const PRESETS: &str =
    "presets:\n  minimal: { include: [ai.*] }\n  extra: { extends: minimal, include: [x.ext, x.nothing] }\n";
const EXTENSIONS: &str = "stores: {}\nbrowser_store: {}\nextensions:\n  ublock: {}\n";
const SAFETY: &str = "forbidden_policies: [AppAutoUpdate, {SafeBrowsingProtectionLevel: [0]}]\nforbidden_patterns: []\nforbidden_prefs: ['app.update.*']\n";

const FEATURES: &str = r#"
  - id: ai.assistant
    title: Assistant
    risk: safe
    apply:
      chromium: { policies: { GeminiSettings: 1, ShowThing: true } }
      chrome: { policies: { GeminiSettings: 2 } }
      gecko:
        policies: { GenerativeAI: { Enabled: false, Chatbot: false } }
        prefs: { browser.ml.chat.enabled: false }
  - id: ai.more
    title: More
    risk: safe
    apply:
      chromium: { policies: { ObjP: { a: 1 }, ListP: [x], Plain: 5 } }
      gecko: { policies: { GenerativeAI: { Locked: false } } }
  - id: ai.second
    title: Second
    risk: safe
    apply:
      chromium: { policies: { ObjP: { b: 2 }, ListP: [y], Plain: 6 } }
  - id: ai.chrome-only
    title: Chrome only
    risk: safe
    skip_for: [firefox]
    apply: { chromium: { policies: { OnlyChromium: 1 } } }
  - id: ai.mechanisms
    title: Mechanisms
    risk: safe
    apply: { chromium: { prefs_file: { a: 1 }, shortcut: { icon: x }, verify: later } }
  - id: ai.engine
    title: Engine
    risk: safe
    params:
      - id: engine
        type: choice
        default: duck
        choices: { duck: { name: DuckDuckGo, omit: null }, other: { name: Other } }
    apply: { chromium: { policies: { SearchName: "{engine.name}", SearchOmit: "{engine.omit}", Bad: "{nope}", Url: "https://x/?q={searchTerms}" } } }
  - id: ai.broad
    title: Broad
    risk: safe
    apply: { chromium: { policies: { Strict: 1 } } }
  - id: ai.strict
    title: Strict
    risk: safe
    supersedes: [ai.broad]
    apply: { chromium: { policies: { Strict: 2 } } }
  - id: ai.cancel
    title: Cancel
    risk: safe
    apply:
      chromium: { policies: { Keep: 1, Gone: 2 } }
      chrome: { policies: { Gone: ~, OnlyNull: ~ } }
  - id: x.unsafe
    title: Unsafe
    risk: safe
    apply: { chromium: { policies: { AppAutoUpdate: true, SafeBrowsingProtectionLevel: 0 } }, gecko: { prefs: { app.update.auto: false } } }
  - id: x.ext
    title: Ext
    risk: safe
    extensions: [ublock]
  - id: x.nothing
    title: Nothing
    risk: safe
  - id: x.a
    title: A
    risk: safe
    conflicts_with: [x.b]
  - id: x.b
    title: B
    risk: safe
    conflicts_with: [x.a]
"#;

fn cat() -> Catalog {
    Sources {
        browsers: BROWSERS.into(),
        presets: PRESETS.into(),
        extensions: EXTENSIONS.into(),
        safety: SAFETY.into(),
        features: vec![(
            "t.yaml".into(),
            format!("category: t\ntitle: T\nfeatures:\n{FEATURES}"),
        )],
    }
    .parse()
    .unwrap()
}

fn entry(hive: Hive, level: Level, name: &str, value: Json) -> PolicyEntry {
    PolicyEntry {
        hive,
        level,
        name: name.into(),
        value,
    }
}

fn chrome(existing: &[PolicyEntry], scope: PolicyScope, ids: &[&str]) -> BrowserPlan {
    let c = cat();
    let ids: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope,
        chromium_policies: existing,
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    plan_browser(&c, &ids, &input)
}

fn op<'a>(p: &'a BrowserPlan, name: &str) -> &'a planner::PolicyOp {
    p.policies
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no op {name}: {:?}",
                p.policies.iter().map(|o| &o.name).collect::<Vec<_>>()
            )
        })
}

fn warnings(p: &BrowserPlan) -> Vec<&str> {
    p.messages
        .iter()
        .filter(|m| m.severity == Severity::Warning)
        .map(|m| m.text.as_str())
        .collect()
}

fn infos(p: &BrowserPlan) -> Vec<&str> {
    p.messages
        .iter()
        .filter(|m| m.severity == Severity::Info)
        .map(|m| m.text.as_str())
        .collect()
}

fn sel(preset: &str) -> Selection {
    Selection {
        preset: preset.into(),
        ..Selection::default()
    }
}

#[test]
fn feature_selection() {
    let c = cat();
    let base = select_features(&c, &sel("minimal")).unwrap();
    assert!(base.contains(&"ai.assistant".to_string()) && !base.contains(&"x.ext".to_string()));
    assert!(
        select_features(&c, &sel("extra")).unwrap().len() > base.len(),
        "extends adds features"
    );

    let s = Selection {
        preset: "minimal".into(),
        enable: vec!["x.ext".into()],
        disable: vec!["ai.more".into()],
        ..Selection::default()
    };
    let ids = select_features(&c, &s).unwrap();
    assert!(ids.contains(&"x.ext".to_string()) && !ids.contains(&"ai.more".to_string()));
}

#[test]
fn selection_errors() {
    let c = cat();
    assert!(matches!(
        select_features(&c, &sel("nope")),
        Err(PlanError::UnknownPreset(_))
    ));
    let s = Selection {
        preset: "minimal".into(),
        enable: vec!["ghost".into()],
        ..Selection::default()
    };
    assert!(matches!(
        select_features(&c, &s),
        Err(PlanError::UnknownFeature(_))
    ));
    let s = Selection {
        preset: "minimal".into(),
        enable: vec!["x.a".into(), "x.b".into()],
        ..Selection::default()
    };
    assert!(matches!(
        select_features(&c, &s),
        Err(PlanError::Conflict(_, _))
    ));
}

#[test]
fn chromium_adds_merges_blocks_and_features() {
    let p = chrome(
        &[],
        PolicyScope::Machine,
        &["ai.assistant", "ai.more", "ai.second"],
    );
    assert_eq!(
        op(&p, "GeminiSettings").desired,
        json!(2),
        "the browser overlay (chrome) beats the shared chromium block"
    );
    assert_eq!(op(&p, "GeminiSettings").action, Action::Add);
    assert_eq!(
        op(&p, "ObjP").desired,
        json!({"a": 1, "b": 2}),
        "object policies are deep-merged across features"
    );
    assert_eq!(
        op(&p, "ListP").desired,
        json!(["x", "y"]),
        "lists are unioned"
    );
    assert_eq!(
        op(&p, "Plain").desired,
        json!(5),
        "first feature wins a scalar clash"
    );
    assert!(warnings(&p)
        .iter()
        .any(|w| w.contains("Plain") && w.contains("ai.second")));
    assert_eq!(op(&p, "Plain").features, ["ai.more", "ai.second"]);
    assert_eq!(op(&p, "GeminiSettings").hive, Some(Hive::LocalMachine));
    assert!(p.requires_admin && p.policy_scope == Some(PolicyScope::Machine));
    assert!(!p.detected && warnings(&p).iter().any(|w| w.contains("not detected")));
}

#[test]
fn a_superseding_feature_wins_silently() {
    for order in [["ai.broad", "ai.strict"], ["ai.strict", "ai.broad"]] {
        let p = chrome(&[], PolicyScope::Machine, &order);
        assert_eq!(op(&p, "Strict").desired, json!(2), "{order:?}");
        assert!(
            warnings(&p).iter().all(|w| !w.contains("Strict")),
            "{order:?}: {:?}",
            warnings(&p)
        );
        assert_eq!(op(&p, "Strict").features.len(), 2);
    }
}

#[test]
fn user_scope_targets_hkcu_without_admin() {
    let p = chrome(&[], PolicyScope::User, &["ai.assistant"]);
    assert_eq!(op(&p, "GeminiSettings").hive, Some(Hive::CurrentUser));
    assert!(!p.requires_admin);
}

#[test]
fn booleans_match_dword_values() {
    let existing = [entry(
        Hive::LocalMachine,
        Level::Mandatory,
        "ShowThing",
        json!(1),
    )];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.assistant"]);
    assert_eq!(op(&p, "ShowThing").action, Action::Unchanged);
    assert!(warnings(&p).iter().all(|w| !w.contains("existing value")));
}

#[test]
fn same_slot_difference_means_existing_value_wins_with_a_warning() {
    let existing = [entry(
        Hive::LocalMachine,
        Level::Mandatory,
        "GeminiSettings",
        json!(0),
    )];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.assistant"]);
    let o = op(&p, "GeminiSettings");
    assert_eq!(
        (o.action, &o.result, &o.existing),
        (Action::KeepExisting, &json!(0), &Some(json!(0)))
    );
    let w = warnings(&p);
    assert!(
        w.iter()
            .any(|m| m.starts_with("existing value won: HKLM mandatory GeminiSettings = 0")),
        "{w:?}"
    );
}

#[test]
fn other_hive_or_level_is_only_information() {
    let existing = [
        entry(
            Hive::CurrentUser,
            Level::Mandatory,
            "GeminiSettings",
            json!(0),
        ),
        entry(
            Hive::LocalMachine,
            Level::Recommended,
            "GeminiSettings",
            json!(1),
        ),
    ];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.assistant"]);
    assert_eq!(
        op(&p, "GeminiSettings").action,
        Action::Add,
        "nothing exists in HKLM mandatory"
    );
    assert!(
        warnings(&p).iter().all(|w| !w.contains("GeminiSettings")),
        "{:?}",
        warnings(&p)
    );
    let i = infos(&p);
    assert!(
        i.iter()
            .any(|m| m.contains("HKCU mandatory = 0")
                && m.contains("the planned value is effective")),
        "{i:?}"
    );
    assert!(
        i.iter()
            .any(|m| m.contains("HKLM recommended = 1")
                && m.contains("the planned value is effective")),
        "{i:?}"
    );
}

#[test]
fn higher_precedence_elsewhere_shadows_the_planned_value() {
    let existing = [entry(
        Hive::LocalMachine,
        Level::Mandatory,
        "GeminiSettings",
        json!(0),
    )];
    let p = chrome(&existing, PolicyScope::User, &["ai.assistant"]);
    assert_eq!(op(&p, "GeminiSettings").action, Action::Add);
    assert!(infos(&p)
        .iter()
        .any(|m| m.contains("HKLM mandatory = 0") && m.contains("that value is effective")));
    assert!(warnings(&p).iter().all(|w| !w.contains("existing value")));
}

#[test]
fn identical_value_elsewhere_is_not_mentioned() {
    let existing = [entry(
        Hive::CurrentUser,
        Level::Mandatory,
        "GeminiSettings",
        json!(2),
    )];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.assistant"]);
    assert!(infos(&p).iter().all(|m| !m.contains("GeminiSettings")));
}

#[test]
fn dictionary_and_list_policies_merge_with_existing() {
    let existing = [
        entry(
            Hive::LocalMachine,
            Level::Mandatory,
            "ObjP",
            json!(r#"{"a":1,"c":3}"#),
        ),
        entry(
            Hive::LocalMachine,
            Level::Mandatory,
            "ListP",
            json!(["z", "x"]),
        ),
    ];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.more", "ai.second"]);
    let obj = op(&p, "ObjP");
    assert_eq!(obj.action, Action::Change);
    assert_eq!(
        obj.result,
        json!({"a": 1, "c": 3, "b": 2}),
        "existing JSON text is parsed; missing keys are added"
    );
    let list = op(&p, "ListP");
    assert_eq!(
        (list.action, &list.result),
        (Action::Change, &json!(["z", "x", "y"]))
    );

    let existing = [entry(
        Hive::LocalMachine,
        Level::Mandatory,
        "ObjP",
        json!({"a": 9}),
    )];
    let p = chrome(&existing, PolicyScope::Machine, &["ai.more"]);
    assert_eq!(op(&p, "ObjP").action, Action::KeepExisting);
    assert!(warnings(&p)
        .iter()
        .any(|w| w.contains("existing value won") && w.contains("differs at: a")));
}

#[test]
fn templates_omit_and_unresolved() {
    let p = chrome(&[], PolicyScope::Machine, &["ai.engine"]);
    assert_eq!(op(&p, "SearchName").desired, json!("DuckDuckGo"));
    assert!(
        p.policies.iter().all(|o| o.name != "SearchOmit"),
        "a null field means: do not write"
    );
    assert_eq!(
        op(&p, "Url").desired,
        json!("https://x/?q={searchTerms}"),
        "a literal containing braces is left alone"
    );
    assert!(p
        .skipped
        .iter()
        .any(|s| s.kind == SkipKind::Unresolved && s.detail.contains("unknown parameter 'nope'")));
}

#[test]
fn skips_capabilities_and_extensions() {
    let p = chrome(
        &[],
        PolicyScope::Machine,
        &["ai.mechanisms", "ai.chrome-only", "x.ext", "x.nothing"],
    );
    let kinds: Vec<_> = p
        .skipped
        .iter()
        .map(|s| (s.feature.as_str(), s.kind))
        .collect();
    assert!(
        !kinds.contains(&("ai.mechanisms", SkipKind::NotImplemented)),
        "prefs_file is planned per profile now (here: no profile was given)"
    );
    assert!(
        infos(&p).iter().any(|m| m.contains("no profile found")),
        "{:?}",
        infos(&p)
    );
    assert!(
        kinds.contains(&("ai.mechanisms", SkipKind::NoCapability)),
        "shortcut is not a capability of this browser"
    );
    // Extension installs are planned as policies now; this test extension has no store entry.
    assert!(kinds.contains(&("x.ext", SkipKind::NotInBrowser)));
    assert_eq!(
        p.not_applicable, 1,
        "x.nothing has nothing for this browser"
    );
    assert!(op(&p, "OnlyChromium").action == Action::Add);

    let c = cat();
    let ids = vec!["ai.chrome-only".to_owned()];
    let input = BrowserInput {
        browser: c.browser("firefox").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let ff = plan_browser(&c, &ids, &input);
    assert!(ff.skipped.iter().any(|s| s.kind == SkipKind::SkipFor) && ff.policies.is_empty());
}

#[test]
fn safety_filter_is_a_second_line_of_defence() {
    let p = chrome(&[], PolicyScope::Machine, &["x.unsafe"]);
    assert!(p.policies.is_empty());
    let refused: Vec<_> = p
        .skipped
        .iter()
        .filter(|s| s.kind == SkipKind::Safety)
        .map(|s| s.detail.as_str())
        .collect();
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(warnings(&p)
        .iter()
        .any(|w| w.contains("refused by the safety filter")));
}

fn profile(dir: &str) -> Profile {
    Profile {
        dir: dir.into(),
        name: Some("main".into()),
        path: PathBuf::from(dir),
        is_default: true,
    }
}

fn firefox(
    ids: &[&str],
    gecko: Option<&GeckoState>,
    profiles: &[(Profile, Option<String>)],
) -> BrowserPlan {
    let c = cat();
    let ids: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    let input = BrowserInput {
        browser: c.browser("firefox").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko,
        profiles,
        local_state: None,
    };
    plan_browser(&c, &ids, &input)
}

#[test]
fn gecko_policies_json_merges_with_existing_content() {
    let state = GeckoState {
        policies_json_path: PathBuf::from(r"C:\ff\distribution\policies.json"),
        policies_json: Some(
            r#"{"policies":{"GenerativeAI":{"Enabled":true,"Other":1},"DisableTelemetry":true}}"#
                .into(),
        ),
        registry_policies: Vec::new(),
    };
    let p = firefox(&["ai.assistant", "ai.more"], Some(&state), &[]);
    let o = op(&p, "GenerativeAI");
    assert_eq!(
        o.desired,
        json!({"Enabled": false, "Chatbot": false, "Locked": false})
    );
    assert_eq!(o.action, Action::Change);
    assert_eq!(
        o.result,
        json!({"Enabled": true, "Other": 1, "Chatbot": false, "Locked": false}),
        "existing leaf wins, new keys are added"
    );
    assert!(warnings(&p)
        .iter()
        .any(|w| w.contains("existing value won: policies.json GenerativeAI")));
    assert!(
        warnings(&p)
            .iter()
            .all(|w| !w.contains("ignores policies.json")),
        "an old, wrong warning must not come back"
    );
    assert_eq!(
        p.policies_json_path.as_deref(),
        Some(std::path::Path::new(r"C:\ff\distribution\policies.json"))
    );
    assert!(p.policies.iter().all(|o| o.hive.is_none()));
}

#[test]
fn a_policy_the_registry_sets_is_a_conflict_and_not_written() {
    let state = GeckoState {
        policies_json_path: PathBuf::from("p.json"),
        policies_json: None,
        registry_policies: vec![
            RegistryPolicy {
                name: "GenerativeAI".into(),
                source: r"HKLM\SOFTWARE\Policies\BrowserWorks\Waterfox".into(),
                value: json!({"Enabled": true}),
            },
            RegistryPolicy {
                name: "Certificates".into(),
                source: r"HKLM\SOFTWARE\Policies\Mozilla\Waterfox".into(),
                value: json!({}),
            },
        ],
    };
    let p = firefox(&["ai.assistant", "ai.more"], Some(&state), &[]);
    let o = op(&p, "GenerativeAI");
    assert_eq!(o.action, Action::KeepExisting);
    assert_eq!(o.existing, Some(json!({"Enabled": true})));
    assert_eq!(o.desired["Enabled"], json!(false));
    assert!(warnings(&p).iter().any(|w| w.starts_with(
        r"conflict: GenerativeAI is set in the registry (HKLM\SOFTWARE\Policies\BrowserWorks\Waterfox)"
    )));
    // Only what the plan asks for appears; the registry's other policies are not our business.
    assert_eq!(p.policies.len(), 1);
    assert_eq!(
        p.counts().keep_existing,
        1,
        "only the conflicting policy is kept"
    );
}

#[test]
fn a_registry_policy_with_the_planned_value_is_not_a_conflict() {
    let state = GeckoState {
        policies_json_path: PathBuf::from("p.json"),
        policies_json: None,
        registry_policies: vec![RegistryPolicy {
            name: "GenerativeAI".into(),
            source: "HKLM".into(),
            value: json!({"Enabled": false, "Chatbot": false}),
        }],
    };
    let p = firefox(&["ai.assistant"], Some(&state), &[]);
    assert_eq!(op(&p, "GenerativeAI").action, Action::Unchanged);
    assert!(warnings(&p).iter().all(|w| !w.contains("conflict")));
}

#[test]
fn invalid_existing_policies_json_is_reported() {
    let state = GeckoState {
        policies_json_path: PathBuf::from("p.json"),
        policies_json: Some("{oops".into()),
        registry_policies: Vec::new(),
    };
    let p = firefox(&["ai.assistant"], Some(&state), &[]);
    assert!(warnings(&p).iter().any(|w| w.contains("not valid JSON")));
    assert_eq!(op(&p, "GenerativeAI").action, Action::Add);
}

#[test]
fn user_js_prefs_respect_the_managed_block() {
    let managed = |v: &str| {
        format!("user_pref(\"keep.me\", 1);\n// BEGIN browser-forge\nuser_pref(\"browser.ml.chat.enabled\", {v});\n// END browser-forge\n")
    };
    let outside = "user_pref(\"browser.ml.chat.enabled\", true);\n";
    let profiles = [
        (profile("add"), None),
        (profile("same-in-block"), Some(managed("false"))),
        (profile("changed-in-block"), Some(managed("true"))),
        (profile("user-set"), Some(outside.to_owned())),
    ];
    let p = firefox(&["ai.assistant"], None, &profiles);
    let action = |dir: &str| p.profiles.iter().find(|x| x.dir == dir).unwrap().ops[0].action;
    assert_eq!(action("add"), Action::Add);
    assert_eq!(action("same-in-block"), Action::Unchanged);
    assert_eq!(action("changed-in-block"), Action::Change);
    assert_eq!(action("user-set"), Action::KeepExisting);
    assert!(warnings(&p)
        .iter()
        .any(|w| w.contains("user.js (outside the managed block) browser.ml.chat.enabled = true")));
    assert!(infos(&p).iter().any(|m| m.contains("prefs.js")));
}

#[test]
fn parameter_resolution() {
    let params: Vec<Param> = serde_json::from_value(json!([
        {"id": "mode", "type": "choice", "default": "a", "choices": {"a": {"gecko": 1, "chromium": null, "list": ["x", "y"]}}},
        {"id": "flag", "type": "bool", "default": true},
        {"id": "langs", "type": "multi", "default": ["cs", "en"]},
        {"id": "pair", "type": "string", "default": {"k": "v"}}
    ]))
    .unwrap();
    let r = |v: Json| resolve(&v, &params);
    assert_eq!(
        r(json!("{flag}")),
        Resolved::Value(json!(true)),
        "type is preserved"
    );
    assert_eq!(
        r(json!("{mode}")),
        Resolved::Value(json!("a")),
        "a bare choice is its key"
    );
    assert_eq!(r(json!("{mode.gecko}")), Resolved::Value(json!(1)));
    assert_eq!(r(json!("{mode.chromium}")), Resolved::Omit);
    assert_eq!(
        r(json!("{langs|join(',')}")),
        Resolved::Value(json!("cs,en"))
    );
    assert_eq!(r(json!("{pair.k}")), Resolved::Value(json!("v")));
    assert!(matches!(
        r(json!("{mode.missing}")),
        Resolved::Unresolved(_)
    ));
    assert!(matches!(r(json!("{flag|upper}")), Resolved::Unresolved(_)));
    assert_eq!(
        r(
            json!({"keep": "{flag}", "drop": "{mode.chromium}", "list": ["{flag}", "{mode.chromium}"]})
        ),
        Resolved::Value(json!({"keep": true, "list": [true]}))
    );
    assert_eq!(
        r(json!("plain {text}")),
        Resolved::Value(json!("plain {text}"))
    );
}

#[test]
fn real_catalog_balanced_for_chrome() {
    let c = Catalog::embedded().unwrap();
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let p = plan(&c, &sel("balanced"), &[input]).unwrap();
    let b = &p.browsers[0];
    assert!(b.policies.len() > 20, "{} policies", b.policies.len());
    assert!(b.policies.iter().all(|o| o.action == Action::Add));
    assert!(b.policies.iter().any(|o| o.name == "GeminiSettings"));
}

#[test]
fn real_catalog_every_preset_for_every_browser_is_safe() {
    let c = Catalog::embedded().unwrap();
    let (rules, _) = SafetyRules::new(&c.safety);
    for preset in c.presets.presets.keys() {
        for browser in &c.browsers.browsers {
            let input = BrowserInput {
                browser,
                installed: None,
                scope: PolicyScope::User,
                chromium_policies: &[],
                gecko: None,
                profiles: &[],
                local_state: None,
            };
            let p = plan(&c, &sel(preset), &[input]).unwrap();
            for o in &p.browsers[0].policies {
                assert!(
                    !rules.policy_forbidden(&o.name) && !rules.value_forbidden(&o.name, &o.result),
                    "{preset}/{}: {}",
                    browser.id,
                    o.name
                );
            }
            assert!(
                p.browsers[0]
                    .skipped
                    .iter()
                    .all(|s| s.kind != SkipKind::Safety),
                "{preset}/{}: catalog tripped the safety filter",
                browser.id
            );
        }
    }
}

#[test]
fn a_null_in_a_browser_block_cancels_the_shared_policy() {
    let p = chrome(&[], PolicyScope::Machine, &["ai.cancel"]);
    assert_eq!(op(&p, "Keep").desired, json!(1));
    assert!(
        p.policies
            .iter()
            .all(|o| o.name != "Gone" && o.name != "OnlyNull"),
        "{:?}",
        p.policies
    );
    let skipped: Vec<_> = p
        .skipped
        .iter()
        .filter(|s| s.kind == SkipKind::NotInBrowser)
        .map(|s| s.detail.as_str())
        .collect();
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(
        skipped.contains(&"Gone does not exist in Chrome")
            && skipped.contains(&"OnlyNull does not exist in Chrome")
    );
    assert!(
        warnings(&p).iter().all(|w| !w.contains("Gone")),
        "no safety or conflict warning for a deliberate gap"
    );

    // Another browser that inherits only the shared block still gets the policy.
    let c = cat();
    let ids = vec!["ai.cancel".to_owned()];
    let input = BrowserInput {
        browser: c.browser("firefox").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    assert!(
        plan_browser(&c, &ids, &input).policies.is_empty(),
        "firefox does not inherit the chromium block at all"
    );
}

/// Chrome, planned for one profile whose `Preferences` file has the given text.
fn chrome_profile(prefs: Option<&str>, ids: &[&str]) -> BrowserPlan {
    let c = cat();
    let ids: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    let profile = Profile {
        dir: "Default".into(),
        name: Some("Person 1".into()),
        path: PathBuf::from("User Data").join("Default"),
        is_default: true,
    };
    let profiles = [(profile, prefs.map(str::to_owned))];
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &profiles,
        local_state: None,
    };
    plan_browser(&c, &ids, &input)
}

#[test]
fn preferences_file_keys_are_planned_per_profile() {
    let p = chrome_profile(Some(r#"{"a":{"x":1},"b":2}"#), &["ai.mechanisms"]);
    assert_eq!(p.profiles.len(), 1);
    let ops = &p.profiles[0].ops;
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].name, "a");
    // `a` holds an object, the plan wants the number 1: a change that records the old value.
    assert_eq!(ops[0].action, Action::Change);
    assert_eq!(ops[0].existing, Some(json!({"x": 1})));

    let same = chrome_profile(Some(r#"{"a":1}"#), &["ai.mechanisms"]);
    assert_eq!(same.profiles[0].ops[0].action, Action::Unchanged);
    let add = chrome_profile(Some("{}"), &["ai.mechanisms"]);
    assert_eq!(add.profiles[0].ops[0].action, Action::Add);
    assert!(add.profiles[0].ops[0].existing.is_none());
}

#[test]
fn preferences_file_missing_or_broken_is_reported_not_planned() {
    for text in [None, Some("not json"), Some("[1]")] {
        let p = chrome_profile(text, &["ai.mechanisms"]);
        assert!(p.profiles.is_empty(), "{text:?}");
        assert!(
            warnings(&p).iter().any(|w| w.contains("Default")
                && (w.contains("no Preferences") || w.contains("not a JSON"))),
            "{text:?}: {:?}",
            warnings(&p)
        );
    }
}

#[test]
fn preferences_file_protected_keys_are_refused() {
    // The inline catalog cannot name a protected key, so build one that does.
    let c = Sources {
        browsers: BROWSERS.into(),
        presets: PRESETS.into(),
        extensions: EXTENSIONS.into(),
        safety: SAFETY.into(),
        features: vec![(
            "t.yaml".into(),
            "category: t\ntitle: T\nfeatures:\n  - id: ai.bad\n    title: Bad\n    risk: safe\n    apply: { chromium: { prefs_file: { homepage: 'x', 'session.startup_urls': [], 'protection.macs.a': 1, 'bad key': 1, ok.key: true } } }\n".into(),
        )],
    }
    .parse()
    .unwrap();
    let profiles = [(
        Profile {
            dir: "Default".into(),
            name: None,
            path: PathBuf::from("Default"),
            is_default: true,
        },
        Some("{}".to_owned()),
    )];
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &profiles,
        local_state: None,
    };
    let p = plan_browser(&c, &["ai.bad".to_owned()], &input);
    let names: Vec<_> = p.profiles[0].ops.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["ok.key"]);
    assert_eq!(
        p.skipped
            .iter()
            .filter(|s| s.kind == SkipKind::Safety)
            .count(),
        3
    );
    assert!(p.skipped.iter().any(|s| s.kind == SkipKind::Unresolved));
}

#[test]
fn preferences_file_key_below_a_non_object_is_kept() {
    let p = chrome_profile(Some(r#"{"a":5}"#), &["ai.mechanisms"]);
    // `a` itself is a value, fine to change.
    assert_eq!(p.profiles[0].ops[0].action, Action::Change);
    assert!(planner::chromium_prefs::parent_blocked(
        &json!({"a": 5}),
        "a.b"
    ));
    assert!(!planner::chromium_prefs::parent_blocked(&json!({}), "a.b"));
}

#[test]
fn policies_windows_ignores_on_unmanaged_computers_are_flagged() {
    let c = Catalog::embedded().unwrap();
    let input = BrowserInput {
        browser: c.browser("chrome").unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let p = plan_browser(&c, &["look.homepage".to_owned()], &input);
    let w = warnings(&p);
    assert!(
        w.iter()
            .any(|m| m.starts_with("HomepageLocation:") && m.contains("domain")),
        "{w:?}"
    );
    let p = plan_browser(&c, &["ai.assistant".to_owned()], &input);
    assert!(
        !warnings(&p).iter().any(|m| m.contains("domain")),
        "only the managed-only policies are flagged"
    );
}
