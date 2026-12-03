//! A plan must never contain a policy the target browser does not have.
//!
//! The upstream inventories in `research/*-policies.csv` say which policies each browser knows.
//! `tools/inventory.py check` enforces this on the catalog source; these tests enforce it on what
//! the planner actually produces, for every preset and every browser that can be written. The
//! planner targets Windows, so for Chromium and Brave "has the policy" means "has it on Windows".

use catalog::Catalog;
use planner::{plan, BrowserInput, PolicyScope, Selection};
use std::collections::HashSet;
use std::path::Path;

/// Policy names that are not removed / obsolete upstream.
fn live(file: &str) -> HashSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../research")
        .join(file);
    let mut reader =
        csv::Reader::from_path(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let headers = reader.headers().unwrap().clone();
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("{file}: no column {name}"))
    };
    let (policy, status) = (col("policy"), col("status"));
    // Edge's inventory (from its ADMX) also says at which levels a policy exists; apply writes
    // Mandatory, so a policy that exists only as Recommended is not usable.
    let levels = headers.iter().position(|h| h == "levels");
    // Chromium's and Brave's inventories say on which OSes a policy exists; the planner targets
    // Windows only, so a policy without `win` is not usable (Edge's ADMX is Windows-only already).
    let platforms = headers.iter().position(|h| h == "platforms");
    // A cloud-only policy is accepted by the browser only from cloud management; a registry value
    // is ignored ("not set by a cloud source" in chrome://policy), so it must not be planned.
    let cloud_only = headers.iter().position(|h| h == "cloud_only");
    reader
        .records()
        .map(Result::unwrap)
        .filter(|r| !matches!(r.get(status).unwrap_or(""), "removed" | "obsolete"))
        .filter(|r| levels.is_none_or(|i| r[i].contains("mandatory")))
        .filter(|r| platforms.is_none_or(|i| r[i].split('/').any(|p| p == "win")))
        .filter(|r| cloud_only.is_none_or(|i| &r[i] != "yes"))
        .map(|r| r[policy].to_owned())
        .collect()
}

