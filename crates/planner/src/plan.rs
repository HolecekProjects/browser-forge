//! The planner proper: preset expansion, merge along `inherits`, safety filter, comparison with
//! the existing state. A pure function of its inputs; it never touches the machine.
//!
//! Merge rule for existing values (Chromium precedence): `HKLM` beats `HKCU` and mandatory beats
//! recommended. A *different* existing value in the **same** key, hive and level wins over ours and
//! is reported as a warning ("existing value won"); the same name set elsewhere is only an info.

use crate::chromium_prefs;
use crate::merge::{deep_merge, same};
use crate::params::{resolve, Resolved};
use crate::types::*;
use crate::userjs;
use catalog::{Browser, Catalog, Feature, Json, SafetyRules};
use detect::{Hive, Level};
use indexmap::IndexMap;
use std::path::Path;

const RESERVED: &str = "verify";

/// The preset name that selects no features at all (see [`select_features`]).
pub const NO_PRESET: &str = "none";

/// Expands the preset, add-ons and manual toggles into an ordered list of feature ids.
pub fn select_features(cat: &Catalog, sel: &Selection) -> Result<Vec<String>, PlanError> {
    // `none` is not a preset: it starts from an empty list, so a saved profile can name exactly
    // the features it wants.
    let mut ids = if sel.preset == NO_PRESET {
        Vec::new()
    } else {
        cat.expand_preset(&sel.preset)
            .ok_or_else(|| PlanError::UnknownPreset(sel.preset.clone()))?
    };
    for addon in &sel.addons {
        for f in cat
            .expand_preset(addon)
            .ok_or_else(|| PlanError::UnknownPreset(addon.clone()))?
        {
            if !ids.contains(&f) {
                ids.push(f);
            }
        }
    }
    for f in &sel.enable {
        cat.feature(f)
            .ok_or_else(|| PlanError::UnknownFeature(f.clone()))?;
        if !ids.contains(f) {
            ids.push(f.clone());
        }
    }
    for f in &sel.disable {
        cat.feature(f)
            .ok_or_else(|| PlanError::UnknownFeature(f.clone()))?;
        ids.retain(|x| x != f);
    }
    for a in &ids {
        for b in cat
            .feature(a)
            .map(|f| f.conflicts_with.as_slice())
            .unwrap_or_default()
        {
            if ids.contains(b) && a < b {
                return Err(PlanError::Conflict(a.clone(), b.clone()));
            }
        }
    }
    Ok(ids)
}

