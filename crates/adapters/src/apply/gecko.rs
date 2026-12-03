//! The Gecko writer: `distribution\policies.json` in the install directory and the Browser Forge block
//! of a profile's `user.js`. Same rules as the registry writer in `mod.rs`:
//!
//! * everything is read and checked first; if the plan no longer matches the files, or an existing
//!   `policies.json` is not valid JSON, nothing is written;
//! * the original `policies.json`, `user.js` and `prefs.js` are copied verbatim next to
//!   `state.json` before the first write, and the state is written (as `pending`) before the files;
//! * an existing policy is merged (the plan carries the merged value) and the value that was there
//!   is recorded; a policy the registry sets is never in the plan (the planner reports it as a
//!   conflict), so it is not written here;
//! * `user.js` is touched only between the `// BEGIN browser-forge` and `// END browser-forge` lines,
//!   and not while the browser runs (it rewrites `prefs.js` and reads `user.js` on start);
//! * `revert` puts back the recorded values, skips what somebody changed since, restores the file
//!   byte for byte, and deletes a file or directory only if Browser Forge created it and it is empty
//!   again.

use super::traits::{Backend, Files, Storage};
use super::{
    file_stamp, io_err, load_state, ApplyError, ApplyOptions, ApplyOutcome, RevertOutcome, Step,
};
use crate::{
    current_block, current_css_block, insert_pref, newline_of, pref_value, put_block,
    put_css_block, remove_block, remove_css_block, remove_pref, render_css_block,
    render_user_js_block_with, replace_pref, same_block,
};
use catalog::{Browser, Json};
use planner::{Action, BrowserPlan, PolicyOp};
use state::{Record, State, Status, StoredValue, FILE_HIVE};
use std::io;
use std::path::{Path, PathBuf};

pub(super) const POLICIES_JSON: &str = "policies.json";
const USER_JS: &str = "user.js";
const PREFS_JS: &str = "prefs.js";
/// `Record::name` of the user.js record (a policy record carries the policy's name).
pub(super) const USER_JS_BLOCK: &str = "user.js block";
/// `ProfilePlan::file` of the `userChrome.css` plan (below the profile directory).
const USER_CHROME: &str = planner::USER_CHROME_FILE;
const USER_CHROME_NAME: &str = "userChrome.css";
/// `Record::name` of the `userChrome.css` record.
pub(super) const USER_CHROME_BLOCK: &str = "userChrome.css block";

/// What one apply does to one file.
struct Job {
    path: PathBuf,
    /// The text the file gets.
    text: String,
    /// A directory to create (one level) before writing.
    create_dir: Option<PathBuf>,
    /// Verbatim copies to keep: (backup file name, content).
    backups: Vec<(String, String)>,
    /// The backup recorded in the state: the file's own copy.
    main_backup: Option<String>,
    /// Directories and the file itself, if this write creates them.
    created: Vec<String>,
    /// Browser executable, for a file the browser holds (user.js).
    process: Option<String>,
    entries: Vec<Entry>,
}

struct Entry {
    name: String,
    features: Vec<String>,
    before: Option<StoredValue>,
    after: StoredValue,
}

fn pretty(root: &Json) -> String {
    let mut text = serde_json::to_string_pretty(root).unwrap_or_else(|_| "{}".into());
    text.push('\n');
    text
}

fn parse_json(text: &str) -> Result<Json, serde_json::Error> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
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

/// Refuses if the browser's executable is running.
pub(super) fn ensure_not_running(
    opts: ApplyOptions<'_>,
    browser: &str,
    exe: &str,
) -> Result<(), ApplyError> {
    let Some(sys) = opts.sys else {
        return Err(ApplyError::BadPlan(
            "cannot tell whether the browser is running, so user.js is not touched".into(),
        ));
    };
    if sys.is_process_running(exe) {
        return Err(ApplyError::BrowserRunning {
            browser: browser.to_owned(),
            exe: exe.to_owned(),
        });
    }
    Ok(())
}

