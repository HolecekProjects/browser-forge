//! A personal profile as a small YAML file (`browser-forge.yaml`), shared by `export` / `import` in
//! the CLI and Save / Load in the GUI.
//!
//! The file only names what to select, per browser: a preset (default `none`: no preset, only the
//! listed features), add-ons, features to enable or disable and feature parameters. It holds no
//! paths of browsers, no permissions and no confirmations: those are only ever given by the person
//! at the moment of writing, and every safety rule of plan / apply applies to a loaded profile
//! exactly as to typed choices.

use catalog::Catalog;
use planner::NO_PRESET;
use serde::{Deserialize, Serialize};
use state::Status;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The file layout version this build reads and writes.
pub const VERSION: u32 = 1;

fn no_preset() -> String {
    NO_PRESET.to_owned()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileDoc {
    pub version: u32,
    pub browsers: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    #[serde(default = "no_preset")]
    pub preset: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enable: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disable: Vec<String>,
    /// `FEATURE.PARAM: value`, e.g. `app.custom-name.name: Work`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
}

impl Entry {
    /// An entry that names exactly these features (preset `none`).
    pub fn features(enable: Vec<String>, params: BTreeMap<String, String>) -> Self {
        Self {
            preset: no_preset(),
            addons: Vec::new(),
            enable,
            disable: Vec::new(),
            params,
        }
    }

    /// The plan request for this entry and `browser`.
    pub fn request(&self, browser: &str) -> crate::PlanRequest {
        crate::PlanRequest {
            preset: self.preset.clone(),
            browsers: vec![browser.to_owned()],
            addons: self.addons.clone(),
            enable: self.enable.clone(),
            disable: self.disable.clone(),
            params: self
                .params
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect(),
            ..crate::PlanRequest::default()
        }
    }
}

/// The features Browser Forge has applied (and not reverted) per browser, as a profile.
pub fn from_state(st: &state::State, only: &[String]) -> ProfileDoc {
    let mut per: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in st.records.iter().filter(|r| r.status == Status::Applied) {
        if !only.is_empty() && !only.contains(&r.browser) {
            continue;
        }
        per.entry(r.browser.clone())
            .or_default()
            .extend(r.features.iter().cloned());
    }
    ProfileDoc {
        version: VERSION,
        browsers: per
            .into_iter()
            .map(|(b, features)| {
                (
                    b,
                    Entry::features(features.into_iter().collect(), BTreeMap::new()),
                )
            })
            .collect(),
    }
}

/// The file text: a short header and the YAML document.
pub fn to_text(doc: &ProfileDoc) -> Result<String, String> {
    let yaml = serde_yaml::to_string(doc).map_err(|e| e.to_string())?;
    Ok(format!(
        "# browser-forge profile. Use it with: browser-forge import browser-forge.yaml [--apply]\n\
         # It lists the features applied on this machine. Parameters you chose (a name, an icon\n\
         # file, ...) are not recorded: add them as `params: {{ FEATURE.PARAM: value }}`.\n{yaml}"
    ))
}

/// Reads and checks a profile against the catalog. Nothing in it is trusted: unknown keys,
/// features, browsers, presets and parameters are errors.
pub fn parse(cat: &Catalog, text: &str) -> Result<ProfileDoc, String> {
    let doc: ProfileDoc =
        serde_yaml::from_str(text).map_err(|e| format!("not a browser-forge profile: {e}"))?;
    if doc.version != VERSION {
        return Err(format!(
            "profile version {} is not understood (this build reads version {VERSION})",
            doc.version
        ));
    }
    let mut problems: Vec<String> = Vec::new();
    for (browser, e) in &doc.browsers {
        if cat.browser(browser).is_none() {
            problems.push(format!("unknown browser '{browser}'"));
        }
        if e.preset != NO_PRESET && cat.expand_preset(&e.preset).is_none() {
            problems.push(format!("{browser}: unknown preset '{}'", e.preset));
        }
        for a in &e.addons {
            if cat.expand_preset(a).is_none() {
                problems.push(format!("{browser}: unknown add-on '{a}'"));
            }
        }
        for f in e.enable.iter().chain(&e.disable) {
            if cat.feature(f).is_none() {
                problems.push(format!("{browser}: unknown feature '{f}'"));
            }
        }
        for (key, value) in &e.params {
            match key.rsplit_once('.') {
                Some((feature, _)) if cat.feature(feature).is_some() => {}
                _ => problems.push(format!("{browser}: parameter '{key}' names no feature")),
            }
            if value.contains(['\n', '\r', '\0']) {
                problems.push(format!(
                    "{browser}: parameter '{key}' has a control character"
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(doc)
    } else {
        Err(problems.join("\n"))
    }
}

/// Reads the file `path` through the machine view and checks it.
pub fn read(sys: &dyn detect::System, cat: &Catalog, path: &Path) -> Result<ProfileDoc, String> {
    let text = sys
        .read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    parse(cat, text.trim_start_matches('\u{feff}'))
}