/// Plans every browser in `inputs` for the selection.
pub fn plan(
    cat: &Catalog,
    sel: &Selection,
    inputs: &[BrowserInput<'_>],
) -> Result<Plan, PlanError> {
    let features = select_features(cat, sel)?;
    let browsers = inputs
        .iter()
        .map(|i| plan_browser(cat, &features, i))
        .collect();
    Ok(Plan {
        preset: sel.preset.clone(),
        features,
        browsers,
    })
}

struct Wanted {
    value: Json,
    features: Vec<String>,
    /// Features that one of the contributing features `supersedes`; their differing values are
    /// intentionally overridden and not worth a warning.
    superseded: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Policy,
    Pref,
    /// A key of the Chromium `Preferences` file (a dotted path).
    FilePref,
}

pub fn plan_browser(cat: &Catalog, features: &[String], input: &BrowserInput<'_>) -> BrowserPlan {
    let b = input.browser;
    let (rules, _) = SafetyRules::new(&cat.safety);
    let mut plan = BrowserPlan {
        browser: b.id.clone(),
        name: b.name.clone(),
        engine: b.engine.clone(),
        detected: input.installed.is_some(),
        install: input.installed.map(|i| InstallInfo {
            scope: i.scope,
            version: i.version.clone(),
            dir: i.install_dir.clone(),
        }),
        policy_scope: None,
        requires_admin: false,
        policies: Vec::new(),
        policies_json_path: None,
        profiles: Vec::new(),
        skipped: Vec::new(),
        messages: Vec::new(),
        not_applicable: 0,
    };
    if input.installed.is_none() {
        note(
            &mut plan,
            Severity::Warning,
            "browser not detected on this machine; planned against an empty state".into(),
        );
    }
    note(
        &mut plan,
        Severity::Info,
        "policies unknown to the installed browser version are not filtered yet".into(),
    );

    let mut t = Targets::default();
    // A feature that `supersedes` another is processed first, so its value wins shared settings.
    let mut order: Vec<&Feature> = features.iter().filter_map(|id| cat.feature(id)).collect();
    order.sort_by_key(|f| f.supersedes.is_empty());
    for feat in order {
        if feat.apply.is_none()
            && (!feat.extensions.is_empty() || feat.id.as_deref() == Some(CUSTOM_EXTENSIONS))
        {
            collect_extensions(cat, features, feat, b, &rules, &mut t.policies, &mut plan);
            continue;
        }
        collect_feature(feat, b, &rules, &mut t, &mut plan);
    }

    match b.adapter.as_str() {
        "chromium-policy" => {
            plan_chromium(input, t.policies, &mut plan);
            plan_chromium_prefs(input, t.file_prefs, &mut plan);
            plan_chromium_flags(input, t.flags, &mut plan);
        }
        "gecko" => {
            plan_gecko(input, t.policies, t.prefs, &mut plan);
            plan_user_chrome(input, t.user_chrome, &mut plan);
        }
        other => note(
            &mut plan,
            Severity::Info,
            format!("adapter '{other}' is not available on Windows"),
        ),
    }
    plan
}

fn note(plan: &mut BrowserPlan, severity: Severity, text: String) {
    plan.messages.push(Message { severity, text });
}

/// What the features of one browser ask for, per mechanism, before it is planned.
#[derive(Default)]
struct Targets {
    policies: IndexMap<String, Wanted>,
    prefs: IndexMap<String, Wanted>,
    file_prefs: IndexMap<String, Wanted>,
    flags: IndexMap<String, Wanted>,
    user_chrome: IndexMap<String, Wanted>,
}

fn collect_feature(
    feat: &Feature,
    b: &Browser,
    rules: &SafetyRules,
    t: &mut Targets,
    plan: &mut BrowserPlan,
) {
    let id = feat.id.clone().unwrap_or_default();
    let skip = |plan: &mut BrowserPlan, kind: SkipKind, detail: String| {
        plan.skipped.push(Skip {
            feature: id.clone(),
            kind,
            detail,
        });
    };
    if feat.skip_for.contains(&b.id) {
        return skip(
            plan,
            SkipKind::SkipFor,
            format!("not meaningful for {}", b.name),
        );
    }
    let Some(apply) = &feat.apply else {
        if feat.extensions.is_empty() {
            plan.not_applicable += 1;
            return;
        }
        return skip(
            plan,
            SkipKind::NotImplemented,
            "extension installs are not planned yet".into(),
        );
    };

    // Merge the blocks this browser inherits, in order; later blocks (the overlay) win.
    let mut merged: IndexMap<String, Json> = IndexMap::new();
    for key in &b.inherits {
        let Some(block) = apply.get(key).and_then(Json::as_object) else {
            continue;
        };
        for (mech, content) in block {
            let Some(content) = content.as_object().filter(|_| mech != RESERVED) else {
                continue;
            };
            let slot = merged
                .entry(mech.clone())
                .or_insert_with(|| Json::Object(Default::default()));
            deep_merge(
                slot,
                &Json::Object(content.clone()),
                true,
                "",
                &mut Vec::new(),
            );
        }
    }
    let mut wrote_anything = false;
    for (mech, content) in merged {
        let Json::Object(map) = content else { continue };
        let settings: Vec<(String, Json)> =
            map.into_iter().filter(|(k, _)| k != RESERVED).collect();
        if settings.is_empty() {
            continue;
        }
        wrote_anything = true;
        match mech.as_str() {
            "policies" if b.has_capability("policies") => {
                for (name, value) in &settings {
                    settle(
                        Kind::Policy,
                        name,
                        value,
                        feat,
                        rules,
                        &mut t.policies,
                        plan,
                    );
                }
            }
            "prefs" if b.has_capability("prefs") => {
                for (name, value) in &settings {
                    settle(Kind::Pref, name, value, feat, rules, &mut t.prefs, plan);
                }
            }
            "prefs_file" if b.has_capability("prefs_file") && b.adapter == "chromium-policy" => {
                for (name, value) in &settings {
                    settle(
                        Kind::FilePref,
                        name,
                        value,
                        feat,
                        rules,
                        &mut t.file_prefs,
                        plan,
                    );
                }
            }
            // Shortcut settings are planned by `plan_shortcuts` (engine::compute_shortcuts) and
            // written by the shortcut adapter: nothing to plan or to skip here.
            "shortcut" if b.has_capability("shortcut") => {
                // Launch switches alone change nothing until there is a launcher to put them in.
                if settings.iter().all(|(k, _)| k == "args") {
                    skip(
                        plan,
                        SkipKind::NoCapability,
                        "its launch switch goes only into the per-profile launchers (app.profile-launchers); the browser has no setting for it".into(),
                    );
                }
            }
            // chrome://flags, kept in `User Data\Local State` (see `plan_chromium_flags`).
            // CSS snippets in the profile's `chrome\userChrome.css` (see `plan_user_chrome`).
            "userchrome" if b.has_capability("userchrome") && b.adapter == "gecko" => {
                for (name, value) in &settings {
                    settle(
                        Kind::FilePref,
                        name,
                        value,
                        feat,
                        rules,
                        &mut t.user_chrome,
                        plan,
                    );
                }
            }
            "flags" if b.has_capability("flags") && b.adapter == "chromium-policy" => {
                for (name, value) in &settings {
                    settle(Kind::FilePref, name, value, feat, rules, &mut t.flags, plan);
                }
            }
            "prefs" | "overrides_cfg" if b.has_capability("overrides_cfg") => {
                skip(
                    plan,
                    SkipKind::NotImplemented,
                    "librewolf.overrides.cfg is not planned yet".into(),
                );
            }
            m if b.has_capability(m) => skip(
                plan,
                SkipKind::NotImplemented,
                format!("'{m}' is not planned in this phase"),
            ),
            m => skip(
                plan,
                SkipKind::NoCapability,
                format!("{} does not support '{m}'", b.name),
            ),
        }
    }
    if !wrote_anything {
        plan.not_applicable += 1;
    }
}

/// `ProfilePlan::file` of the `userChrome.css` plan of a Gecko profile.
pub const USER_CHROME_FILE: &str = r"chrome\userChrome.css";

/// `userChrome.css`: the chosen snippets go into a Browser Forge block (between CSS comment
/// markers) of each chosen profile's `chrome\userChrome.css`; the rest of the file is kept. The
/// browser reads the file at start only if `toolkit.legacyUserProfileCustomizations.stylesheets`
/// is on, which the same feature sets in `user.js`. Written while the browser is closed.
fn plan_user_chrome(
    input: &BrowserInput<'_>,
    user_chrome: IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    if user_chrome.is_empty() {
        return;
    }
    let mut snippets: Vec<Json> = Vec::new();
    let mut features: Vec<String> = Vec::new();
    for (name, w) in &user_chrome {
        let items: Vec<Json> = match &w.value {
            Json::Array(a) => a.iter().filter(|v| v.is_string()).cloned().collect(),
            Json::String(s) => vec![Json::String(s.clone())],
            _ => Vec::new(),
        };
        if items.is_empty() {
            for f in &w.features {
                plan.skipped.push(Skip {
                    feature: f.clone(),
                    kind: SkipKind::Unresolved,
                    detail: format!("{name}: choose at least one CSS tweak"),
                });
            }
            continue;
        }
        snippets.extend(items);
        for f in &w.features {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
    }
    if features.is_empty() {
        return;
    }
    if input.profiles.is_empty() {
        note(
            plan,
            Severity::Info,
            "userChrome.css is not planned: no profile found or chosen".into(),
        );
        return;
    }
    for (profile, _) in input.profiles {
        plan.profiles.push(ProfilePlan {
            dir: profile.dir.clone(),
            name: profile.name.clone(),
            path: profile.path.clone(),
            ops: vec![PrefOp {
                features: features.clone(),
                name: "userChrome.css".into(),
                desired: Json::Array(snippets.clone()),
                existing: None,
                action: Action::Add,
                managed: true,
            }],
            file: Some(USER_CHROME_FILE.into()),
        });
    }
}

/// The Local State key that holds the chrome://flags entries.
pub const FLAGS_KEY: &str = "browser.enabled_labs_experiments";

/// One chrome://flags entry as Chromium stores it: `true` is the flag itself (an on/off flag),
/// a number N is `name@N` (choice N of the flag's list; for a feature flag 1 = Enabled,
/// 2 = Disabled). `false` writes nothing (the flag stays at its default).
fn flag_entry(name: &str, value: &Json) -> Result<Option<String>, String> {
    match value {
        Json::Bool(true) => Ok(Some(name.to_owned())),
        Json::Bool(false) | Json::Null => Ok(None),
        Json::Number(n) if n.as_u64().is_some_and(|n| n > 0) => Ok(Some(format!("{name}@{n}"))),
        other => Err(format!(
            "{name}: a chrome://flags value is true or a choice number, not {other}"
        )),
    }
}

/// The flag of a stored entry (`name@3` -> `name`).
fn flag_name(entry: &str) -> &str {
    entry.split_once('@').map_or(entry, |(n, _)| n)
}

/// chrome://flags: the entries go into `browser.enabled_labs_experiments` of `Local State`
/// (one file for all profiles; the browser reads it at start and rewrites it while it runs, so
/// it is written only while the browser is closed, like `Preferences`). The list keeps every
/// entry of other flags; an entry of the same flag is replaced. Revert puts the list back as it
/// was if it still holds what was written.
fn plan_chromium_flags(
    input: &BrowserInput<'_>,
    flags: IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    if flags.is_empty() {
        return;
    }
    let unplanned = |plan: &mut BrowserPlan, detail: &str| {
        for w in flags.values() {
            for f in &w.features {
                plan.skipped.push(Skip {
                    feature: f.clone(),
                    kind: SkipKind::Unresolved,
                    detail: detail.to_owned(),
                });
            }
        }
    };
    let Some((path, text)) = input.local_state else {
        return unplanned(plan, "no Local State file yet: start the browser once");
    };
    let root: Json = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(v @ Json::Object(_)) => v,
        _ => return unplanned(plan, "Local State is not a JSON object"),
    };
    let existing = chromium_prefs::get_path(&root, FLAGS_KEY).cloned();
    let mut list: Vec<Json> = match &existing {
        Some(Json::Array(a)) => a.clone(),
        None => Vec::new(),
        Some(_) => return unplanned(plan, "Local State: the flags entry is not a list"),
    };
    let mut features: Vec<String> = Vec::new();
    for (name, w) in &flags {
        match flag_entry(name, &w.value) {
            Ok(entry) => {
                list.retain(|e| e.as_str().is_none_or(|s| flag_name(s) != name));
                if let Some(entry) = entry {
                    list.push(Json::String(entry));
                }
                for f in &w.features {
                    if !features.contains(f) {
                        features.push(f.clone());
                    }
                }
            }
            Err(why) => {
                for f in &w.features {
                    plan.skipped.push(Skip {
                        feature: f.clone(),
                        kind: SkipKind::Unresolved,
                        detail: why.clone(),
                    });
                }
            }
        }
    }
    if features.is_empty() {
        return;
    }
    note(
        plan,
        Severity::Info,
        "chrome://flags (Local State) are written only while the browser is closed".into(),
    );
    let desired = Json::Array(list);
    let action = match &existing {
        Some(e) if same(e, &desired) => Action::Unchanged,
        Some(_) => Action::Change,
        None => Action::Add,
    };
    plan.profiles.push(ProfilePlan {
        dir: "Local State".into(),
        name: None,
        path: path.parent().map(Path::to_path_buf).unwrap_or_default(),
        ops: vec![PrefOp {
            features,
            name: FLAGS_KEY.into(),
            desired,
            existing,
            action,
            managed: true,
        }],
        file: Some("Local State".into()),
    });
}

/// The feature whose extensions the user lists (`list` parameter).
const CUSTOM_EXTENSIONS: &str = "ext.custom";

/// Extension installs, as the browser's own force-install policy (catalog `extensions.yaml`):
/// Chromium browsers `ExtensionInstallForcelist` (`id;update_url` of the browser's store),
/// Gecko `ExtensionSettings` (`force_installed` from addons.mozilla.org). The adapters write and
/// revert these like any other policy. A store entry may come `from` another store and may
/// `require` another feature (Edge: Chrome Web Store extensions, Manifest V2); without that
/// feature its `fallback_id` is used, or the extension is skipped with the reason.
/// `ext.custom` installs what its `list` parameter names: Chromium extension ids (`id` or
/// `id;update_url`), and for Gecko install URLs of .xpi files.
fn collect_extensions(
    cat: &Catalog,
    selected: &[String],
    feat: &Feature,
    b: &Browser,
    rules: &SafetyRules,
    policies: &mut IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    let id = feat.id.clone().unwrap_or_default();
    let skip = |plan: &mut BrowserPlan, kind: SkipKind, detail: String| {
        plan.skipped.push(Skip {
            feature: id.clone(),
            kind,
            detail,
        });
    };
    if feat.skip_for.contains(&b.id) {
        return skip(
            plan,
            SkipKind::SkipFor,
            format!("not meaningful for {}", b.name),
        );
    }
    let gecko = b.adapter == "gecko";
    if !gecko && b.adapter != "chromium-policy" || !b.has_capability("policies") {
        return skip(
            plan,
            SkipKind::NoCapability,
            format!("{} cannot install extensions by policy", b.name),
        );
    }
    let ext = &cat.extensions;
    let store_key = if gecko {
        "amo".to_owned()
    } else {
        ext.browser_store
            .get(&b.id)
            .cloned()
            .unwrap_or_else(|| "chrome_store".into())
    };
    let text = |v: Option<&Json>| v.and_then(Json::as_str).map(str::to_owned);
    let mut forcelist: Vec<Json> = Vec::new();
    let mut settings = serde_json::Map::new();
    let mut install_urls: Vec<Json> = Vec::new();

    for name in &feat.extensions {
        let Some(entry) = ext.extensions.get(name) else {
            skip(
                plan,
                SkipKind::Unresolved,
                format!("unknown extension '{name}'"),
            );
            continue;
        };
        let label = text(entry.get("name")).unwrap_or_else(|| name.clone());
        let Some(mut src) = entry.get(&store_key) else {
            skip(
                plan,
                SkipKind::NotInBrowser,
                format!("{label} is not in the store {} installs from", b.name),
            );
            continue;
        };
        let mut key = store_key.clone();
        let required = text(src.get("requires"));
        let missing = required
            .as_ref()
            .filter(|r| !selected.iter().any(|s| s == *r));
        if let Some(from) = text(src.get("from")) {
            if let Some(r) = missing {
                skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("{label} comes from another store: select {r} too"),
                );
                continue;
            }
            match entry.get(&from) {
                Some(other) => {
                    src = other;
                    key = from;
                }
                None => {
                    skip(
                        plan,
                        SkipKind::Unresolved,
                        format!("{label}: no '{from}' entry"),
                    );
                    continue;
                }
            }
        }
        let ext_id = match (missing, text(src.get("fallback_id"))) {
            (Some(_), Some(fallback)) => Some(fallback),
            (Some(r), None) => {
                skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("{label} needs {r} in this browser: select it too"),
                );
                continue;
            }
            (None, _) => text(src.get("id")),
        };
        let Some(ext_id) = ext_id else {
            skip(
                plan,
                SkipKind::Unresolved,
                format!("{label}: no extension id"),
            );
            continue;
        };
        let store = ext.stores.get(&key);
        if gecko {
            let (Some(slug), Some(url)) = (
                text(src.get("slug")),
                text(store.and_then(|s| s.get("install_url"))),
            ) else {
                skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("{label}: no install URL"),
                );
                continue;
            };
            settings.insert(
                ext_id,
                serde_json::json!({
                    "installation_mode": "force_installed",
                    "install_url": url.replace("{slug}", &slug),
                }),
            );
        } else {
            let Some(update) = text(store.and_then(|s| s.get("update_url"))) else {
                skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("{label}: no update URL"),
                );
                continue;
            };
            forcelist.push(Json::String(format!("{ext_id};{update}")));
        }
    }

    if id == CUSTOM_EXTENSIONS {
        let items: Vec<String> = feat
            .params
            .iter()
            .find(|p| p.id == "list")
            .and_then(|p| p.default.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::trim).map(str::to_owned))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if items.is_empty() {
            return skip(
                plan,
                SkipKind::Unresolved,
                "list: the extensions to install (Chromium: extension ids; Firefox: .xpi URLs)"
                    .into(),
            );
        }
        let update = text(ext.stores.get(&store_key).and_then(|s| s.get("update_url")));
        for item in items {
            if gecko {
                if item.starts_with("https://") {
                    install_urls.push(Json::String(item));
                } else {
                    skip(
                        plan,
                        SkipKind::Unresolved,
                        format!("'{item}': give an https:// URL of the .xpi file"),
                    );
                }
            } else if item.contains(';') {
                forcelist.push(Json::String(item));
            } else if item.len() == 32 && item.chars().all(|c| ('a'..='p').contains(&c)) {
                match &update {
                    Some(u) => forcelist.push(Json::String(format!("{item};{u}"))),
                    None => skip(
                        plan,
                        SkipKind::Unresolved,
                        format!("'{item}': no store URL"),
                    ),
                }
            } else {
                skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("'{item}' is not an extension id (32 letters a-p) or id;update_url"),
                );
            }
        }
    }

    let planned = !forcelist.is_empty() || !settings.is_empty() || !install_urls.is_empty();
    if !forcelist.is_empty() {
        settle(
            Kind::Policy,
            "ExtensionInstallForcelist",
            &Json::Array(forcelist),
            feat,
            rules,
            policies,
            plan,
        );
    }
    if !settings.is_empty() {
        settle(
            Kind::Policy,
            "ExtensionSettings",
            &Json::Object(settings),
            feat,
            rules,
            policies,
            plan,
        );
    }
    if !install_urls.is_empty() {
        settle(
            Kind::Policy,
            "Extensions",
            &serde_json::json!({ "Install": install_urls }),
            feat,
            rules,
            policies,
            plan,
        );
    }
    if planned {
        note(plan, Severity::Warning, policy_extension_warning(&id));
    }
}