fn policies_job(
    files: &dyn Files,
    browser: &Browser,
    plan: &BrowserPlan,
    install_dir: &Path,
    ops: &[&PolicyOp],
    stamp: &str,
) -> Result<Job, ApplyError> {
    let path = plan
        .policies_json_path
        .clone()
        .ok_or_else(|| ApplyError::BadPlan("the plan has no policies.json path".into()))?;
    let dir = install_dir.join("distribution");
    if path != dir.join(POLICIES_JSON) {
        return Err(ApplyError::BadPlan(format!(
            "{} is not <install dir>\\distribution\\policies.json",
            path.display()
        )));
    }
    let existing = files.read(&path).map_err(io_err)?;
    let mut root = match &existing {
        Some(text) => parse_json(text).map_err(|e| {
            ApplyError::BadPlan(format!(
                "existing policies.json is not valid JSON ({e}); nothing was written"
            ))
        })?,
        None => Json::Object(Default::default()),
    };
    let not_object = || ApplyError::BadPlan("existing policies.json is not a JSON object".into());
    let policies = root
        .as_object_mut()
        .ok_or_else(not_object)?
        .entry("policies")
        .or_insert_with(|| Json::Object(Default::default()))
        .as_object_mut()
        .ok_or_else(|| {
            ApplyError::BadPlan("\"policies\" in policies.json is not an object".into())
        })?;
    let mut entries = Vec::new();
    for op in ops {
        let current = policies.get(&op.name).cloned();
        let as_planned = match op.action {
            Action::Add => current.is_none(),
            _ => current == op.existing,
        };
        if !as_planned {
            return Err(ApplyError::FileChangedSincePlan {
                path: path.display().to_string(),
                name: op.name.clone(),
            });
        }
        entries.push(Entry {
            name: op.name.clone(),
            features: op.features.clone(),
            before: current.map(StoredValue::Json),
            after: StoredValue::Json(op.result.clone()),
        });
        policies.insert(op.name.clone(), op.result.clone());
    }
    let mut created = Vec::new();
    let mut create_dir = None;
    if !files.dir_exists(&dir) {
        if !files.dir_exists(install_dir) {
            return Err(ApplyError::BadPlan(format!(
                "the install directory {} does not exist",
                install_dir.display()
            )));
        }
        create_dir = Some(dir.clone());
        created.push(dir.display().to_string());
    }
    if existing.is_none() {
        created.push(path.display().to_string());
    }
    let backup_name = format!("backup-{stamp}-{}-{POLICIES_JSON}", browser.id);
    Ok(Job {
        path,
        text: pretty(&root),
        create_dir,
        main_backup: existing.as_ref().map(|_| backup_name.clone()),
        backups: existing.map(|t| (backup_name, t)).into_iter().collect(),
        created,
        process: None,
        entries,
    })
}

