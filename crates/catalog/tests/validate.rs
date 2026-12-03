//! One test per validation rule of `tools/catalog.py`, on small inline catalogs.

use catalog::{validate, Sources};

const BROWSERS: &str = r#"
browsers:
  - { id: chrome, name: Chrome, engine: blink, adapter: chromium-policy, inherits: [chromium, chrome],
      capabilities: [policies, flags, shortcut], phase: 1, verified: true }
  - { id: firefox, name: Firefox, engine: gecko, adapter: gecko, inherits: [gecko, firefox],
      capabilities: [policies, prefs], phase: 1, verified: true }
"#;

const PRESETS: &str = r#"
presets:
  minimal: { title: Min, include: [ai.*] }
  balanced: { title: Bal, extends: minimal, include: [privacy.*] }
  fortress: { title: Fort, extends: balanced, allow_may_break: true, include: [hard.*] }
addons:
  perf: { title: Perf, include: [perf.*] }
"#;

const EXTENSIONS: &str = "stores: {}\nbrowser_store: {}\nextensions:\n  ublock: {}\n";

const SAFETY: &str = r#"
forbidden_policies:
  - AppAutoUpdate
  - SafeBrowsingProtectionLevel: [0]
forbidden_patterns: [".*ShieldsDisabled.*"]
forbidden_prefs: ["app.update.*"]
forbidden_switches: ["--no-sandbox", "--ignore-certificate-errors*"]
"#;

const BASE_FEATURES: &str = r#"
  - id: ai.assistant
    title: AI off
    risk: safe
    apply:
      chromium: { policies: { GeminiSettings: 1 } }
      gecko: { prefs: { browser.ml.chat.enabled: false } }
  - id: privacy.gpc
    title: GPC
    risk: safe
    apply:
      chromium: { policies: { GlobalPrivacyControlEnabled: true } }
  - id: hard.rfp
    title: RFP
    risk: may-break
  - id: perf.bg
    title: BG
    risk: safe
"#;

fn sources(features: &str) -> Sources {
    Sources {
        browsers: BROWSERS.into(),
        presets: PRESETS.into(),
        extensions: EXTENSIONS.into(),
        safety: SAFETY.into(),
        features: vec![(
            "t.yaml".into(),
            format!("category: t\ntitle: T\nfeatures:\n{features}"),
        )],
    }
}

fn errors_for(features: &str) -> Vec<String> {
    validate(&sources(features).parse().expect("fixture parses"))
}

fn with(extra: &str) -> Vec<String> {
    errors_for(&format!("{BASE_FEATURES}{extra}"))
}

#[track_caller]
fn assert_error(errors: &[String], needle: &str) {
    assert!(
        errors.iter().any(|e| e == needle),
        "expected {needle:?} in {errors:#?}"
    );
}

#[test]
fn base_catalog_is_valid() {
    assert_eq!(errors_for(BASE_FEATURES), Vec::<String>::new());
}

#[test]
fn duplicate_yaml_keys_are_rejected() {
    let mut s = sources(BASE_FEATURES);
    s.browsers = "browsers: []\nbrowsers: []\n".into();
    let err = s.parse().unwrap_err().to_string();
    assert!(
        err.contains("browsers.yaml") && err.contains("duplicate"),
        "{err}"
    );
}

#[test]
fn unknown_fields_are_rejected_on_load() {
    let s = sources("  - { id: a.b, title: T, risk: safe, typo_field: 1 }\n");
    assert!(s.parse().unwrap_err().to_string().contains("typo_field"));
}

#[test]
fn feature_basics() {
    assert_error(
        &with("  - { title: No id, risk: safe }\n"),
        "t.yaml: feature without id",
    );
    assert_error(
        &with("  - { id: ai.assistant, title: Again, risk: safe }\n"),
        "duplicate feature id ai.assistant",
    );
    let e = with("  - { id: x.bad, title: T, risk: scary }\n  - { id: x.none, title: T }\n");
    assert_error(&e, "x.bad: invalid risk 'scary'");
    assert_error(&e, "x.none: invalid risk None");
    assert_error(
        &with("  - { id: x.untitled, risk: safe }\n"),
        "x.untitled: missing title",
    );
}

#[test]
fn apply_blocks() {
    let e = with(
        "  - id: x.apply\n    title: T\n    risk: safe\n    apply:\n      vivaldi: { policies: {} }\n      chromium: { telepathy: {} }\n      gecko: [1]\n",
    );
    assert_error(
        &e,
        "x.apply: apply key 'vivaldi' is not inherited by any browser",
    );
    assert_error(&e, "x.apply.chromium: unknown mechanism 'telepathy'");
    assert_error(&e, "x.apply.gecko: block must be a mapping");
}