/// The warning every plan that force-installs an extension carries (CLI preview and GUI).
pub fn policy_extension_warning(feature: &str) -> String {
    format!("{feature}: {POLICY_EXTENSION_NOTE}")
}

/// Why a force-installed extension matters: the browser offers no way to remove it.
pub const POLICY_EXTENSION_NOTE: &str =
    "an extension installed by policy cannot be uninstalled until the feature is reverted";

fn settle(
    kind: Kind,
    name: &str,
    value: &Json,
    feat: &Feature,
    rules: &SafetyRules,
    target: &mut IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    let id = feat.id.clone().unwrap_or_default();
    let skip = |plan: &mut BrowserPlan, kind: SkipKind, detail: String| {
        plan.skipped.push(Skip {
            feature: id.clone(),
            kind,
            detail,
        });
    };
    // `null` in a browser-specific block cancels a shared setting: this browser lacks it.
    if value.is_null() {
        let detail = format!("{name} does not exist in {}", plan.name);
        return skip(plan, SkipKind::NotInBrowser, detail);
    }
    let resolved = match resolve(value, &feat.params) {
        Resolved::Value(v) => v,
        Resolved::Omit => return,
        Resolved::Unresolved(why) => {
            return skip(plan, SkipKind::Unresolved, format!("{name}: {why}"))
        }
    };
    let forbidden = match kind {
        Kind::Policy => rules.policy_forbidden(name) || rules.value_forbidden(name, &resolved),
        Kind::Pref => rules.pref_forbidden(name),
        Kind::FilePref => {
            if !chromium_prefs::valid_key(name) {
                return skip(
                    plan,
                    SkipKind::Unresolved,
                    format!("{name} is not a valid preference path"),
                );
            }
            // Protected keys are never written, whatever the catalog says.
            chromium_prefs::mac_protected(name)
        }
    };
    if forbidden {
        skip(
            plan,
            SkipKind::Safety,
            format!("{name} is on the safety list"),
        );
        return note(
            plan,
            Severity::Warning,
            format!("{id}: {name} refused by the safety filter"),
        );
    }
    if kind == Kind::Pref && matches!(resolved, Json::Object(_) | Json::Array(_)) {
        return skip(
            plan,
            SkipKind::NotImplemented,
            format!("{name}: only scalar prefs can be written to user.js"),
        );
    }
    match target.get_mut(name) {
        Some(w) => {
            let mut conflicts = Vec::new();
            deep_merge(&mut w.value, &resolved, false, "", &mut conflicts);
            let intentional = w.superseded.contains(&id)
                || feat.supersedes.iter().any(|s| w.features.contains(s));
            if !conflicts.is_empty() && !intentional {
                let first = w.features.join(", ");
                note(
                    plan,
                    Severity::Warning,
                    format!(
                        "{name}: '{id}' sets a different value than {first}; the first one is kept"
                    ),
                );
            }
            if !w.features.contains(&id) {
                w.features.push(id.clone());
            }
            w.superseded.extend(feat.supersedes.iter().cloned());
        }
        None => {
            target.insert(
                name.to_owned(),
                Wanted {
                    value: resolved,
                    features: vec![id.clone()],
                    superseded: feat.supersedes.clone(),
                },
            );
        }
    }
}