fn planned(cat: &Catalog, browser: &str, preset: &str) -> Vec<(String, Vec<String>)> {
    let def = cat.browser(browser).unwrap();
    let input = BrowserInput {
        browser: def,
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let addons = cat.presets.addons.keys().cloned().collect();
    let sel = Selection {
        preset: preset.into(),
        addons,
        ..Selection::default()
    };
    let p = plan(cat, &sel, &[input]).unwrap();
    p.browsers[0]
        .policies
        .iter()
        .map(|o| (o.name.clone(), o.features.clone()))
        .collect()
}

#[test]
fn no_preset_plans_a_policy_the_browser_does_not_have() {
    let cat = Catalog::embedded().unwrap();
    let chromium = live("chromium-policies.csv");
    let edge = live("edge-policies.csv");
    let brave: HashSet<String> = live("brave-policies.csv")
        .union(&chromium)
        .cloned()
        .collect();
    // Each browser against the inventory it must be covered by.
    let inventories: [(&str, &HashSet<String>); 4] = [
        ("edge", &edge),
        ("brave", &brave),
        ("chrome", &chromium),
        ("chromium", &chromium),
    ];
    let mut offenders = Vec::new();
    for preset in cat.presets.presets.keys() {
        for (browser, inventory) in inventories {
            for (policy, features) in planned(&cat, browser, preset) {
                if !inventory.contains(&policy) {
                    offenders.push(format!(
                        "{browser} / {preset}: {policy} ({})",
                        features.join(", ")
                    ));
                }
            }
        }
    }
    offenders.sort();
    offenders.dedup();
    assert!(
        offenders.is_empty(),
        "policies planned for a browser that does not have them:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_inventories_are_read_correctly() {
    // Guards the test above against silently reading nothing.
    let edge = live("edge-policies.csv");
    assert!(
        edge.len() > 500
            && edge.contains("FavoritesBarEnabled")
            && edge.contains("InPrivateModeAvailability")
    );
    assert!(
        !edge.contains("BrowserLabsEnabled"),
        "a Chrome-only policy must not be in Edge's inventory"
    );
    // Not defined for Windows in the Edge ADMX, or only at the Recommended level.
    for gone in [
        "EdgeCopilotEnabled",
        "NTPContentSuggestionsEnabled",
        "DefaultDownloadDirectory",
    ] {
        assert!(
            !edge.contains(gone),
            "{gone} must not be in Edge's inventory"
        );
    }
    let chromium = live("chromium-policies.csv");
    assert!(chromium.contains("BrowserLabsEnabled"));
    // Platform column: Windows policies are in, macOS-only / Linux-only ones are out.
    assert!(chromium.contains("DefaultBrowserSettingEnabled"));
    // Cloud-only policies are not usable from the registry.
    assert!(!chromium.contains("GenAiDefaultSettings"));
    for other_os in ["WarnBeforeQuittingEnabled", "SystemTitleBarEnabled"] {
        assert!(
            !chromium.contains(other_os),
            "{other_os} does not exist on Windows"
        );
    }
}

/// The five policies Edge does not know that used to be planned for it.
const NOT_IN_EDGE: [&str; 5] = [
    "BrowserLabsEnabled",
    "HideWebStoreIcon",
    "HistoryClustersVisible",
    "PromotionsEnabled",
    "ShowAppsShortcutInBookmarkBar",
];

#[test]
fn edge_plans_none_of_the_five_known_offenders_in_any_preset() {
    let cat = Catalog::embedded().unwrap();
    for preset in cat.presets.presets.keys() {
        let names: Vec<String> = planned(&cat, "edge", preset)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert!(!names.is_empty(), "{preset}");
        for bad in NOT_IN_EDGE {
            assert!(
                !names.iter().any(|n| n == bad),
                "{preset}: Edge plan contains {bad}"
            );
        }
    }
    // They are still planned where the browser has them.
    let chromium = planned(&cat, "chromium", "minimal");
    for bad in NOT_IN_EDGE {
        assert!(
            chromium.iter().any(|(n, _)| n == bad),
            "chromium minimal should still plan {bad}"
        );
    }
}

#[test]
fn the_edge_plan_reports_what_it_left_out() {
    let cat = Catalog::embedded().unwrap();
    let def = cat.browser("edge").unwrap();
    let input = BrowserInput {
        browser: def,
        installed: None,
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
    let skipped = &p.browsers[0].skipped;
    let detail = |name: &str| {
        skipped
            .iter()
            .find(|s| s.detail.starts_with(name))
            .map(|s| (s.feature.clone(), s.kind))
    };
    assert!(
        matches!(detail("PromotionsEnabled"), Some((f, planner::SkipKind::NotInBrowser)) if f == "promo.browser-promotions")
    );
    assert!(
        detail("BrowserLabsEnabled").is_none(),
        "a feature skipped for Edge is not even looked at"
    );
    assert!(skipped
        .iter()
        .any(|s| s.feature == "ui.chrome-labs" && s.kind == planner::SkipKind::SkipFor));
    assert!(skipped
        .iter()
        .any(|s| s.feature == "ui.chrome-clutter" && s.kind == planner::SkipKind::SkipFor));
}

#[test]
fn edge_uses_its_own_name_for_forced_private_mode() {
    // Edge's InPrivateModeAvailability takes the same 0 / 1 / 2 as Chromium's
    // IncognitoModeAvailability (2 = forced), checked against the Edge policy reference.
    let cat = Catalog::embedded().unwrap();
    let def = cat.browser("edge").unwrap();
    let input = BrowserInput {
        browser: def,
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let sel = Selection {
        preset: "minimal".into(),
        enable: vec!["hard.always-private".into()],
        ..Selection::default()
    };
    let p = plan(&cat, &sel, &[input]).unwrap();
    let policies = &p.browsers[0].policies;
    let value = |n: &str| {
        policies
            .iter()
            .find(|o| o.name == n)
            .map(|o| o.desired.clone())
    };
    assert_eq!(
        value("InPrivateModeAvailability"),
        Some(serde_json::json!(2))
    );
    assert_eq!(value("IncognitoModeAvailability"), None);
    // Other Chromium browsers keep the Chromium name.
    let chromium = planned(&cat, "chromium", "fortress");
    assert!(chromium
        .iter()
        .any(|(n, _)| n == "IncognitoModeAvailability"));
    assert!(!chromium
        .iter()
        .any(|(n, _)| n == "InPrivateModeAvailability"));
}

/// The two new-tab-page features, enabled on top of a preset, for one browser: policy names and
/// values that are planned.
fn newtab_policies(cat: &Catalog, browser: &str) -> Vec<(String, serde_json::Value)> {
    let input = BrowserInput {
        browser: cat.browser(browser).unwrap(),
        installed: None,
        scope: PolicyScope::Machine,
        chromium_policies: &[],
        gecko: None,
        profiles: &[],
        local_state: None,
    };
    let sel = Selection {
        preset: "minimal".into(),
        enable: vec![
            "look.newtab-background".into(),
            "look.newtab-top-sites".into(),
        ],
        ..Selection::default()
    };
    let p = plan(cat, &sel, &[input]).unwrap();
    p.browsers[0]
        .policies
        .iter()
        .filter(|o| o.features.iter().any(|f| f.starts_with("look.newtab")))
        .map(|o| (o.name.clone(), o.desired.clone()))
        .collect()
}

#[test]
fn new_tab_page_policies_are_the_ones_each_browser_has() {
    let cat = Catalog::embedded().unwrap();
    // Edge has its own policies and does not get the Chromium one.
    assert_eq!(
        newtab_policies(&cat, "edge"),
        [
            (
                "NewTabPageAllowedBackgroundTypes".to_owned(),
                serde_json::json!(3)
            ),
            (
                "NewTabPageQuickLinksEnabled".to_owned(),
                serde_json::json!(false)
            )
        ]
    );
    // Chrome and Chromium get the Chromium one, and nothing for the shortcut tiles.
    for id in ["chrome", "chromium"] {
        assert_eq!(
            newtab_policies(&cat, id),
            [(
                "NTPCustomBackgroundEnabled".to_owned(),
                serde_json::json!(false)
            )],
            "{id}"
        );
    }
    // Brave has its own new tab page: skipped.
    assert!(newtab_policies(&cat, "brave").is_empty());
}

#[test]
fn no_catalog_preferences_key_is_protected() {
    let cat = Catalog::embedded().unwrap();
    let mut seen = 0;
    for (_, feat) in cat.features() {
        let Some(apply) = &feat.apply else { continue };
        for (_, block) in apply {
            let Some(keys) = block.get("prefs_file").and_then(|v| v.as_object()) else {
                continue;
            };
            for key in keys.keys() {
                seen += 1;
                assert!(
                    planner::chromium_prefs::valid_key(key)
                        && !planner::chromium_prefs::mac_protected(key),
                    "{:?}: {key} is protected or not a valid path",
                    feat.id
                );
            }
        }
    }
    assert!(seen >= 5, "the catalog has prefs_file keys: {seen}");
}