#[test]
fn references_must_exist() {
    let e = with("  - { id: x.ref, title: T, risk: safe, extensions: [nope], supersedes: [nope.f], skip_for: [netscape] }\n");
    assert_error(&e, "x.ref: unknown extension 'nope'");
    assert_error(&e, "x.ref: supersedes unknown feature 'nope.f'");
    assert_error(&e, "x.ref: skip_for unknown browser 'netscape'");
    let ok =
        with("  - { id: x.ok, title: T, risk: safe, extensions: [ublock], skip_for: [chrome] }\n");
    assert!(!ok.iter().any(|m| m.starts_with("x.ok")));
}

#[test]
fn conflicts_must_be_known_and_symmetric() {
    let e = with("  - { id: c.a, title: A, risk: safe, conflicts_with: [c.b, c.ghost] }\n  - { id: c.b, title: B, risk: safe }\n");
    assert_error(&e, "c.a: conflicts_with unknown feature 'c.ghost'");
    assert_error(&e, "c.a: conflict with c.b is not symmetric");
    let ok = with("  - { id: c.a, title: A, risk: safe, conflicts_with: [c.b] }\n  - { id: c.b, title: B, risk: safe, conflicts_with: [c.a] }\n");
    assert!(!ok.iter().any(|m| m.starts_with("c.")));
}

fn safety_case(apply: &str) -> Vec<String> {
    with(&format!(
        "  - id: s.x\n    title: T\n    risk: safe\n    apply:\n{apply}"
    ))
}

#[test]
fn safety_forbidden_policy_name_pattern_and_value() {
    let e = safety_case("      chromium: { policies: { AppAutoUpdate: true, BraveShieldsDisabledForUrls: [a], SafeBrowsingProtectionLevel: 0 } }\n");
    assert_error(&e, "SAFETY s.x: forbidden policy AppAutoUpdate");
    assert_error(
        &e,
        "SAFETY s.x: forbidden policy BraveShieldsDisabledForUrls",
    );
    assert_error(
        &e,
        "SAFETY s.x: forbidden value SafeBrowsingProtectionLevel=0",
    );
    let fine = safety_case("      chromium: { policies: { SafeBrowsingProtectionLevel: 1 } }\n");
    assert!(fine.iter().all(|m| !m.starts_with("SAFETY")));
}

#[test]
fn safety_patterns_match_the_whole_name() {
    let e = safety_case("      chromium: { policies: { XShieldsDisabledY: 1 } }\n");
    assert_error(&e, "SAFETY s.x: forbidden policy XShieldsDisabledY");
}

#[test]
fn safety_forbidden_prefs_apply_to_prefs_and_overrides_cfg_only() {
    let e = safety_case(
        "      gecko: { prefs: { app.update.auto: false }, overrides_cfg: { app.update.x: 1 } }\n",
    );
    assert_error(&e, "SAFETY s.x: forbidden pref app.update.auto");
    assert_error(&e, "SAFETY s.x: forbidden pref app.update.x");
    let other = safety_case("      gecko: { policies: { 'app.update.auto': 1 } }\n");
    assert!(other.iter().all(|m| !m.contains("forbidden pref")));
}

#[test]
fn safety_forbidden_switches() {
    let e = safety_case(
        "      chromium:\n        flags: { no-sandbox: true }\n        shortcut: { args: [--ignore-certificate-errors-spki-list, no-sandbox, --fine] }\n",
    );
    assert_error(&e, "SAFETY s.x: forbidden switch --no-sandbox");
    assert_error(
        &e,
        "SAFETY s.x: forbidden switch --ignore-certificate-errors-spki-list",
    );
    assert_eq!(
        e.iter().filter(|m| m.contains("--no-sandbox")).count(),
        2,
        "flag name and shortcut arg"
    );
    assert!(!e.iter().any(|m| m.contains("--fine")));
}

#[test]
fn reserved_verify_keys_are_not_settings() {
    let e = safety_case(
        "      chromium: { verify: needs a test, policies: { verify: AppAutoUpdate, Fine: 1 } }\n",
    );
    assert!(e.iter().all(|m| !m.starts_with("SAFETY")), "{e:?}");
}