/// Compares a planned value with the existing one in the same place.
fn decide(desired: &Json, existing: Option<&Json>) -> (Action, Json, Vec<String>) {
    let Some(ex) = existing else {
        return (Action::Add, desired.clone(), Vec::new());
    };
    if same(desired, ex) {
        return (Action::Unchanged, ex.clone(), Vec::new());
    }
    match (desired, ex) {
        (Json::Object(_), Json::Object(_)) | (Json::Array(_), Json::Array(_)) => {
            let mut merged = ex.clone();
            let mut conflicts = Vec::new();
            deep_merge(&mut merged, desired, false, "", &mut conflicts);
            if !same(&merged, ex) {
                (Action::Change, merged, conflicts)
            } else if conflicts.is_empty() {
                (Action::Unchanged, ex.clone(), conflicts)
            } else {
                (Action::KeepExisting, ex.clone(), conflicts)
            }
        }
        _ => (Action::KeepExisting, ex.clone(), Vec::new()),
    }
}

/// A dictionary policy is stored as JSON text in the registry; compare it as JSON.
fn normalize_existing(v: &Json, desired: &Json) -> Json {
    match (v, desired) {
        (Json::String(s), Json::Object(_) | Json::Array(_)) => {
            serde_json::from_str(s).unwrap_or_else(|_| v.clone())
        }
        _ => v.clone(),
    }
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Mandatory => "mandatory",
        Level::Recommended => "recommended",
    }
}

