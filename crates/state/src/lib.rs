//! The record of everything Browser Forge wrote, as plain data.
//!
//! This crate does no I/O: it parses and renders `state.json` text and decides which records a
//! `revert` selection covers. Reading and writing the file is done by the `apply` module of the
//! `adapters` crate, the only place allowed to write anything.
//!
//! Each [`Record`] holds the value that was there **before** (or `None` for "absent") and the value
//! written **after**. `revert` restores `before` from here, never from the `.reg` backup.

use serde::{Deserialize, Serialize};

/// Version of the `state.json` layout this build understands.
///
/// Version 2 added file records (`hive` = [`FILE_HIVE`]) and the `json` value type. A file that
/// has none of them is still written as version 1, so an older build can read it; a version-1
/// file always loads, and old records need no migration (every added field has a default).
///
/// Version 3 added records of single keys in a Chromium `Preferences` file (`name` starts with
/// [`PREFS_RECORD_PREFIX`]). They are written as version 3 only when such a record exists, so a
/// build that does not know them refuses the file instead of reverting them as something else.
pub const VERSION: u32 = 3;

/// `Record::name` prefix of a record about one key of a Chromium `Preferences` file.
pub const PREFS_RECORD_PREFIX: &str = "prefs:";

/// The version a state with only registry records is written as.
const BASE_VERSION: u32 = 1;

/// `Record::hive` of a record about a file (`policies.json`, `user.js`) instead of the registry;
/// `Record::key` is then the file's path.
pub const FILE_HIVE: &str = "file";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum StoredValue {
    Dword(u32),
    String(String),
    /// A JSON value: a top-level `policies.json` policy.
    Json(serde_json::Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Written to the state file before the registry write; the write may or may not have happened.
    Pending,
    /// Written and confirmed.
    Applied,
    /// Restored by `revert`.
    Reverted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// ISO-8601 UTC time of the apply.
    pub time: String,
    pub tool_version: String,
    pub browser: String,
    /// `HKLM` for a registry value, [`FILE_HIVE`] for a file.
    pub hive: String,
    /// Registry key below the hive; for a file record, the path of the file.
    pub key: String,
    /// Value name; for a file record, the policy name (`policies.json`) or `user.js block`.
    pub name: String,
    /// Catalog feature ids that asked for this setting.
    pub features: Vec<String>,
    /// The value before the write; `None` means the value did not exist.
    pub before: Option<StoredValue>,
    pub after: StoredValue,
    /// Keys (shallow to deep) that did not exist before this write and were created for it; for a
    /// file record, the directories and the file itself that this write created.
    pub created_keys: Vec<String>,
    pub status: Status,
    pub reverted_at: Option<String>,
    /// File name of the backup taken before the write (`.reg`, or a copy of the file).
    pub backup: Option<String>,
    /// Executable name of the browser, for a record that changes a file the browser holds open
    /// (`user.js`): revert refuses while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
}

impl Record {
    pub fn is_file(&self) -> bool {
        self.hive == FILE_HIVE
    }

    /// The value written, if it is a JSON value.
    pub fn after_json(&self) -> Option<&serde_json::Value> {
        match &self.after {
            StoredValue::Json(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub records: Vec<Record>,
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("state file is not valid: {0}")]
    Invalid(String),
    #[error("state file has version {0}; this build understands up to {VERSION}")]
    TooNew(u32),
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: BASE_VERSION,
            records: Vec::new(),
        }
    }
}

impl State {
    pub fn parse(text: &str) -> Result<Self, StateError> {
        let state: State =
            serde_json::from_str(text).map_err(|e| StateError::Invalid(e.to_string()))?;
        if state.version > VERSION {
            return Err(StateError::TooNew(state.version));
        }
        Ok(state)
    }

    /// Whether any record needs a version-2 reader.
    fn needs_v2(&self) -> bool {
        self.records
            .iter()
            .any(|r| r.is_file() || matches!(r.after, StoredValue::Json(_)))
    }

    /// Whether any record is a `Preferences` key record.
    fn needs_v3(&self) -> bool {
        self.records
            .iter()
            .any(|r| r.is_file() && r.name.starts_with(PREFS_RECORD_PREFIX))
    }

    /// Pretty JSON with a trailing newline. The version written is the lowest one that can read
    /// every record: 3 for a `Preferences` key record, 2 for another file record or a JSON value.
    pub fn to_json(&self) -> String {
        let versioned = State {
            version: if self.needs_v3() {
                3
            } else if self.needs_v2() {
                2
            } else {
                self.version.min(2)
            },
            records: self.records.clone(),
        };
        let mut text = serde_json::to_string_pretty(&versioned).unwrap_or_else(|_| "{}".into());
        text.push('\n');
        text
    }

    /// Records that still have something to undo.
    pub fn active(&self) -> impl Iterator<Item = (usize, &Record)> {
        self.records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.status != Status::Reverted)
    }

    /// Which records a revert covers, latest first (the order they must be undone in).
    pub fn select_for_revert(&self, sel: &Selector) -> Selection {
        let mut chosen = Vec::new();
        let mut shared = Vec::new();
        for (i, r) in self.active() {
            if sel.browser.as_deref().is_some_and(|b| b != r.browser) {
                continue;
            }
            if sel.all || (sel.features.is_empty() && sel.browser.is_some()) {
                chosen.push(i);
            } else if !sel.features.is_empty() {
                let hits = r
                    .features
                    .iter()
                    .filter(|f| sel.features.contains(f))
                    .count();
                if hits > 0 && hits == r.features.len() {
                    chosen.push(i);
                } else if hits > 0 {
                    shared.push(i);
                }
            }
        }
        chosen.reverse();
        shared.reverse();
        Selection { chosen, shared }
    }
}

/// What to revert: everything, one browser, or specific features.
#[derive(Clone, Debug, Default)]
pub struct Selector {
    pub features: Vec<String>,
    pub browser: Option<String>,
    pub all: bool,
}

impl Selector {
    /// A selector must name something; an empty one would otherwise mean "nothing".
    pub fn is_empty(&self) -> bool {
        !self.all && self.browser.is_none() && self.features.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Indexes into `State::records`, latest first.
    pub chosen: Vec<usize>,
    /// Records that share a setting with a feature that was *not* selected; left alone.
    pub shared: Vec<usize>,
}
