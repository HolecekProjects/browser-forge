//! The Chromium `Preferences` writer: sets single keys (dotted paths such as
//! `edge.vertical_tabs.opened`) in the profile's `Preferences` JSON file. Rules:
//!
//! * only while the browser is closed (it keeps the file in memory and rewrites it);
//! * never a protected key: the planner refuses the keys of Chromium's `kTrackedPrefs` list, and
//!   here the profile's own `Secure Preferences` and `protection.macs` are read too, so a key that
//!   Edge or Brave track on top of that is refused as well. Only `Preferences` is ever written,
//!   never `Secure Preferences`;
//! * the whole file is copied verbatim next to `state.json` before the first change, and the state
//!   (key, value before, value after) is written before the file;
//! * one record per key. `revert` compares **that key only**: if it still has the value that was
//!   written it is put back (or removed, with the parent objects we created); anything else in the
//!   file is left as the browser changed it since. No whole-file hash is used, because the browser
//!   rewrites the file on every run.

use super::traits::{Backend, Files};
use super::Step;
use super::{file_stamp, gate, gecko, io_err, load_state, ApplyError, ApplyOptions, ApplyOutcome};
use catalog::{Browser, Json};
use planner::chromium_prefs::{get_path, mac_protected, parent_blocked, remove_path, set_path};
use planner::{Action, BrowserPlan, ProfilePlan};
use state::{Record, Status, StoredValue, FILE_HIVE};
use std::io;
use std::path::{Path, PathBuf};

/// `Record::name` of a `Preferences` record is this prefix followed by the dotted key.
pub(super) const PREFIX: &str = state::PREFS_RECORD_PREFIX;

/// Whether the plan changes any `Preferences` key.
pub(super) fn planned(plan: &BrowserPlan) -> bool {
    plan.profiles.iter().any(|p| {
        p.ops
            .iter()
            .any(|o| matches!(o.action, Action::Add | Action::Change))
    })
}

fn parse(text: &str) -> Option<Json> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .ok()
        .filter(Json::is_object)
}

/// Chromium writes the file compact, without a trailing newline.
fn render(root: &Json) -> String {
    serde_json::to_string(root).unwrap_or_else(|_| "{}".into())
}

fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

struct Edit {
    key: String,
    features: Vec<String>,
    before: Option<Json>,
    after: Json,
    created: Vec<String>,
}

struct Job {
    path: PathBuf,
    text: String,
    backup_name: String,
    original: String,
    edits: Vec<Edit>,
}

/// The profile's protection data (`protection.macs`, nested like the prefs) tracks this key: the
/// key itself has an entry, or one of its parents has a MAC of its own (a string).
fn tracked_by_profile(roots: &[&Json], key: &str) -> bool {
    let parts: Vec<&str> = key.split('.').collect();
    roots.iter().any(|r| {
        (1..=parts.len()).any(|n| {
            let at = format!("protection.macs.{}", parts[..n].join("."));
            match get_path(r, &at) {
                Some(v) => n == parts.len() || v.is_string(),
                None => false,
            }
        })
    })
}

fn job(
    files: &dyn Files,
    profile: &ProfilePlan,
    stamp: &str,
    browser: &Browser,
) -> Result<Option<Job>, ApplyError> {
    // `Preferences` of a profile, or `Local State` of `User Data` (chrome://flags).
    let file = profile.file.as_deref().unwrap_or("Preferences");
    let path = profile.path.join(file);
    let changed = |name: &str| ApplyError::FileChangedSincePlan {
        path: path.display().to_string(),
        name: name.to_owned(),
    };
    let ops: Vec<_> = profile
        .ops
        .iter()
        .filter(|o| matches!(o.action, Action::Add | Action::Change))
        .collect();
    if ops.is_empty() {
        return Ok(None);
    }
    let original = files
        .read(&path)
        .map_err(io_err)?
        .ok_or_else(|| changed(file))?;
    let mut root = parse(&original)
        .ok_or_else(|| ApplyError::BadPlan(format!("{}: not a JSON object", path.display())))?;
    // The same data, written back, must read as the same data: nothing may be lost on the way.
    if parse(&render(&root)).as_ref() != Some(&root) {
        return Err(ApplyError::BadPlan(format!(
            "{}: the file does not survive being read and written back, so it is not touched",
            path.display()
        )));
    }
    // Only a profile has `Secure Preferences`.
    let secure = if profile.file.is_none() {
        files
            .read(&profile.path.join("Secure Preferences"))
            .map_err(io_err)?
            .and_then(|t| parse(&t))
    } else {
        None
    };
    let own = root.clone();
    let mut roots: Vec<&Json> = vec![&own];
    if let Some(s) = &secure {
        roots.push(s);
    }

    let mut edits: Vec<Edit> = Vec::new();
    for op in ops {
        if mac_protected(&op.name) || tracked_by_profile(&roots, &op.name) {
            return Err(ApplyError::BadPlan(format!(
                "{}: {} is protected by the browser's own checks (MAC); it is never written",
                path.display(),
                op.name
            )));
        }
        // A key that the browser keeps in `Secure Preferences` must not be set in `Preferences`.
        if secure
            .as_ref()
            .is_some_and(|s| get_path(s, &op.name).is_some())
        {
            return Err(ApplyError::BadPlan(format!(
                "{}: {} lives in Secure Preferences; it is never written",
                path.display(),
                op.name
            )));
        }
        let current = get_path(&root, &op.name).cloned();
        let planned_from = if op.action == Action::Add {
            None
        } else {
            op.existing.clone()
        };
        if current != planned_from {
            return Err(changed(&op.name));
        }
        if current.as_ref() == Some(&op.desired) {
            continue;
        }
        if parent_blocked(&root, &op.name) {
            return Err(ApplyError::BadPlan(format!(
                "{}: {} cannot be set, a part of its path is not an object",
                path.display(),
                op.name
            )));
        }
        let created = set_path(&mut root, &op.name, op.desired.clone()).ok_or_else(|| {
            ApplyError::BadPlan(format!("{}: {} cannot be set", path.display(), op.name))
        })?;
        edits.push(Edit {
            key: op.name.clone(),
            features: op.features.clone(),
            before: current,
            after: op.desired.clone(),
            created,
        });
    }
    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(Job {
        text: render(&root),
        backup_name: format!(
            "backup-{stamp}-{}-{}-{}",
            browser.id,
            safe(&profile.dir),
            safe(file)
        ),
        path,
        original,
        edits,
    }))
}

