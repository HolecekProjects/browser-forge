//! `chromium-policy` adapter, Windows: a plan as registry entries and as `.reg` text.
//!
//! Encoding follows Chromium: booleans and integers are `REG_DWORD`, strings `REG_SZ`, a list of
//! strings a sub-key with values named `1`, `2`, `3`, …, and dictionary policies (or anything else)
//! a JSON string. These functions only *describe* the entries; nothing is written anywhere.

use catalog::{Browser, Json};
use detect::{Hive, Level};
use planner::{Action, BrowserPlan};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum RegData {
    Dword(u32),
    String(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RegistryEntry {
    pub hive: Hive,
    /// Key below the hive, e.g. `SOFTWARE\Policies\Google\Chrome`.
    pub key: String,
    pub name: String,
    pub data: RegData,
    /// Catalog features that asked for this setting.
    pub features: Vec<String>,
    /// What the plan intended for the policy this entry belongs to (add or change).
    pub action: Action,
}

impl RegistryEntry {
    /// `HKLM\SOFTWARE\...` form for display.
    pub fn full_key(&self) -> String {
        format!("{}\\{}", self.hive.short(), self.key)
    }
}

/// The policy key of a browser (`SOFTWARE\Policies\Google\Chrome`), without hive.
pub fn policy_key(browser: &Browser, level: Level) -> Option<String> {
    let (_, path) = browser.policy_store.get("windows")?.split_once('\\')?;
    Some(match level {
        Level::Mandatory => path.to_owned(),
        Level::Recommended => format!("{path}\\Recommended"),
    })
}

/// Entries for every policy the plan would add or change.
pub fn registry_entries(browser: &Browser, plan: &BrowserPlan) -> Vec<RegistryEntry> {
    let mut out = Vec::new();
    for op in plan
        .policies
        .iter()
        .filter(|o| matches!(o.action, Action::Add | Action::Change))
    {
        let (Some(hive), Some(level)) = (op.hive, op.level) else {
            continue;
        };
        let Some(key) = policy_key(browser, level) else {
            continue;
        };
        match &op.result {
            Json::Array(items) if !items.is_empty() && items.iter().all(Json::is_string) => {
                for (i, item) in items.iter().enumerate() {
                    out.push(RegistryEntry {
                        hive,
                        key: format!("{key}\\{}", op.name),
                        name: (i + 1).to_string(),
                        data: RegData::String(item.as_str().unwrap_or_default().to_owned()),
                        features: op.features.clone(),
                        action: op.action,
                    });
                }
            }
            value => out.push(RegistryEntry {
                hive,
                key: key.clone(),
                name: op.name.clone(),
                data: encode(value),
                features: op.features.clone(),
                action: op.action,
            }),
        }
    }
    out
}

fn encode(value: &Json) -> RegData {
    match value {
        Json::Bool(b) => RegData::Dword(u32::from(*b)),
        Json::Number(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map_or_else(|| RegData::String(value.to_string()), RegData::Dword),
        Json::String(s) => RegData::String(s.clone()),
        other => RegData::String(other.to_string()),
    }
}

fn hive_long(h: Hive) -> &'static str {
    match h {
        Hive::LocalMachine => "HKEY_LOCAL_MACHINE",
        Hive::CurrentUser => "HKEY_CURRENT_USER",
    }
}

pub(crate) fn reg_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Text of a `.reg` file (Registry Editor 5.00). Save it as UTF-16 LE with BOM for `regedit`.
pub fn render_reg_file(entries: &[RegistryEntry]) -> String {
    let mut keys: Vec<(Hive, &str, Vec<&RegistryEntry>)> = Vec::new();
    for e in entries {
        match keys
            .iter_mut()
            .find(|(h, k, _)| *h == e.hive && *k == e.key)
        {
            Some((_, _, list)) => list.push(e),
            None => keys.push((e.hive, &e.key, vec![e])),
        }
    }
    let mut out = String::from("Windows Registry Editor Version 5.00\r\n");
    for (hive, key, list) in keys {
        out.push_str(&format!("\r\n[{}\\{key}]\r\n", hive_long(hive)));
        for e in list {
            let value = match &e.data {
                RegData::Dword(n) => format!("dword:{n:08x}"),
                RegData::String(s) => format!("\"{}\"", reg_escape(s)),
            };
            out.push_str(&format!("\"{}\"={value}\r\n", reg_escape(&e.name)));
        }
    }
    out
}
