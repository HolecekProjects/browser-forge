//! Existing browser policies, read-only.

use crate::browsers::{InstalledBrowser, Profile};
use crate::system::{reg_join, Hive, RegKeyData, RegValue, System};
use catalog::{Browser, Json};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Mandatory,
    Recommended,
}

/// One policy value found in the registry. Booleans appear as `0` / `1` (DWORD); dictionary
/// policies as JSON text. The planner normalises both when it compares.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PolicyEntry {
    pub hive: Hive,
    pub level: Level,
    pub name: String,
    pub value: Json,
}

/// Chromium-family policies under `HKLM` and `HKCU`, mandatory and `Recommended`.
pub fn read_chromium_policies(sys: &dyn System, browser: &Browser) -> Vec<PolicyEntry> {
    let Some(path) = browser
        .policy_store
        .get("windows")
        .and_then(|s| s.split_once('\\'))
        .map(|(_, p)| p)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for hive in [Hive::LocalMachine, Hive::CurrentUser] {
        read_level(sys, hive, path, Level::Mandatory, &mut out);
        read_level(
            sys,
            hive,
            &reg_join(path, "Recommended"),
            Level::Recommended,
            &mut out,
        );
    }
    out
}

fn read_level(sys: &dyn System, hive: Hive, path: &str, level: Level, out: &mut Vec<PolicyEntry>) {
    let Some(key) = sys.registry_key(hive, path) else {
        return;
    };
    for (name, value) in &key.values {
        out.push(PolicyEntry {
            hive,
            level,
            name: name.clone(),
            value: reg_to_json(value),
        });
    }
    for sub in &key.subkeys {
        if level == Level::Mandatory && sub.eq_ignore_ascii_case("Recommended") {
            continue;
        }
        if let Some(list) = sys
            .registry_key(hive, &reg_join(path, sub))
            .and_then(|k| list_values(&k))
        {
            out.push(PolicyEntry {
                hive,
                level,
                name: sub.clone(),
                value: Json::Array(list),
            });
        }
    }
}

/// A list policy is a sub-key whose values are named `1`, `2`, `3`, …
fn list_values(key: &RegKeyData) -> Option<Vec<Json>> {
    let mut items: Vec<(u32, Json)> = Vec::new();
    for (name, value) in &key.values {
        items.push((name.parse().ok()?, reg_to_json(value)));
    }
    items.sort_by_key(|(n, _)| *n);
    (!items.is_empty()).then(|| items.into_iter().map(|(_, v)| v).collect())
}

fn reg_to_json(v: &RegValue) -> Json {
    match v {
        RegValue::Dword(n) => Json::from(*n),
        RegValue::Str(s) => Json::String(s.clone()),
        // Content not read; `null` is "something" for the emptiness rule, like in Gecko.
        RegValue::Other => Json::Null,
    }
}

/// A policy the Windows registry supplies to a Gecko browser. Gecko merges the registry with
/// `policies.json` per top-level policy and the registry wins, so a name listed here makes the
/// same name in `policies.json` ineffective.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RegistryPolicy {
    pub name: String,
    /// Where it was read, e.g. `HKLM\SOFTWARE\Policies\BrowserWorks\Waterfox`.
    pub source: String,
    pub value: Json,
}

/// What the Gecko adapter needs to know before it plans `policies.json` and `user.js`.
#[derive(Clone, Debug, Serialize)]
pub struct GeckoState {
    pub policies_json_path: PathBuf,
    pub policies_json: Option<String>,
    /// Policies the registry supplies to this browser. Empty when the registry has none, **or when
    /// everything there is empty** (a key such as `Mozilla\Firefox\Certificates` without values):
    /// Gecko ignores an empty registry source entirely, so `policies.json` is then the only one.
    pub registry_policies: Vec<RegistryPolicy>,
}

/// The name Gecko uses for the registry key: `Name=` in the `[App]` section of `application.ini`
/// (`Services.appinfo.name`), falling back to the catalog name.
fn application_name(sys: &dyn System, def: &Browser, installed: &InstalledBrowser) -> String {
    sys.read_to_string(&installed.install_dir.join("application.ini"))
        .ok()
        .and_then(|text| {
            let mut in_app = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') {
                    in_app = line.eq_ignore_ascii_case("[App]");
                } else if in_app {
                    if let Some(name) = line.strip_prefix("Name=") {
                        return Some(name.trim().to_owned()).filter(|n| !n.is_empty());
                    }
                }
            }
            None
        })
        .unwrap_or_else(|| def.name.clone())
}