#[test]
fn preset_references() {
    let mut s = sources(BASE_FEATURES);
    s.presets = "presets:\n  a: { extends: ghost, include: [nothing.*] }\naddons:\n  b: { include: [nope] }\n".into();
    let e = validate(&s.parse().unwrap());
    assert_error(&e, "preset a: extends unknown preset 'ghost'");
    assert_error(&e, "preset a: 'nothing.*' matches no feature");
    assert_error(&e, "preset b: 'nope' matches no feature");
}

#[test]
fn may_break_needs_explicit_opt_in() {
    let mut s = sources(BASE_FEATURES);
    s.presets =
        "presets:\n  p: { include: [hard.*] }\n  q: { allow_may_break: true, include: [hard.*] }\n"
            .into();
    let e = validate(&s.parse().unwrap());
    assert_error(&e, "preset p: includes may-break feature hard.rfp");
    assert!(!e.iter().any(|m| m.starts_with("preset q")));
}

#[test]
fn colliding_values_in_one_preset() {
    let two = |supersedes: &str| {
        errors_for(&format!(
            "{BASE_FEATURES}  - id: ai.one\n    title: One\n    risk: safe\n    apply:\n      chromium: {{ policies: {{ P: 1, L: [a], O: {{ k: 1 }} }} }}\n  - id: ai.two\n    title: Two\n    risk: safe\n{supersedes}    apply:\n      chromium: {{ policies: {{ P: 2, L: [b], O: {{ k: 1, j: 2 }} }} }}\n"
        ))
    };
    let e = two("");
    assert_error(
        &e,
        "preset minimal: ai.one and ai.two both set chromium.P (1 vs 2)",
    );
    // lists are unioned and objects deep-merged, so only P collides (minimal, balanced, fortress, +perf)
    assert!(
        e.iter()
            .all(|m| !m.contains("chromium.L") && !m.contains("chromium.O")),
        "{e:?}"
    );
    let e = two("    supersedes: [ai.one]\n");
    assert!(e.iter().all(|m| !m.contains("both set")), "{e:?}");
}

#[test]
fn templated_values_are_not_compared() {
    let f = format!(
        "{BASE_FEATURES}  - {{ id: ai.t1, title: T, risk: safe, apply: {{ chromium: {{ policies: {{ P: '{{a}}' }} }} }} }}\n  - {{ id: ai.t2, title: T, risk: safe, apply: {{ chromium: {{ policies: {{ P: '{{b}}' }} }} }} }}\n"
    );
    assert!(errors_for(&f).iter().all(|m| !m.contains("both set")));
}

#[test]
fn conflicting_features_in_a_preset() {
    let e = with("  - { id: ai.x, title: X, risk: safe, conflicts_with: [ai.y] }\n  - { id: ai.y, title: Y, risk: safe, conflicts_with: [ai.x] }\n");
    assert_error(&e, "preset minimal: contains conflicting ai.x and ai.y");
    assert_error(&e, "preset minimal: contains conflicting ai.y and ai.x");
}

#[test]
fn invalid_safety_regex_is_reported() {
    let mut s = sources(BASE_FEATURES);
    s.safety = SAFETY.replace(".*ShieldsDisabled.*", "(unclosed");
    let e = validate(&s.parse().unwrap());
    assert!(
        e.iter()
            .any(|m| m.starts_with("safety: invalid forbidden_patterns regex '(unclosed'")),
        "{e:?}"
    );
}

#[test]
fn null_policies_only_belong_in_browser_specific_blocks() {
    let e = with(
        "  - id: n.shared\n    title: T\n    risk: safe\n    apply:\n      chromium: { policies: { Gone: ~, Kept: 1 } }\n      gecko: { policies: { AlsoGone: ~ } }\n",
    );
    let msg = |key: &str, name: &str| {
        format!("n.shared.{key}: null policy {name} is only allowed in a browser-specific block (it means 'this browser does not get it'), not in the shared '{key}' block")
    };
    assert_error(&e, &msg("chromium", "Gone"));
    assert_error(&e, &msg("gecko", "AlsoGone"));
    assert!(!e.iter().any(|m| m.contains("Kept")));

    let ok = with(
        "  - id: n.ok\n    title: T\n    risk: safe\n    apply:\n      chromium: { policies: { Gone: 1 } }\n      chrome: { policies: { Gone: ~ }, prefs: { x: ~ } }\n      firefox: { policies: { verify: later } }\n",
    );
    assert!(ok.iter().all(|m| !m.contains("n.ok")), "{ok:?}");
}
