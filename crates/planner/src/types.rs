//! Data types of a plan. Everything is `Serialize` so the CLI can print it as JSON.

use catalog::Json;
use detect::{GeckoState, Hive, InstalledBrowser, Level, PolicyEntry, Profile, Scope};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// Not present yet; would be created.
    Add,
    /// Present with another value (or only partly); would be updated.
    Change,
    /// Already has the planned value.
    Unchanged,
    /// A different value exists in the same place; it is kept (the existing value wins).
    KeepExisting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
}

#[derive(Clone, Debug, Serialize)]
pub struct Message {
    pub severity: Severity,
    pub text: String,
}

/// Where Chromium policies are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyScope {
    /// `HKLM`, needs administrator rights.
    Machine,
    /// `HKCU`, current user only.
    User,
}

impl PolicyScope {
    pub fn hive(self) -> Hive {
        match self {
            PolicyScope::Machine => Hive::LocalMachine,
            PolicyScope::User => Hive::CurrentUser,
        }
    }
}

/// What the user asked for.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub preset: String,
    pub addons: Vec<String>,
    pub enable: Vec<String>,
    pub disable: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("unknown preset or add-on '{0}'")]
    UnknownPreset(String),
    #[error("unknown feature '{0}'")]
    UnknownFeature(String),
    #[error("features '{0}' and '{1}' conflict and cannot both be selected")]
    Conflict(String, String),
    #[error("unknown browser '{0}'")]
    UnknownBrowser(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipKind {
    /// Listed in the feature's `skip_for`.
    SkipFor,
    /// The browser lacks the capability (e.g. `prefs_file`) the part needs.
    NoCapability,
    /// The browser could do it, but the mechanism is not planned in this phase.
    NotImplemented,
    /// A `{param}` template could not be resolved.
    Unresolved,
    /// The safety filter refused the setting.
    Safety,
    /// The catalog marks the setting `null` for this browser: it does not have that policy.
    NotInBrowser,
}

#[derive(Clone, Debug, Serialize)]
pub struct Skip {
    pub feature: String,
    pub kind: SkipKind,
    pub detail: String,
}

/// A policy (Chromium registry value, or a top-level `policies.json` entry).
#[derive(Clone, Debug, Serialize)]
pub struct PolicyOp {
    pub features: Vec<String>,
    pub name: String,
    pub desired: Json,
    pub existing: Option<Json>,
    /// The value that would be stored after merging with the existing one.
    pub result: Json,
    pub action: Action,
    pub hive: Option<Hive>,
    pub level: Option<Level>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PrefOp {
    pub features: Vec<String>,
    pub name: String,
    pub desired: Json,
    pub existing: Option<Json>,
    pub action: Action,
    /// The pref belongs in the Browser Forge block of `user.js` (false for a value the user set
    /// outside the block, which is left alone).
    pub managed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProfilePlan {
    pub dir: String,
    pub name: Option<String>,
    pub path: PathBuf,
    pub ops: Vec<PrefOp>,
    /// The JSON file in `path` the ops are for: `None` is the profile's `Preferences`;
    /// `Some("Local State")` is the `User Data` directory's file that holds chrome://flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InstallInfo {
    pub scope: Scope,
    pub version: Option<String>,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct BrowserPlan {
    pub browser: String,
    pub name: String,
    pub engine: String,
    pub detected: bool,
    pub install: Option<InstallInfo>,
    /// Chromium only.
    pub policy_scope: Option<PolicyScope>,
    pub requires_admin: bool,
    pub policies: Vec<PolicyOp>,
    /// Gecko only: where `policies.json` lives.
    pub policies_json_path: Option<PathBuf>,
    pub profiles: Vec<ProfilePlan>,
    pub skipped: Vec<Skip>,
    pub messages: Vec<Message>,
    /// Features that have no setting for this browser at all.
    pub not_applicable: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub add: usize,
    pub change: usize,
    pub unchanged: usize,
    pub keep_existing: usize,
}

impl BrowserPlan {
    pub fn counts(&self) -> Counts {
        let actions = self.policies.iter().map(|p| p.action).chain(
            self.profiles
                .iter()
                .flat_map(|p| p.ops.iter().map(|o| o.action)),
        );
        let mut c = Counts::default();
        for a in actions {
            match a {
                Action::Add => c.add += 1,
                Action::Change => c.change += 1,
                Action::Unchanged => c.unchanged += 1,
                Action::KeepExisting => c.keep_existing += 1,
            }
        }
        c
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub preset: String,
    pub features: Vec<String>,
    pub browsers: Vec<BrowserPlan>,
}

/// Everything the planner needs to know about one browser. All of it is plain data collected
/// beforehand (by `detect`), so planning itself does no I/O.
pub struct BrowserInput<'a> {
    pub browser: &'a catalog::Browser,
    pub installed: Option<&'a InstalledBrowser>,
    pub scope: PolicyScope,
    /// Existing Chromium registry policies (all hives and levels).
    pub chromium_policies: &'a [PolicyEntry],
    pub gecko: Option<&'a GeckoState>,
    /// Profiles to plan `user.js` for, with their current `user.js` text.
    pub profiles: &'a [(Profile, Option<String>)],
    /// Chromium: the `Local State` file of the `User Data` directory (where chrome://flags are
    /// kept), with its text; `None` when there is none.
    pub local_state: Option<(&'a std::path::Path, &'a str)>,
}