/// Writes the plan's `Add` / `Change` keys into the `Preferences` file of each planned profile.
pub(super) fn apply(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &BrowserPlan,
    tool_version: &str,
    opts: ApplyOptions<'_>,
) -> Result<ApplyOutcome, ApplyError> {
    gate(browser, &opts)?;
    if plan.browser != browser.id {
        return Err(ApplyError::BadPlan(format!(
            "the plan is for '{}', not '{}'",
            plan.browser, browser.id
        )));
    }
    if !plan.detected {
        return Err(ApplyError::NotDetected(browser.name.clone()));
    }
    let exe = browser.process.get("windows").cloned().ok_or_else(|| {
        ApplyError::BadPlan(format!("{}: no process name in the catalog", browser.name))
    })?;
    gecko::ensure_not_running(opts, &browser.name, &exe)?;

    let now = backend.now();
    let stamp = file_stamp(&now);
    let (_, storage, files) = backend.parts();
    let mut st = load_state(storage)?;

    // 1. Read and check everything.
    let mut jobs: Vec<Job> = Vec::new();
    let unchanged = plan
        .profiles
        .iter()
        .flat_map(|p| &p.ops)
        .filter(|o| o.action == Action::Unchanged)
        .count();
    for profile in &plan.profiles {
        if let Some(j) = job(files, profile, &stamp, browser)? {
            jobs.push(j);
        }
    }
    if jobs.is_empty() {
        return Ok(ApplyOutcome {
            written: 0,
            unchanged,
            backup: None,
            backups: Vec::new(),
            state: storage.describe(),
            records: Vec::new(),
        });
    }

    // 2. Keep a verbatim copy of every file that is about to change.
    let mut backups = Vec::new();
    for j in &jobs {
        backups.push(
            storage
                .write_file_backup(&j.backup_name, &j.original)
                .map_err(io_err)?,
        );
    }

    // 3. Record the intent before touching a file.
    let first = st.records.len();
    for j in &jobs {
        for e in &j.edits {
            st.records.push(Record {
                time: now.clone(),
                tool_version: tool_version.to_owned(),
                browser: browser.id.clone(),
                hive: FILE_HIVE.into(),
                key: j.path.display().to_string(),
                name: format!("{PREFIX}{}", e.key),
                features: e.features.clone(),
                before: e.before.clone().map(StoredValue::Json),
                after: StoredValue::Json(e.after.clone()),
                created_keys: e.created.clone(),
                status: Status::Pending,
                reverted_at: None,
                backup: Some(j.backup_name.clone()),
                process: Some(exe.clone()),
            });
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;

    // 4. Write each file, confirming its records.
    let total = st.records.len() - first;
    let mut done = 0;
    for j in &jobs {
        match files.write(&j.path, &j.text) {
            Ok(()) => {
                for _ in &j.edits {
                    st.records[first + done].status = Status::Applied;
                    done += 1;
                }
            }
            Err(e) => {
                let _ = storage.write_state(&st.to_json());
                return Err(ApplyError::Partial {
                    browser: browser.id.clone(),
                    done,
                    total,
                    cause: format!("{}: {e}", j.path.display()),
                    undo: super::undo_command(&browser.id, &st.records[first..]),
                });
            }
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;
    Ok(ApplyOutcome {
        written: total,
        unchanged,
        backup: backups.first().cloned(),
        backups,
        state: storage.describe(),
        records: st.records[first..].to_vec(),
    })
}

/// Puts one key back, if it still has the value that was written.
pub(super) fn revert_record(files: &mut dyn Files, r: &Record) -> io::Result<Step> {
    let Some(key) = r.name.strip_prefix(PREFIX) else {
        return Ok(Step::Changed);
    };
    let path = Path::new(&r.key);
    let Some(text) = files.read(path)? else {
        return Ok(Step::Changed);
    };
    let Some(mut root) = parse(&text) else {
        return Ok(Step::Changed);
    };
    let StoredValue::Json(after) = &r.after else {
        return Ok(Step::Changed);
    };
    let before = match &r.before {
        Some(StoredValue::Json(v)) => Some(v),
        None => None,
        Some(_) => return Ok(Step::Changed),
    };
    let current = get_path(&root, key);
    if current == Some(after) {
        match before {
            Some(v) => {
                if set_path(&mut root, key, v.clone()).is_none() {
                    return Ok(Step::Changed);
                }
            }
            None => {
                remove_path(&mut root, key, &r.created_keys);
            }
        }
        files.write(path, &render(&root))?;
        Ok(Step::Restored)
    } else if current == before {
        Ok(Step::Original)
    } else {
        Ok(Step::Changed)
    }
}
