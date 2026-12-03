//! The shortcut writer: changes the icon and description of existing `.lnk` files and creates
//! launchers (copies of the browser's own shortcut) in the `Browser Forge` folder of the user's
//! Start menu. Same rules as the other writers:
//!
//! * everything is read and checked first; a shortcut that is no longer the one that was planned
//!   (its hash differs), a launcher that already exists, or an icon file that would be replaced
//!   by a different one stops the apply with nothing written;
//! * the original of every changed shortcut is copied verbatim next to `state.json`, and also
//!   kept in the state (it is small), which is written before the first change;
//! * only the icon, the description and (for a new launcher) the arguments are ever set; the
//!   AppUserModelID, the target and every other byte stay, which is checked on the result;
//! * `revert` puts the original bytes back if the shortcut is still the one that was written,
//!   deletes a launcher that is still as created, and removes an icon file nothing refers to.
//!
//! No executable and no file of the browser's installation is touched: the icon is a copy under
//! `%LOCALAPPDATA%\browser-forge\icons`.

use super::traits::{Backend, Files, Storage};
use super::{file_stamp, gate, io_err, load_state, ApplyError, ApplyOptions, ApplyOutcome, Step};
use catalog::{Browser, Json};
use detect::PreparedIcon;
use planner::{ShortcutKind, ShortcutOp, ShortcutPlan};
use shortcut::{from_hex, sha256_hex, to_hex, Lnk};
use state::{Record, State, Status, StoredValue, FILE_HIVE};
use std::io;
use std::path::{Path, PathBuf};

/// `Record::name` of a shortcut record.
pub(super) const SHORTCUT: &str = "shortcut";
/// The folder of the Start menu where launchers are created.
const LAUNCHER_FOLDER: &str = "Browser Forge";

struct Job<'a> {
    op: &'a ShortcutOp,
    bytes: Vec<u8>,
    original: Option<Vec<u8>>,
    backup_name: Option<String>,
}

fn is_lnk(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn bad(path: &Path, why: impl std::fmt::Display) -> ApplyError {
    ApplyError::BadPlan(format!("{}: {why}", path.display()))
}

fn changed(path: &Path) -> ApplyError {
    ApplyError::FileChangedSincePlan {
        path: path.display().to_string(),
        name: "the shortcut".into(),
    }
}

/// Checks that the edited shortcut still identifies the same program the same way.
fn same_identity(path: &Path, old: &Lnk, new: &Lnk) -> Result<(), ApplyError> {
    if old.aumid() != new.aumid() {
        return Err(bad(path, "the AppUserModelID would change; refusing"));
    }
    if old.target() != new.target() {
        return Err(bad(path, "the target would change; refusing"));
    }
    Ok(())
}

fn build_edit<'a>(op: &'a ShortcutOp, files: &dyn Files) -> Result<Job<'a>, ApplyError> {
    let path = &op.path;
    let current = files
        .read_bytes(path)
        .map_err(io_err)?
        .ok_or_else(|| changed(path))?;
    if sha256_hex(&current) != op.sha256 {
        return Err(changed(path));
    }
    let old = Lnk::parse(&current).map_err(|e| bad(path, e))?;
    let mut lnk = old.clone();
    if op.after.icon != op.before.icon {
        if let Some(icon) = &op.after.icon {
            lnk.set_icon(icon, 0).map_err(|e| bad(path, e))?;
        }
    }
    if op.after.description != op.before.description {
        lnk.set_description(op.after.description.as_deref())
            .map_err(|e| bad(path, e))?;
    }
    // An existing shortcut keeps its arguments.
    let bytes = lnk.to_bytes();
    let back = Lnk::parse(&bytes).map_err(|e| bad(path, e))?;
    same_identity(path, &old, &back)?;
    if back.arguments() != old.arguments() {
        return Err(bad(path, "the arguments would change; refusing"));
    }
    Ok(Job {
        op,
        bytes,
        original: Some(current),
        backup_name: None,
    })
}

fn build_create<'a>(
    op: &'a ShortcutOp,
    base: &Path,
    base_sha: &str,
    files: &dyn Files,
) -> Result<Job<'a>, ApplyError> {
    let path = &op.path;
    if files.read_bytes(path).map_err(io_err)?.is_some() {
        return Err(changed(path));
    }
    let bytes = files
        .read_bytes(base)
        .map_err(io_err)?
        .ok_or_else(|| changed(base))?;
    if sha256_hex(&bytes) != base_sha {
        return Err(changed(base));
    }
    let old = Lnk::parse(&bytes).map_err(|e| bad(base, e))?;
    let mut lnk = old.clone();
    lnk.set_arguments(op.after.arguments.as_deref())
        .map_err(|e| bad(path, e))?;
    lnk.set_description(op.after.description.as_deref())
        .map_err(|e| bad(path, e))?;
    if let Some(icon) = &op.after.icon {
        lnk.set_icon(icon, 0).map_err(|e| bad(path, e))?;
    }
    let new = lnk.to_bytes();
    let back = Lnk::parse(&new).map_err(|e| bad(path, e))?;
    same_identity(path, &old, &back)?;
    Ok(Job {
        op,
        bytes: new,
        original: None,
        backup_name: None,
    })
}