/// Gecko's `isEmptyObject`: objects whose members are all empty objects are empty; anything else
/// (a value of any type, even `""`, or a list) counts as something.
fn is_empty_tree(v: &Json) -> bool {
    match v {
        Json::Object(map) => map.values().all(is_empty_tree),
        _ => false,
    }
}

/// Reads a registry key the way Gecko's `WindowsGPOParser` does: values and sub-keys become the
/// members of an object; a first member named `1` makes it a list.
fn registry_tree(sys: &dyn System, hive: Hive, path: &str) -> Option<Json> {
    let key = sys.registry_key(hive, path)?;
    if key.values.keys().next().is_some_and(|n| n == "1") {
        return Some(Json::Array(key.values.values().map(reg_to_json).collect()));
    }
    let mut members: Vec<(String, Json)> = key
        .values
        .iter()
        .map(|(n, v)| (n.clone(), reg_to_json(v)))
        .collect();
    let mut subkeys = key.subkeys.clone();
    subkeys.sort();
    if subkeys.first().is_some_and(|n| n == "1") {
        let list = subkeys
            .iter()
            .filter_map(|n| registry_tree(sys, hive, &reg_join(path, n)))
            .collect();
        return Some(Json::Array(list));
    }
    for name in &subkeys {
        if let Some(child) = registry_tree(sys, hive, &reg_join(path, name)) {
            members.push((name.clone(), child));
        }
    }
    Some(Json::Object(members.into_iter().collect()))
}

/// The registry policies Gecko applies: the user hive first, then the machine hive (later wins per
/// top-level name), for every vendor key the browser reads. All of it is dropped if empty.
fn registry_policies(
    sys: &dyn System,
    def: &Browser,
    installed: &InstalledBrowser,
) -> Vec<RegistryPolicy> {
    let app = application_name(sys, def, installed);
    let vendors: Vec<String> = if def.registry_vendors.is_empty() {
        vec!["Mozilla".into()]
    } else {
        def.registry_vendors.clone()
    };
    let mut merged: Vec<RegistryPolicy> = Vec::new();
    for hive in [Hive::CurrentUser, Hive::LocalMachine] {
        for vendor in &vendors {
            let path = format!(r"SOFTWARE\Policies\{vendor}\{app}");
            let Some(Json::Object(tree)) = registry_tree(sys, hive, &path) else {
                continue;
            };
            let source = format!(r"{}\{path}", hive.short());
            for (name, value) in tree {
                let policy = RegistryPolicy {
                    name: name.clone(),
                    source: source.clone(),
                    value,
                };
                match merged.iter_mut().find(|p| p.name == name) {
                    Some(slot) => *slot = policy,
                    None => merged.push(policy),
                }
            }
        }
    }
    let everything = Json::Object(
        merged
            .iter()
            .map(|p| (p.name.clone(), p.value.clone()))
            .collect(),
    );
    if is_empty_tree(&everything) {
        Vec::new()
    } else {
        merged
    }
}

pub fn read_gecko_state(
    sys: &dyn System,
    def: &Browser,
    installed: &InstalledBrowser,
) -> GeckoState {
    let path = installed
        .install_dir
        .join("distribution")
        .join("policies.json");
    GeckoState {
        policies_json: sys.read_to_string(&path).ok(),
        policies_json_path: path,
        registry_policies: registry_policies(sys, def, installed),
    }
}

/// Current `Preferences` file of a Chromium profile (the text, not parsed), if it has one.
pub fn read_preferences(sys: &dyn System, profile: &Profile) -> Option<String> {
    sys.read_to_string(&profile.path.join("Preferences")).ok()
}

/// Current `user.js` of a profile, if it has one.
pub fn read_user_js(sys: &dyn System, profile: &Profile) -> Option<String> {
    sys.read_to_string(&profile.path.join("user.js")).ok()
}
