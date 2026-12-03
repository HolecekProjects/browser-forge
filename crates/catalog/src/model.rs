//! Serde models of the catalog YAML files.
//!
//! Fields that `tools/catalog.py` validates by hand (`id`, `title`, `risk`) are kept optional /
//! stringly typed on purpose, so that a bad value becomes a *validation message* with the same
//! wording as the Python tool instead of an opaque parse error.

use indexmap::IndexMap;
use serde::Deserialize;

/// Policy / pref values. Insertion order is preserved (catalog order).
pub type Json = serde_json::Value;
/// Operating system (`windows`, `linux`, `macos`) -> path or registry key.
pub type OsMap = IndexMap<String, String>;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowsersFile {
    pub browsers: Vec<Browser>,
    #[serde(default)]
    pub deferred: Vec<Skipped>,
    #[serde(default)]
    pub excluded: Vec<Skipped>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skipped {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Browser {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub adapter: String,
    /// Feature blocks (`apply.<key>`) this browser consumes, in merge order.
    pub inherits: Vec<String>,
    pub capabilities: Vec<String>,
    pub phase: u8,
    pub verified: bool,
    #[serde(default)]
    pub policy_store: OsMap,
    #[serde(default)]
    pub user_data: OsMap,
    #[serde(default)]
    pub install_dir: OsMap,
    #[serde(default)]
    pub profiles: OsMap,
    #[serde(default)]
    pub overrides_cfg: OsMap,
    #[serde(default)]
    pub process: OsMap,
    /// Gecko on Windows: the vendor names below `SOFTWARE\Policies` under which the browser reads
    /// enterprise policies (`<vendor>\<application name>`). Defaults to `Mozilla`.
    #[serde(default)]
    pub registry_vendors: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Browser {
    pub fn has_capability(&self, cap: &str) -> bool {
        self.capabilities.iter().any(|c| c == cap)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub category: String,
    pub title: String,
    /// Czech title (optional; English is the fallback).
    pub cs: Option<Translation>,
    pub features: Vec<Feature>,
    /// File name inside `catalog/features/` (filled in by the loader).
    #[serde(skip)]
    pub file: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    /// Czech title and description (optional; English is the fallback).
    pub cs: Option<Translation>,
    pub risk: Option<String>,
    /// `apply.<block key>.<mechanism>.<name> = value`. Blocks stay raw JSON so that validation can
    /// report malformed shapes the same way the Python tool does.
    pub apply: Option<IndexMap<String, Json>>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub skip_for: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub conflicts_with: Vec<String>,
    #[serde(default)]
    pub supersedes: Vec<String>,
}

/// A translation of the texts the window shows (`cs:` in the catalog). Only the window reads it;
/// the command line, docs and plans stay in English.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub default: Json,
    pub choices: Option<IndexMap<String, Json>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetsFile {
    pub presets: IndexMap<String, Preset>,
    #[serde(default)]
    pub addons: IndexMap<String, Preset>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub title: Option<String>,
    pub description: Option<String>,
    /// Czech title and description (optional; English is the fallback).
    pub cs: Option<Translation>,
    pub extends: Option<String>,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub allow_may_break: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionsFile {
    pub stores: Json,
    pub browser_store: IndexMap<String, String>,
    pub extensions: IndexMap<String, Json>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyFile {
    pub forbidden_policies: Vec<ForbiddenPolicy>,
    pub forbidden_patterns: Vec<String>,
    pub forbidden_prefs: Vec<String>,
    #[serde(default)]
    pub forbidden_switches: Vec<String>,
    #[serde(default)]
    pub rules: Vec<String>,
}

/// A bare name is forbidden outright; `{Name: [values]}` forbids only those values.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ForbiddenPolicy {
    Name(String),
    Values(IndexMap<String, Vec<Json>>),
}

/// The whole catalog.
#[derive(Debug, Clone)]
pub struct Catalog {
    pub browsers: BrowsersFile,
    pub categories: Vec<Category>,
    pub presets: PresetsFile,
    pub extensions: ExtensionsFile,
    pub safety: SafetyFile,
}