/// The directories that `path` needs and that do not exist yet (shallow to deep).
fn missing_dirs(files: &dyn Files, path: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() || files.dir_exists(p) {
            break;
        }
        missing.push(p.to_path_buf());
        cur = p.parent();
    }
    missing.reverse();
    missing
}

/// Creates `path` and any missing parents.
fn make_dirs(files: &mut dyn Files, path: &Path) -> io::Result<()> {
    for dir in missing_dirs(files, path) {
        files.create_dir(&dir)?;
    }
    Ok(())
}

pub(super) fn apply(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &ShortcutPlan,
    icon: Option<&PreparedIcon>,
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
    let ops: Vec<&ShortcutOp> = plan.to_write().collect();
    for op in &ops {
        if !is_lnk(&op.path) {
            return Err(bad(&op.path, "not a .lnk file"));
        }
        if let ShortcutKind::Create { .. } = &op.kind {
            let in_folder = op
                .path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == LAUNCHER_FOLDER);
            if !in_folder {
                return Err(bad(
                    &op.path,
                    format!("launchers are only created in the {LAUNCHER_FOLDER} folder"),
                ));
            }
        }
    }
    if ops.iter().any(|o| o.machine_wide) && !backend.is_elevated() {
        return Err(ApplyError::NotElevated);
    }
    let now = backend.now();
    let stamp = file_stamp(&now);
    let (_, storage, files) = backend.parts();
    let mut st = load_state(storage)?;
    if ops.is_empty() {
        return Ok(ApplyOutcome {
            written: 0,
            unchanged: plan.ops.len(),
            backup: None,
            backups: Vec::new(),
            state: storage.describe(),
            records: Vec::new(),
        });
    }

    // The icon every changed shortcut will point to must be the file that was prepared.
    let wanted_icon = plan
        .icon
        .as_ref()
        .map(|i| i.dest.to_string_lossy().into_owned());
    let uses_icon = |op: &ShortcutOp| {
        op.after.icon.is_some() && op.after.icon != op.before.icon && op.after.icon == wanted_icon
    };
    let icon_needed = ops.iter().any(|o| uses_icon(o));
    if icon_needed {
        let ok = icon.is_some_and(|i| {
            plan.icon
                .as_ref()
                .is_some_and(|p| p.dest == i.dest && p.sha256 == i.sha256)
                && sha256_hex(&i.bytes) == i.sha256
        });
        if !ok {
            return Err(ApplyError::BadPlan(
                "the icon file of the plan was not given to the writer".into(),
            ));
        }
    }

    // 1. Read and check everything.
    let mut jobs: Vec<Job<'_>> = Vec::new();
    for op in &ops {
        jobs.push(match &op.kind {
            ShortcutKind::Edit => build_edit(op, files)?,
            ShortcutKind::Create {
                base, base_sha256, ..
            } => build_create(op, base, base_sha256, files)?,
        });
    }
    if let (true, Some(icon)) = (icon_needed, icon) {
        if let Some(existing) = files.read_bytes(&icon.dest).map_err(io_err)? {
            if existing != icon.bytes {
                return Err(bad(&icon.dest, "a different file is already there"));
            }
        }
    }

    // 2. Keep the originals.
    let mut backups = Vec::new();
    for (i, job) in jobs.iter_mut().enumerate() {
        if let Some(original) = &job.original {
            let stem = job
                .op
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let safe: String = stem
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let name = format!("backup-{stamp}-{}-{:02}-{safe}.lnk", browser.id, i + 1);
            backups.push(
                storage
                    .write_binary_backup(&name, original)
                    .map_err(io_err)?,
            );
            job.backup_name = Some(name);
        }
    }

    // 3. Record the intent before touching a file. The first launcher records the folder it
    // creates, so a revert can remove it again when it is empty.
    let first = st.records.len();
    let mut folder_recorded = false;
    // Directories made for the icon file are recorded with the first shortcut.
    let mut icon_dirs: Vec<String> = match (icon_needed, icon) {
        (true, Some(i)) => i
            .dest
            .parent()
            .map(|d| missing_dirs(files, d))
            .unwrap_or_default()
            .iter()
            .map(|d| d.display().to_string())
            .collect(),
        _ => Vec::new(),
    };
    for job in &jobs {
        let op = job.op;
        let before = job.original.as_ref().map(|orig| {
            serde_json::json!({
                "sha256": op.sha256,
                "bytes_hex": to_hex(orig),
                "icon": op.before.icon,
                "description": op.before.description,
            })
        });
        let creates_folder = matches!(op.kind, ShortcutKind::Create { .. })
            && !folder_recorded
            && op.path.parent().is_some_and(|dir| !files.dir_exists(dir));
        let mut created_keys = std::mem::take(&mut icon_dirs);
        if creates_folder {
            folder_recorded = true;
            if let Some(dir) = op.path.parent() {
                created_keys.push(dir.display().to_string());
            }
        }
        st.records.push(Record {
            time: now.clone(),
            tool_version: tool_version.to_owned(),
            browser: browser.id.clone(),
            hive: FILE_HIVE.into(),
            key: op.path.display().to_string(),
            name: SHORTCUT.into(),
            features: op.features.clone(),
            before: before.map(StoredValue::Json),
            after: StoredValue::Json(serde_json::json!({
                "sha256": sha256_hex(&job.bytes),
                "icon": op.after.icon,
                "description": op.after.description,
                "arguments": op.after.arguments,
                "icon_file": if uses_icon(op) { wanted_icon.clone() } else { None },
            })),
            created_keys,
            status: Status::Pending,
            reverted_at: None,
            backup: job.backup_name.clone(),
            process: None,
        });
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;

    // 4. Write: the icon file first (nothing refers to it yet), then the shortcuts.
    let total = jobs.len();
    let fail = |st: &State, storage: &mut dyn Storage, done: usize, cause: String| {
        let _ = storage.write_state(&st.to_json());
        ApplyError::Partial {
            browser: browser.id.clone(),
            done,
            total,
            cause,
            undo: super::undo_command(&browser.id, &st.records[first..]),
        }
    };
    if let (true, Some(icon)) = (icon_needed, icon) {
        let result = (|| {
            if let Some(dir) = icon.dest.parent() {
                make_dirs(files, dir)?;
            }
            if files.read_bytes(&icon.dest)?.is_none() {
                files.write_bytes(&icon.dest, &icon.bytes)?;
            }
            Ok::<(), io::Error>(())
        })();
        if let Err(e) = result {
            return Err(fail(
                &st,
                storage,
                0,
                format!("{}: {e}", icon.dest.display()),
            ));
        }
    }
    for (n, job) in jobs.iter().enumerate() {
        let result = (|| {
            if let Some(dir) = job.op.path.parent() {
                if matches!(job.op.kind, ShortcutKind::Create { .. }) && !files.dir_exists(dir) {
                    files.create_dir(dir)?;
                }
            }
            files.write_bytes(&job.op.path, &job.bytes)
        })();
        match result {
            Ok(()) => st.records[first + n].status = Status::Applied,
            Err(e) => {
                return Err(fail(
                    &st,
                    storage,
                    n,
                    format!("{}: {e}", job.op.path.display()),
                ));
            }
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;
    Ok(ApplyOutcome {
        written: total,
        unchanged: plan.ops.len() - total,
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

/// Undoes one shortcut record. `Changed` means the shortcut is no longer what Browser Forge wrote
/// (or what it started from); it is left alone.
pub(super) fn revert_record(files: &mut dyn Files, r: &Record) -> io::Result<Step> {
    let path = Path::new(&r.key);
    let Some(after) = r.after_json() else {
        return Ok(Step::Changed);
    };
    let after_sha = after.get("sha256").and_then(Json::as_str).unwrap_or("");
    let current = files.read_bytes(path)?;
    let current_sha = current.as_deref().map(sha256_hex);
    match r.before.as_ref().and_then(json_of) {
        // A launcher Browser Forge created.
        None => match current_sha {
            None => Ok(Step::Original),
            Some(sha) if sha == after_sha => {
                files.remove_file(path)?;
                Ok(Step::Restored)
            }
            Some(_) => Ok(Step::Changed),
        },
        // A shortcut Browser Forge changed: put the original bytes back.
        Some(before) => {
            let original = before
                .get("bytes_hex")
                .and_then(Json::as_str)
                .and_then(from_hex);
            let before_sha = before.get("sha256").and_then(Json::as_str).unwrap_or("");
            match (current_sha, original) {
                (Some(sha), Some(bytes))
                    if sha == after_sha && sha256_hex(&bytes) == before_sha =>
                {
                    files.write_bytes(path, &bytes)?;
                    Ok(Step::Restored)
                }
                (Some(sha), _) if sha == before_sha => Ok(Step::Original),
                _ => Ok(Step::Changed),
            }
        }
    }
}

/// After a revert: removes the icon files that no shortcut record that is still active refers to.
pub(super) fn cleanup_icons(files: &mut dyn Files, st: &State) -> io::Result<usize> {
    let icon_of = |r: &Record| {
        r.after_json()
            .and_then(|a| a.get("icon_file"))
            .and_then(Json::as_str)
            .map(str::to_owned)
    };
    let in_use: Vec<String> = st
        .records
        .iter()
        .filter(|r| r.name == SHORTCUT && r.status != Status::Reverted)
        .filter_map(icon_of)
        .collect();
    let mut removed = 0;
    for icon in st
        .records
        .iter()
        .filter(|r| r.name == SHORTCUT && r.status == Status::Reverted)
        .filter_map(icon_of)
    {
        if in_use.contains(&icon) {
            continue;
        }
        let path = Path::new(&icon);
        if files.read_bytes(path)?.is_some() {
            files.remove_file(path)?;
            removed += 1;
        }
    }
    Ok(removed)
}