/// Lower wins: mandatory before recommended, then HKLM before HKCU.
fn precedence(hive: Hive, level: Level) -> u8 {
    u8::from(level == Level::Recommended) * 2 + u8::from(hive == Hive::CurrentUser)
}

fn show(v: &Json) -> String {
    let text = v.to_string();
    if text.chars().count() > 80 {
        format!("{}…", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

fn plan_chromium(
    input: &BrowserInput<'_>,
    policies: IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    let hive = input.scope.hive();
    plan.policy_scope = Some(input.scope);
    plan.requires_admin = input.scope == PolicyScope::Machine;
    let ours = precedence(hive, Level::Mandatory);
    for (name, w) in policies {
        let slot = |e: &&detect::PolicyEntry| {
            e.name == name && e.hive == hive && e.level == Level::Mandatory
        };
        let existing = input
            .chromium_policies
            .iter()
            .find(slot)
            .map(|e| normalize_existing(&e.value, &w.value));
        let (action, result, conflicts) = decide(&w.value, existing.as_ref());
        if let (Some(ex), true) = (
            &existing,
            action == Action::KeepExisting || !conflicts.is_empty(),
        ) {
            let at = if conflicts.is_empty() {
                String::new()
            } else {
                format!(" (differs at: {})", conflicts.join(", "))
            };
            note(
                plan,
                Severity::Warning,
                format!(
                    "existing value won: {} mandatory {name} = {}{at}; planned {} not applied",
                    hive.short(),
                    show(ex),
                    show(&w.value)
                ),
            );
        }
        for e in input
            .chromium_policies
            .iter()
            .filter(|e| e.name == name && !slot(e))
        {
            let other = normalize_existing(&e.value, &w.value);
            if same(&other, &w.value) {
                continue;
            }
            let effective = if precedence(e.hive, e.level) < ours {
                "that value"
            } else {
                "the planned value"
            };
            note(
                plan,
                Severity::Info,
                format!(
                    "{name} is also set in {} {} = {}; with Chromium precedence (HKLM over HKCU, mandatory over recommended) {effective} is effective",
                    e.hive.short(),
                    level_name(e.level),
                    show(&other)
                ),
            );
        }
        if MANAGED_ONLY.contains(&name.as_str()) {
            note(
                plan,
                Severity::Warning,
                format!(
                    "{name}: Chromium browsers on Windows apply this policy only on a computer joined to a domain or enrolled in device management (MDM); elsewhere the policy page shows it as blocked and it has no effect"
                ),
            );
        }
        plan.policies.push(PolicyOp {
            features: w.features,
            name,
            desired: w.value,
            existing,
            result,
            action,
            hive: Some(hive),
            level: Some(Level::Mandatory),
        });
    }
}

/// Policies Chromium browsers honour on Windows only when the computer is managed (joined to a
/// domain or enrolled in MDM). Verified on Edge 158 and Brave 1.100 (task 0017): the policy page
/// shows "This policy is blocked, its value will be ignored".
const MANAGED_ONLY: &[&str] = &[
    "HomepageLocation",
    "HomepageIsNewTabPage",
    "NewTabPageLocation",
    "RestoreOnStartup",
    "RestoreOnStartupURLs",
    "DefaultSearchProviderEnabled",
    "MetricsReportingEnabled",
    "SiteSearchSettings",
];

/// Chromium `Preferences` keys, per profile. The second element of each profile is the text of its
/// `Preferences` file (`None` if there is none yet).
fn plan_chromium_prefs(
    input: &BrowserInput<'_>,
    file_prefs: IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    if file_prefs.is_empty() {
        return;
    }
    if input.profiles.is_empty() {
        note(
            plan,
            Severity::Info,
            "settings kept in the profile's Preferences file are not planned: no profile found or chosen".into(),
        );
        return;
    }
    note(
        plan,
        Severity::Info,
        "settings kept in the Preferences file are written only while the browser is closed".into(),
    );
    for (profile, text) in input.profiles {
        let Some(text) = text else {
            note(
                plan,
                Severity::Warning,
                format!(
                    "profile {}: no Preferences file yet (start the browser once); its settings are skipped",
                    profile.dir
                ),
            );
            continue;
        };
        let root: Json = match serde_json::from_str(text) {
            Ok(v @ Json::Object(_)) => v,
            _ => {
                note(
                    plan,
                    Severity::Warning,
                    format!(
                        "profile {}: the Preferences file is not a JSON object; nothing is planned for it",
                        profile.dir
                    ),
                );
                continue;
            }
        };
        let mut ops = Vec::new();
        for (name, w) in &file_prefs {
            let existing = chromium_prefs::get_path(&root, name).cloned();
            // A parent that exists but is not an object cannot hold the key.
            let blocked = chromium_prefs::parent_blocked(&root, name);
            let action = match (&existing, blocked) {
                (_, true) => {
                    note(
                        plan,
                        Severity::Warning,
                        format!(
                            "profile {}: {name} cannot be set, a part of its path holds a value that is not an object",
                            profile.dir
                        ),
                    );
                    Action::KeepExisting
                }
                (Some(e), _) if same(e, &w.value) => Action::Unchanged,
                (Some(_), _) => Action::Change,
                (None, _) => Action::Add,
            };
            ops.push(PrefOp {
                features: w.features.clone(),
                name: name.clone(),
                desired: w.value.clone(),
                existing,
                action,
                managed: true,
            });
        }
        plan.profiles.push(ProfilePlan {
            dir: profile.dir.clone(),
            name: profile.name.clone(),
            path: profile.path.clone(),
            ops,
            file: None,
        });
    }
}

fn plan_gecko(
    input: &BrowserInput<'_>,
    policies: IndexMap<String, Wanted>,
    prefs: IndexMap<String, Wanted>,
    plan: &mut BrowserPlan,
) {
    let state = input.gecko;
    if !policies.is_empty() {
        plan.policies_json_path = state.map(|g| g.policies_json_path.clone());
        plan.requires_admin = input
            .installed
            .is_none_or(|i| i.scope == detect::Scope::Machine);
    }
    let existing_policies = match state.and_then(|g| g.policies_json.as_deref()) {
        None => serde_json::Map::new(),
        Some(text) => match serde_json::from_str::<Json>(text) {
            Ok(v) => v
                .get("policies")
                .and_then(Json::as_object)
                .cloned()
                .unwrap_or_default(),
            Err(e) => {
                note(plan, Severity::Warning, format!("existing policies.json is not valid JSON ({e}); it has to be fixed before anything can be merged"));
                serde_json::Map::new()
            }
        },
    };
    for (name, w) in policies {
        // Gecko merges the registry with policies.json per top-level policy and the registry wins
        // outright (no merging inside a policy), so a policy the registry sets is not written.
        if let Some(reg) = state.and_then(|g| g.registry_policies.iter().find(|p| p.name == name)) {
            let existing = normalize_existing(&reg.value, &w.value);
            let action = if same(&existing, &w.value) {
                Action::Unchanged
            } else {
                note(
                    plan,
                    Severity::Warning,
                    format!(
                        "conflict: {name} is set in the registry ({}) = {}; the registry wins over policies.json, so planned {} is not written",
                        reg.source,
                        show(&existing),
                        show(&w.value)
                    ),
                );
                Action::KeepExisting
            };
            plan.policies.push(PolicyOp {
                features: w.features,
                name,
                desired: w.value,
                result: existing.clone(),
                existing: Some(existing),
                action,
                hive: None,
                level: None,
            });
            continue;
        }
        let existing = existing_policies.get(&name).cloned();
        let (action, result, conflicts) = decide(&w.value, existing.as_ref());
        if let (Some(ex), true) = (
            &existing,
            action == Action::KeepExisting || !conflicts.is_empty(),
        ) {
            note(
                plan,
                Severity::Warning,
                format!(
                    "existing value won: policies.json {name} = {}; planned {} not applied",
                    show(ex),
                    show(&w.value)
                ),
            );
        }
        plan.policies.push(PolicyOp {
            features: w.features,
            name,
            desired: w.value,
            existing,
            result,
            action,
            hive: None,
            level: None,
        });
    }

    for (profile, text) in input.profiles {
        let current = text.as_deref().map(userjs::parse).unwrap_or_default();
        let mut ops = Vec::new();
        for (name, w) in &prefs {
            let (action, existing, managed) = match (
                current.outside.get(name),
                current.inside.get(name),
            ) {
                (Some(o), _) if *o == w.value => (Action::Unchanged, Some(o.clone()), false),
                (Some(o), _) => {
                    note(plan, Severity::Warning, format!("existing value won: user.js (outside the managed block) {name} = {}; planned {} not applied", show(o), show(&w.value)));
                    (Action::KeepExisting, Some(o.clone()), false)
                }
                (None, Some(i)) if *i == w.value => (Action::Unchanged, Some(i.clone()), true),
                (None, Some(i)) => (Action::Change, Some(i.clone()), true),
                (None, None) => (Action::Add, None, true),
            };
            ops.push(PrefOp {
                features: w.features.clone(),
                name: name.clone(),
                desired: w.value.clone(),
                existing,
                action,
                managed,
            });
        }
        plan.profiles.push(ProfilePlan {
            dir: profile.dir.clone(),
            name: profile.name.clone(),
            path: profile.path.clone(),
            ops,
            file: None,
        });
    }
    if !prefs.is_empty() {
        note(
            plan,
            Severity::Info,
            "values already stored in prefs.js (not user.js) are not compared".into(),
        );
    }
}
