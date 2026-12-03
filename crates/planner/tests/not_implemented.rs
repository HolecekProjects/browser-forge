//! Task 0021: no feature of the catalog may be skipped as "not implemented" for a browser that
//! has the capability its setting needs. Every browser of the catalog is planned, one feature at
//! a time, with a profile and a `Local State`, so every mechanism gets the input it plans from.

use catalog::Catalog;
use detect::Profile;
use planner::{plan, BrowserInput, PolicyScope, Selection, SkipKind};
use std::path::{Path, PathBuf};

#[test]
fn no_feature_is_skipped_as_not_implemented_in_any_browser() {
    let cat = Catalog::embedded().unwrap();
    let profile = Profile {
        dir: "Default".into(),
        name: Some("Default".into()),
        path: PathBuf::from(r"C:\test\User Data\Default"),
        is_default: true,
    };
    let chromium_profiles = [(profile.clone(), Some("{}".to_owned()))];
    let gecko_profiles = [(profile, Some(String::new()))];
    let local_state = Path::new(r"C:\test\User Data\Local State");
    let ids: Vec<String> = cat
        .categories
        .iter()
        .flat_map(|c| c.features.iter().filter_map(|f| f.id.clone()))
        .collect();
    let mut found = Vec::new();
    for b in &cat.browsers.browsers {
        if !matches!(b.adapter.as_str(), "chromium-policy" | "gecko") {
            continue; // not a Windows browser (Safari)
        }
        let gecko = b.adapter == "gecko";
        let input = BrowserInput {
            browser: b,
            installed: None,
            scope: PolicyScope::Machine,
            chromium_policies: &[],
            gecko: None,
            profiles: if gecko {
                &gecko_profiles
            } else {
                &chromium_profiles
            },
            local_state: (!gecko).then_some((local_state, "{}")),
        };
        for id in &ids {
            let sel = Selection {
                preset: "none".into(),
                enable: vec![id.clone()],
                ..Selection::default()
            };
            let p = plan(&cat, &sel, std::slice::from_ref(&input)).unwrap();
            for s in p.browsers.iter().flat_map(|bp| &bp.skipped) {
                if s.kind == SkipKind::NotImplemented {
                    found.push(format!("{} / {}: {}", b.id, s.feature, s.detail));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "not implemented:\n{}", found.join("\n"));
}

fn plan_one(
    browser: &str,
    features: &[&str],
    params: &[&str],
    local_state: Option<&str>,
    gecko_profile: bool,
) -> planner::BrowserPlan {
    let mut cat = Catalog::embedded().unwrap();
    let profile = Profile {
        dir: "p.default".into(),
        name: Some("default".into()),
        path: PathBuf::from(r"C:\test\Profiles\p.default"),
        is_default: true,
    };
    let profiles = [(profile, Some(String::new()))];
    let ls_path = Path::new("C:/test/User Data/Local State");
    // `--param feature.param=value`, as the engine applies it to the catalog defaults.
    for p in params {
        let (key, value) = p.split_once('=').unwrap();
        let (feature, param) = key.rsplit_once('.').unwrap();
        let f = cat
            .categories
            .iter_mut()
            .flat_map(|c| c.features.iter_mut())
            .find(|f| f.id.as_deref() == Some(feature))
            .unwrap();
        let prm = f.params.iter_mut().find(|x| x.id == param).unwrap();
        prm.default =
            serde_json::from_str(value).unwrap_or(serde_json::Value::String(value.into()));
    }
    let input = BrowserInput {
        browser: cat.browser(browser).unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: if gecko_profile { &profiles } else { &[] },
        local_state: local_state.map(|t| (ls_path, t)),
    };
    let sel = Selection {
        preset: "none".into(),
        enable: features.iter().map(|s| (*s).to_owned()).collect(),
        ..Selection::default()
    };
    plan(&cat, &sel, &[input]).unwrap().browsers.remove(0)
}

#[test]
fn extensions_are_force_installed_from_the_browsers_own_store() {
    let chrome = plan_one(
        "chrome",
        &["ext.adblock", "ext.dark-reader"],
        &[],
        None,
        false,
    );
    let list = &chrome
        .policies
        .iter()
        .find(|o| o.name == "ExtensionInstallForcelist")
        .unwrap()
        .desired;
    assert_eq!(
        list,
        &serde_json::json!([
            "ddkjiahejlhfcafbddmgiahcphecmpfh;https://clients2.google.com/service/update2/crx",
            "eimadpbcbfnmbkopoojfekhnkhdbieeh;https://clients2.google.com/service/update2/crx"
        ])
    );
    // Edge: full uBlock Origin needs Manifest V2; without it the Lite fallback is installed.
    let edge = plan_one("edge", &["ext.adblock"], &[], None, false);
    let text = edge.policies[0].desired.to_string();
    assert!(
        text.contains("cimighlppcgcoapaliogpjjdehbnofhn;https://edge.microsoft.com"),
        "{text}"
    );
    let edge = plan_one(
        "edge",
        &["ext.adblock", "ext.edge-manifest-v2"],
        &[],
        None,
        false,
    );
    let text = edge
        .policies
        .iter()
        .find(|o| o.name == "ExtensionInstallForcelist")
        .unwrap()
        .desired
        .to_string();
    assert!(text.contains("odfafepnkmbhccpbejgmiehpchacaeak"), "{text}");
    // Firefox: ExtensionSettings, force_installed from addons.mozilla.org.
    let ff = plan_one("firefox", &["ext.adblock"], &[], None, false);
    let s = &ff
        .policies
        .iter()
        .find(|o| o.name == "ExtensionSettings")
        .unwrap()
        .desired;
    assert_eq!(
        s["uBlock0@raymondhill.net"]["install_url"],
        "https://addons.mozilla.org/firefox/downloads/latest/ublock-origin/latest.xpi"
    );
    assert_eq!(
        s["uBlock0@raymondhill.net"]["installation_mode"],
        "force_installed"
    );
}

#[test]
fn custom_extensions_take_ids_or_xpi_urls_and_refuse_anything_else() {
    let c = plan_one(
        "chrome",
        &["ext.custom"],
        &[r#"ext.custom.list=["cjpalhdlnbpafiamejdnhcphjbkeiagm", "not an id"]"#],
        None,
        false,
    );
    assert!(c.policies[0]
        .desired
        .to_string()
        .contains("cjpalhdlnbpafiamejdnhcphjbkeiagm;https://clients2.google.com"));
    assert!(c.skipped.iter().any(|s| s.detail.contains("'not an id'")));
    let empty = plan_one("chrome", &["ext.custom"], &[], None, false);
    assert!(empty.policies.is_empty());
    assert!(empty
        .skipped
        .iter()
        .any(|s| s.kind == SkipKind::Unresolved && s.detail.starts_with("list: ")));
}

#[test]
fn flags_go_into_local_state_and_keep_the_other_flags() {
    let ls =
        r#"{"browser":{"enabled_labs_experiments":["smooth-scrolling@2","overlay-scrollbars@4"]}}"#;
    let p = plan_one(
        "edge",
        &["look.force-dark-web", "look.scrollbars"],
        &[],
        Some(ls),
        false,
    );
    let lsp = p
        .profiles
        .iter()
        .find(|x| x.file.as_deref() == Some("Local State"))
        .unwrap();
    assert_eq!(lsp.path, PathBuf::from("C:/test/User Data"));
    let op = &lsp.ops[0];
    assert_eq!(op.name, planner::FLAGS_KEY);
    assert_eq!(
        op.desired,
        serde_json::json!([
            "smooth-scrolling@2",
            "enable-force-dark@1",
            "overlay-scrollbars@2"
        ]),
        "another flag stays, the same flag is replaced"
    );
    assert_eq!(op.action, planner::Action::Change);
    // No Local State yet: said, not written.
    let none = plan_one("edge", &["look.force-dark-web"], &[], None, false);
    assert!(none.profiles.is_empty());
    assert!(none
        .skipped
        .iter()
        .any(|s| s.detail.contains("start the browser once")));
}

#[test]
fn user_chrome_css_gets_the_chosen_snippets_per_profile() {
    let p = plan_one(
        "firefox",
        &["look.firefox-css"],
        &[r#"look.firefox-css.snippets=["hide-firefox-view","hide-list-all-tabs"]"#],
        None,
        true,
    );
    let css = p
        .profiles
        .iter()
        .find(|x| x.file.as_deref() == Some(planner::USER_CHROME_FILE))
        .unwrap();
    assert_eq!(
        css.ops[0].desired,
        serde_json::json!([
            "#firefox-view-button { display: none !important; }",
            "#alltabs-button { display: none !important; }"
        ])
    );
    // The pref that makes Firefox read the file goes into user.js as before.
    assert!(p.profiles.iter().any(|x| x.file.is_none()
        && x.ops
            .iter()
            .any(|o| o.name == "toolkit.legacyUserProfileCustomizations.stylesheets")));
    let none = plan_one("firefox", &["look.firefox-css"], &[], None, true);
    assert!(none
        .skipped
        .iter()
        .any(|s| s.detail.starts_with("snippets: ")));
}

#[test]
fn firefox_gets_a_default_search_engine_and_adds_only_engines_it_lacks() {
    let ddg = plan_one("firefox", &["search.default-engine"], &[], None, false);
    let se = &ddg
        .policies
        .iter()
        .find(|o| o.name == "SearchEngines")
        .unwrap()
        .desired;
    assert_eq!(se["Default"], "DuckDuckGo");
    assert_eq!(
        se["Add"],
        serde_json::json!([]),
        "a built-in engine is not added again"
    );
    let sp = plan_one(
        "firefox",
        &["search.default-engine"],
        &["search.default-engine.engine=startpage"],
        None,
        false,
    );
    let se = &sp
        .policies
        .iter()
        .find(|o| o.name == "SearchEngines")
        .unwrap()
        .desired;
    assert_eq!(
        se["Add"][0]["URLTemplate"],
        "https://www.startpage.com/sp/search?query={searchTerms}"
    );
}

#[test]
fn ublock_is_in_privacy_and_above_but_not_in_balanced() {
    // Task 0022: an extension installed by policy cannot be removed in the browser.
    let cat = Catalog::embedded().unwrap();
    let of = |preset: &str| {
        planner::select_features(
            &cat,
            &Selection {
                preset: preset.into(),
                ..Selection::default()
            },
        )
        .unwrap()
    };
    assert!(!of("balanced").contains(&"ext.adblock".to_owned()));
    for preset in ["privacy", "paranoid", "hardened", "fortress"] {
        assert!(of(preset).contains(&"ext.adblock".to_owned()), "{preset}");
    }
}

#[test]
fn a_plan_that_installs_an_extension_warns_that_it_cannot_be_uninstalled() {
    let p = plan_one("chrome", &["ext.adblock"], &[], None, false);
    assert!(p
        .messages
        .iter()
        .any(|m| m.severity == planner::Severity::Warning
            && m.text == planner::policy_extension_warning("ext.adblock")));
    let none = plan_one("chrome", &["ai.devtools"], &[], None, false);
    assert!(!none
        .messages
        .iter()
        .any(|m| m.text.contains(planner::POLICY_EXTENSION_NOTE)));
}