/// The `user.js` job for one profile, or `None` if its block is already as planned.
fn user_js_job(
    files: &dyn Files,
    browser: &Browser,
    profile: &planner::ProfilePlan,
    exe: &str,
    stamp: &str,
) -> Result<Option<Job>, ApplyError> {
    let path = profile.path.join(USER_JS);
    let existing = files.read(&path).map_err(io_err)?;
    let nl = newline_of(existing.as_deref().unwrap_or_default());
    let Some(block) = render_user_js_block_with(&profile.ops, nl) else {
        return Ok(None);
    };
    let old_block = existing.as_deref().and_then(current_block);
    if old_block == Some(block.as_str()) {
        return Ok(None);
    }
    if !files.dir_exists(&profile.path) {
        return Err(ApplyError::BadPlan(format!(
            "the profile directory {} does not exist",
            profile.path.display()
        )));
    }
    let (text, separator) = put_block(existing.as_deref().unwrap_or_default(), &block);
    let tag = format!("backup-{stamp}-{}-{}", browser.id, safe(&profile.dir));
    let mut backups = Vec::new();
    let mut main_backup = None;
    if let Some(old) = &existing {
        let name = format!("{tag}-{USER_JS}");
        main_backup = Some(name.clone());
        backups.push((name, old.clone()));
    }
    // prefs.js is not changed now, but the browser copies the user.js prefs into it when it starts.
    // Keep a verbatim copy, and remember what each of our prefs was in it, so a revert can undo
    // that too. (The browser is closed: apply refuses otherwise.)
    let mut original_prefs = Json::Null;
    let mut prefs_backup = Json::Null;
    if let Some(prefs) = files.read(&profile.path.join(PREFS_JS)).map_err(io_err)? {
        let mut originals = serde_json::Map::new();
        for op in profile.ops.iter().filter(|o| o.managed) {
            originals.insert(
                op.name.clone(),
                pref_value(&prefs, &op.name).unwrap_or(Json::Null),
            );
        }
        original_prefs = Json::Object(originals);
        let name = format!("{tag}-{PREFS_JS}");
        prefs_backup = Json::String(name.clone());
        backups.push((name, prefs));
    }
    let written_prefs: serde_json::Map<String, Json> = profile
        .ops
        .iter()
        .filter(|o| o.managed)
        .map(|o| (o.name.clone(), o.desired.clone()))
        .collect();
    let mut features: Vec<String> = Vec::new();
    for op in profile.ops.iter().filter(|o| o.managed) {
        for f in &op.features {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
    }
    let entry = Entry {
        name: USER_JS_BLOCK.into(),
        features,
        before: Some(StoredValue::Json(serde_json::json!({
            "block": old_block,
            "prefs": original_prefs,
            "prefs_backup": prefs_backup,
        }))),
        after: StoredValue::Json(serde_json::json!({
            "block": block,
            "separator": separator,
            "prefs": written_prefs,
        })),
    };
    Ok(Some(Job {
        created: if existing.is_none() {
            vec![path.display().to_string()]
        } else {
            Vec::new()
        },
        path,
        text,
        create_dir: None,
        backups,
        main_backup,
        process: Some(exe.to_owned()),
        entries: vec![entry],
    }))
}

/// The `userChrome.css` job for one profile (`chrome\userChrome.css`; the `chrome` directory is
/// made if it is missing), or `None` if its block is already as planned. Only the Browser Forge
/// block between the CSS markers is ever touched.
fn user_chrome_job(
    files: &dyn Files,
    browser: &Browser,
    profile: &planner::ProfilePlan,
    exe: &str,
    stamp: &str,
) -> Result<Option<Job>, ApplyError> {
    // `chrome\userChrome.css` one level at a time: `\` is a separator on Windows only.
    let path = USER_CHROME
        .split(['\\', '/'])
        .fold(profile.path.clone(), |p, part| p.join(part));
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let snippets: Vec<String> = profile
        .ops
        .iter()
        .filter(|o| o.managed)
        .flat_map(|o| o.desired.as_array().cloned().unwrap_or_default())
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let existing = files.read(&path).map_err(io_err)?;
    let nl = newline_of(existing.as_deref().unwrap_or_default());
    let Some(block) = render_css_block(&snippets, nl) else {
        return Ok(None);
    };
    let old_block = existing.as_deref().and_then(current_css_block);
    if old_block == Some(block.as_str()) {
        return Ok(None);
    }
    if !files.dir_exists(&profile.path) {
        return Err(ApplyError::BadPlan(format!(
            "the profile directory {} does not exist",
            profile.path.display()
        )));
    }
    let (text, separator) = put_css_block(existing.as_deref().unwrap_or_default(), &block);
    let mut created = Vec::new();
    let create_dir = (!files.dir_exists(&dir)).then(|| dir.clone());
    if create_dir.is_some() {
        created.push(dir.display().to_string());
    }
    if existing.is_none() {
        created.push(path.display().to_string());
    }
    let mut backups = Vec::new();
    let mut main_backup = None;
    if let Some(old) = &existing {
        let name = format!(
            "backup-{stamp}-{}-{}-{USER_CHROME_NAME}",
            browser.id,
            safe(&profile.dir)
        );
        main_backup = Some(name.clone());
        backups.push((name, old.clone()));
    }
    let mut features: Vec<String> = Vec::new();
    for op in profile.ops.iter().filter(|o| o.managed) {
        for f in &op.features {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
    }
    Ok(Some(Job {
        path,
        text,
        create_dir,
        backups,
        main_backup,
        created,
        process: Some(exe.to_owned()),
        entries: vec![Entry {
            name: USER_CHROME_BLOCK.into(),
            features,
            before: Some(StoredValue::Json(serde_json::json!({ "block": old_block }))),
            after: StoredValue::Json(serde_json::json!({
                "block": block,
                "separator": separator,
            })),
        }],
    }))
}

pub(super) fn apply(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &BrowserPlan,
    tool_version: &str,
    opts: ApplyOptions<'_>,
) -> Result<ApplyOutcome, ApplyError> {
    if plan.browser != browser.id {
        return Err(ApplyError::BadPlan(format!(
            "the plan is for '{}', not '{}'",
            plan.browser, browser.id
        )));
    }
    let Some(install) = plan.install.as_ref().filter(|_| plan.detected) else {
        return Err(ApplyError::NotDetected(browser.name.clone()));
    };
    let policy_ops: Vec<&PolicyOp> = plan
        .policies
        .iter()
        .filter(|o| matches!(o.action, Action::Add | Action::Change))
        .collect();
    if policy_ops.iter().any(|o| o.hive.is_some()) {
        return Err(ApplyError::BadPlan(
            "a Gecko policy must not name a registry hive".into(),
        ));
    }
    let user_js_planned = plan.profiles.iter().any(|p| {
        p.ops
            .iter()
            .any(|o| o.managed && matches!(o.action, Action::Add | Action::Change))
    });
    // Refuse before anything is read or written.
    let exe = if user_js_planned {
        let exe = browser.process.get("windows").cloned().ok_or_else(|| {
            ApplyError::BadPlan(format!("{}: no process name in the catalog", browser.name))
        })?;
        ensure_not_running(opts, &browser.name, &exe)?;
        Some(exe)
    } else {
        None
    };
    if (!policy_ops.is_empty() || user_js_planned) && plan.requires_admin && !backend.is_elevated()
    {
        return Err(ApplyError::NotElevated);
    }
    let now = backend.now();
    let stamp = file_stamp(&now);
    let (_, storage, files) = backend.parts();
    let mut st = load_state(storage)?;

    // 1. Read and check everything.
    let mut jobs: Vec<Job> = Vec::new();
    let mut unchanged = plan
        .policies
        .iter()
        .filter(|o| o.action == Action::Unchanged)
        .count();
    if !policy_ops.is_empty() {
        jobs.push(policies_job(
            files,
            browser,
            plan,
            &install.dir,
            &policy_ops,
            &stamp,
        )?);
    }
    if let Some(exe) = &exe {
        for profile in &plan.profiles {
            let job = if profile.file.as_deref() == Some(USER_CHROME) {
                user_chrome_job(files, browser, profile, exe, &stamp)?
            } else {
                user_js_job(files, browser, profile, exe, &stamp)?
            };
            match job {
                Some(job) => jobs.push(job),
                None => unchanged += 1,
            }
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

    // 2. Keep verbatim copies of what is about to change.
    let mut backups = Vec::new();
    for job in &jobs {
        for (name, text) in &job.backups {
            backups.push(storage.write_file_backup(name, text).map_err(io_err)?);
        }
    }

    // 3. Record the intent before touching a file.
    let first = st.records.len();
    for job in &jobs {
        for (i, e) in job.entries.iter().enumerate() {
            st.records.push(Record {
                time: now.clone(),
                tool_version: tool_version.to_owned(),
                browser: browser.id.clone(),
                hive: FILE_HIVE.into(),
                key: job.path.display().to_string(),
                name: e.name.clone(),
                features: e.features.clone(),
                before: e.before.clone(),
                after: e.after.clone(),
                created_keys: if i == 0 {
                    job.created.clone()
                } else {
                    Vec::new()
                },
                status: Status::Pending,
                reverted_at: None,
                backup: job.main_backup.clone(),
                process: job.process.clone(),
            });
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;

    // 4. Write, confirming each file's records as it is done.
    let total = st.records.len() - first;
    let mut done = 0;
    for job in &jobs {
        let result = (|| {
            if let Some(dir) = &job.create_dir {
                files.create_dir(dir)?;
            }
            files.write(&job.path, &job.text)
        })();
        match result {
            Ok(()) => {
                for _ in &job.entries {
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
                    cause: format!("{}: {e}", job.path.display()),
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

fn json_of(v: &StoredValue) -> Option<&Json> {
    match v {
        StoredValue::Json(j) => Some(j),
        _ => None,
    }
}

/// Undoes one file record. `Changed` means somebody else changed the setting since; it is left.
pub(super) fn revert_record(
    files: &mut dyn Files,
    storage: &dyn Storage,
    r: &Record,
    out: &mut RevertOutcome,
) -> io::Result<Step> {
    let path = Path::new(&r.key);
    if r.name == USER_CHROME_BLOCK {
        return revert_user_chrome(files, path, r);
    }
    if r.name == USER_JS_BLOCK {
        let step = revert_user_js(files, path, r)?;
        if matches!(step, Step::Restored | Step::Original) {
            revert_prefs_js(files, storage, path, r, out)?;
        }
        Ok(step)
    } else {
        revert_policy(files, storage, path, r)
    }
}

fn revert_policy(
    files: &mut dyn Files,
    storage: &dyn Storage,
    path: &Path,
    r: &Record,
) -> io::Result<Step> {
    let Some(after) = json_of(&r.after) else {
        return Ok(Step::Changed);
    };
    let before = match &r.before {
        None => None,
        Some(v) => match json_of(v) {
            Some(j) => Some(j.clone()),
            None => return Ok(Step::Changed),
        },
    };
    let mut root = match files.read(path)? {
        Some(text) => match parse_json(&text) {
            Ok(v) => v,
            Err(_) => return Ok(Step::Changed),
        },
        None => Json::Object(Default::default()),
    };
    let current = root.get("policies").and_then(|p| p.get(&r.name)).cloned();
    if current.as_ref() == Some(after) {
        let Some(policies) = root.get_mut("policies").and_then(Json::as_object_mut) else {
            return Ok(Step::Changed);
        };
        match before {
            Some(v) => {
                policies.insert(r.name.clone(), v);
            }
            None => {
                policies.shift_remove(&r.name);
            }
        }
        // When the result is exactly the content of the copy made before the apply (nothing else
        // was changed since), write that copy back as it was: a policies.json that came with the
        // browser (LibreWolf's) keeps its own formatting, byte for byte.
        let original = match r.backup.as_deref() {
            Some(name) => storage
                .read_file_backup(name)?
                .filter(|text| parse_json(text).is_ok_and(|v| v == root)),
            None => None,
        };
        files.write(path, &original.unwrap_or_else(|| pretty(&root)))?;
        Ok(Step::Restored)
    } else if current == before {
        Ok(Step::Original)
    } else {
        Ok(Step::Changed)
    }
}

/// Puts the `userChrome.css` block back as it was (or takes it out), if it is still the one that
/// was written.
fn revert_user_chrome(files: &mut dyn Files, path: &Path, r: &Record) -> io::Result<Step> {
    let (Some(after), Some(before)) = (json_of(&r.after), r.before.as_ref().and_then(json_of))
    else {
        return Ok(Step::Changed);
    };
    let after_block = after.get("block").and_then(Json::as_str);
    let separator = after
        .get("separator")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let before_block = before.get("block").and_then(Json::as_str);
    let text = files.read(path)?;
    let current = text.as_deref().and_then(current_css_block);
    if current.is_some() && same_block(current, after_block) {
        let text = text.as_deref().unwrap_or_default();
        let restored = match before_block {
            Some(old) => put_css_block(text, old).0,
            None => remove_css_block(text, separator),
        };
        files.write(path, &restored)?;
        Ok(Step::Restored)
    } else if same_block(current, before_block) {
        Ok(Step::Original)
    } else {
        Ok(Step::Changed)
    }
}

fn revert_user_js(files: &mut dyn Files, path: &Path, r: &Record) -> io::Result<Step> {
    let (Some(after), Some(before)) = (json_of(&r.after), r.before.as_ref().and_then(json_of))
    else {
        return Ok(Step::Changed);
    };
    let after_block = after.get("block").and_then(Json::as_str);
    let separator = after
        .get("separator")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let before_block = before.get("block").and_then(Json::as_str);
    let text = files.read(path)?;
    let current = text.as_deref().and_then(current_block);
    if current.is_some() && same_block(current, after_block) {
        let text = text.as_deref().unwrap_or_default();
        let restored = match before_block {
            Some(old) => put_block(text, old).0,
            None => remove_block(text, separator),
        };
        files.write(path, &restored)?;
        Ok(Step::Restored)
    } else if same_block(current, before_block) {
        Ok(Step::Original)
    } else {
        Ok(Step::Changed)
    }
}

/// Undoes what the browser copied from our `user.js` block into `prefs.js`: a pref that still has
/// the value we wrote goes back to the value it had (or its line is removed if it had none); one
/// the user has changed since is left and reported. Skipped, with a warning, if the backup of
/// `prefs.js` made at apply time is gone; not applicable if there was no `prefs.js` then.
fn revert_prefs_js(
    files: &mut dyn Files,
    storage: &dyn Storage,
    user_js: &Path,
    r: &Record,
    out: &mut RevertOutcome,
) -> io::Result<()> {
    let (Some(before), Some(after)) = (r.before.as_ref().and_then(json_of), r.after_json()) else {
        return Ok(());
    };
    let Some(originals) = before.get("prefs").and_then(Json::as_object) else {
        return Ok(());
    };
    let written = after.get("prefs").and_then(Json::as_object);
    let Some(dir) = user_js.parent() else {
        return Ok(());
    };
    let prefs_path = dir.join(PREFS_JS);
    let backup = before.get("prefs_backup").and_then(Json::as_str);
    if !backup.is_some_and(|b| storage.has_backup(b)) {
        out.pref_warnings.push(format!(
            "{}: the backup of prefs.js made at apply time is gone, so prefs.js was not touched; prefs the browser copied from user.js stay set",
            prefs_path.display()
        ));
        return Ok(());
    }
    let Some(mut text) = files.read(&prefs_path)? else {
        return Ok(());
    };
    let mut changed = false;
    for (name, original) in originals {
        let ours = written.and_then(|w| w.get(name));
        let current = pref_value(&text, name);
        match (&current, ours) {
            (Some(c), Some(w)) if c == w => {
                let updated = match original {
                    Json::Null => remove_pref(&text, name),
                    v => replace_pref(&text, name, v),
                };
                if let Some(updated) = updated {
                    text = updated;
                    changed = true;
                    out.prefs_restored += 1;
                }
            }
            // The pref had a value before and its line is gone now. The browser drops a user value
            // that equals the default, and a policy can change the default (Firefox's
            // DisableTelemetry sets the telemetry prefs to a locked false), so the original value
            // would be lost: put it back.
            (None, Some(_)) if original != &Json::Null => {
                if let Some(updated) = insert_pref(&text, name, original) {
                    text = updated;
                    changed = true;
                    out.prefs_restored += 1;
                }
            }
            // Never copied, or already gone / already the original: nothing to undo.
            (None, _) => {}
            (Some(c), _) if original != &Json::Null && c == original => {}
            (Some(c), _) => out.pref_warnings.push(format!(
                "{}: {name} is {c} now (Browser Forge wrote {}); changed since, left as it is",
                prefs_path.display(),
                ours.map_or("?".to_owned(), Json::to_string)
            )),
        }
    }
    if changed {
        files.write(&prefs_path, &text)?;
    }
    Ok(())
}

/// Whether a file Browser Forge created holds nothing but what Browser Forge's own content left.
fn is_empty_leftover(name: &str, text: &str) -> bool {
    match name {
        POLICIES_JSON => match parse_json(text) {
            Ok(Json::Object(root)) => {
                root.keys().all(|k| k == "policies")
                    && root
                        .get("policies")
                        .is_none_or(|p| p.as_object().is_some_and(|m| m.is_empty()))
            }
            _ => false,
        },
        USER_JS | USER_CHROME_NAME => text.trim().is_empty(),
        _ => false,
    }
}

/// After a revert: removes files and directories Browser Forge created, if they are empty again.
/// Returns how many were removed. A removed path is dropped from every record, so a path somebody
/// else creates later is safe.
pub(super) fn cleanup(files: &mut dyn Files, st: &mut State) -> io::Result<usize> {
    let mut paths: Vec<String> = Vec::new();
    for r in st.records.iter().filter(|r| r.is_file()) {
        for p in &r.created_keys {
            if !paths.contains(p) {
                paths.push(p.clone());
            }
        }
    }
    let mut removed = Vec::new();
    let mut count = 0;
    // Files first, then directories, deepest first.
    for p in &paths {
        let path = Path::new(p);
        if files.dir_exists(path) {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(text) = files.read(path)? {
            if is_empty_leftover(&name, &text) {
                files.remove_file(path)?;
                removed.push(p.clone());
                count += 1;
            }
        } else {
            // Already gone: nothing left to clean up for it.
            removed.push(p.clone());
        }
    }
    let mut dirs: Vec<&String> = paths
        .iter()
        .filter(|p| files.dir_exists(Path::new(p.as_str())))
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(Path::new(p.as_str()).components().count()));
    let mut removed_dirs = Vec::new();
    for d in dirs {
        // Fails (and stays) if the directory is not empty.
        if files.remove_dir(Path::new(d)).is_ok() {
            removed_dirs.push(d.clone());
            count += 1;
        }
    }
    let gone: Vec<String> = removed.into_iter().chain(removed_dirs).collect();
    for r in st.records.iter_mut().filter(|r| r.is_file()) {
        r.created_keys.retain(|k| !gone.contains(k));
    }
    Ok(count)
}
