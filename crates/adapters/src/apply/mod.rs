//! The only module of the workspace that writes: Windows registry (`HKLM`, mandatory level) for the
//! Chromium browsers in [`WRITABLE_BROWSERS`], `distribution\policies.json` and the `user.js` block
//! for the Gecko ones (see `gecko.rs`), plus `state.json` and the backups next to it.
//!
//! `crates/cli/tests/no_writes.rs` fails the build if any write-capable call appears outside this
//! directory. Rules enforced here, before anything is touched:
//!
//! * only the browsers in [`WRITABLE_BROWSERS`]; Firefox and the other forks, ungoogled-chromium
//!   and everything else are refused before anything is read; `chrome` additionally needs
//!   [`CHROME_FLAG`] to apply, and `firefox` / `firefox-dev` need [`FIREFOX_FLAG`] (reverting what
//!   we wrote needs neither);
//! * only `HKLM` / mandatory, only for an elevated administrator;
//! * an existing value is never overwritten without recording it: the state file (with the value
//!   before and after) is written *before* the registry, and the affected keys are exported to a
//!   `.reg` backup first;
//! * a value of a type we do not handle, or a value that appeared after the plan was made, aborts
//!   the apply with nothing written.
//!
//! `revert` restores the recorded `before` values (not the backup), skips values that someone
//! changed since, and deletes a key only if Browser Forge created it and it is empty again.

mod backup;
mod gecko;
mod migrate;
mod mock;
mod prefs_file;
mod shortcut;
mod time;
mod traits;
mod user_files;
#[cfg(windows)]
mod windows;

pub use migrate::{migrate_legacy_state, LEGACY_STATE_DIR, STATE_DIR};
pub use mock::{FilesSnapshot, Log, MemFiles, MemRegistry, MemStorage, MockBackend, Snapshot};
pub use time::{file_stamp, utc_iso};
pub use traits::{Backend, Files, KeyContents, RawValue, ReadOnlyBackend, Registry, Storage};
pub use user_files::{append_log, log_path, save_profile};
#[cfg(windows)]
pub use windows::WindowsBackend;

use crate::registry::{registry_entries, RegData};
use catalog::Browser;
use detect::{Hive, Level};
use planner::{Action, BrowserPlan, PolicyScope};
use state::{Record, Selector, State, Status, StoredValue};
use std::collections::BTreeSet;

/// The browsers that may be written (their policy key comes from the catalog). Anything else is
/// refused with "not supported yet".
#[rustfmt::skip]
pub const WRITABLE_BROWSERS: [&str; 11] = ["chromium", "edge", "brave", "vivaldi", "chrome", "waterfox", "floorp", "zen", "librewolf", "firefox", "firefox-dev"];

/// Chrome is most people's everyday browser, so writing to it needs this explicit flag on top of
/// everything else (`revert` does not need it: it only puts back what Browser Forge wrote).
pub const CHROME_FLAG: &str = "--i-know-chrome-is-my-daily-browser";

/// Firefox and Firefox Developer Edition are everyday browsers too: same rule as Chrome.
pub const FIREFOX_FLAG: &str = "--i-know-firefox-is-my-daily-browser";

/// The browsers [`FIREFOX_FLAG`] is needed for.
pub const FIREFOX_DAILY: [&str; 2] = ["firefox", "firefox-dev"];

/// Extra permissions and read-only facts for [`apply_with`] and [`revert_with`].
#[derive(Clone, Copy, Default)]
pub struct ApplyOptions<'a> {
    /// The user passed [`CHROME_FLAG`].
    pub chrome_confirmed: bool,
    /// The user passed [`FIREFOX_FLAG`].
    pub firefox_confirmed: bool,
    /// The machine, for the one question the writer asks it: is the browser running? Needed to
    /// change `user.js`; without it that is refused.
    pub sys: Option<&'a dyn detect::System>,
}

/// Starts `exe` again with administrator rights: Windows shows its UAC prompt, and the person
/// decides. Used by the GUI, which runs without them and offers this instead of writing. It lives
/// here because starting a process is as powerful as writing (see the no-writes guard).
pub fn relaunch_elevated(exe: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let path = exe.display().to_string().replace('\'', "''");
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &format!("Start-Process -FilePath '{path}' -Verb RunAs"),
            ])
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Err(std::io::Error::other(
            "running as administrator is only offered on Windows",
        ))
    }
}

/// The backend for the real machine (Windows); a refusing one elsewhere.
pub fn host_backend() -> Result<Box<dyn Backend>, String> {
    #[cfg(windows)]
    {
        WindowsBackend::new()
            .map(|b| Box::new(b) as Box<dyn Backend>)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Ok(Box::new(ReadOnlyBackend::new()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("{0}: not supported yet (zatím nepodporováno); only chromium, edge, brave, vivaldi, waterfox, floorp, zen, librewolf, chrome (with --i-know-chrome-is-my-daily-browser) and firefox / firefox-dev (with --i-know-firefox-is-my-daily-browser) can be written in this phase")]
    Unsupported(String),
    #[error("chrome is an everyday browser: writing to it needs --i-know-chrome-is-my-daily-browser. Nothing was changed")]
    ChromeNotConfirmed,
    #[error("{0} is an everyday browser: writing to it needs --i-know-firefox-is-my-daily-browser. Nothing was changed")]
    FirefoxNotConfirmed(String),
    #[error("administrator rights are required to write HKLM policies: start an elevated terminal (Run as administrator) and run the command again. Nothing was changed")]
    NotElevated,
    #[error("{0} is not installed on this machine; nothing was written")]
    NotDetected(String),
    #[error("the plan cannot be applied: {0}")]
    BadPlan(String),
    #[error("state file problem: {0}")]
    State(String),
    #[error("registry or file access failed: {0}")]
    Io(String),
    #[error("HKLM\\{key}\\{name} holds a value of type {kind}, which Browser Forge does not handle; nothing was written")]
    UnsupportedExisting {
        key: String,
        name: String,
        kind: String,
    },
    #[error("HKLM\\{key}\\{name} changed since the plan was made (it now exists with another value); run the plan again. Nothing was written")]
    ChangedSincePlan { key: String, name: String },
    #[error("{browser} is running ({exe}); close it and run the command again: it reads its settings files (user.js, Preferences) when it starts and rewrites them while it runs. Nothing was changed")]
    BrowserRunning { browser: String, exe: String },
    #[error("{path} changed since the plan was made ({name} is no longer as planned); run the plan again. Nothing was written")]
    FileChangedSincePlan { path: String, name: String },
    #[error("stopped after {done} of {total} writes for {browser}: {cause}. Run '{undo}' to undo what was written")]
    Partial {
        browser: String,
        done: usize,
        total: usize,
        cause: String,
        /// The command that reverts exactly this apply (see [`undo_command`]).
        undo: String,
    },
    #[error("name what to revert: --all, --browser <id> or --feature <id>")]
    EmptySelector,
}

/// The command that undoes exactly what one apply wrote: the features of its records, for its
/// browser. `revert --browser` alone would also undo every earlier apply for that browser.
pub fn undo_command(browser: &str, records: &[Record]) -> String {
    let mut features: Vec<&str> = Vec::new();
    for f in records.iter().flat_map(|r| &r.features) {
        if !features.contains(&f.as_str()) {
            features.push(f);
        }
    }
    if features.is_empty() {
        format!("browser-forge revert --browser {browser}")
    } else {
        format!(
            "browser-forge revert --browser {browser} --feature {}",
            features.join(",")
        )
    }
}

fn io_err(e: std::io::Error) -> ApplyError {
    ApplyError::Io(e.to_string())
}

fn check_browser(id: &str) -> Result<(), ApplyError> {
    if WRITABLE_BROWSERS.contains(&id) {
        Ok(())
    } else {
        Err(ApplyError::Unsupported(id.to_owned()))
    }
}

fn stored(data: &RegData) -> StoredValue {
    match data {
        RegData::Dword(v) => StoredValue::Dword(*v),
        RegData::String(s) => StoredValue::String(s.clone()),
    }
}

fn load_state(storage: &dyn Storage) -> Result<State, ApplyError> {
    match storage.read_state().map_err(io_err)? {
        None => Ok(State::default()),
        Some(text) => State::parse(&text).map_err(|e| ApplyError::State(e.to_string())),
    }
}

/// The recorded state and where it is stored (for `history`).
pub fn read_state(backend: &mut dyn Backend) -> Result<(State, String), ApplyError> {
    let (_, storage, _) = backend.parts();
    Ok((load_state(storage)?, storage.describe()))
}

#[derive(Debug)]
pub struct ApplyOutcome {
    pub written: usize,
    /// Values that already had the planned value.
    pub unchanged: usize,
    /// The first backup written, if any.
    pub backup: Option<String>,
    /// Every backup written (a Gecko apply keeps one per file it changes).
    pub backups: Vec<String>,
    pub state: String,
    pub records: Vec<Record>,
}

struct Item<'a> {
    key: &'a str,
    name: &'a str,
    features: &'a [String],
    before: Option<StoredValue>,
    after: StoredValue,
    created: Vec<String>,
}

/// Writes the plan's `Add` / `Change` policies to `HKLM`. See the module docs for the guarantees.
pub fn apply(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &BrowserPlan,
    tool_version: &str,
) -> Result<ApplyOutcome, ApplyError> {
    apply_with(
        backend,
        browser,
        plan,
        tool_version,
        ApplyOptions::default(),
    )
}

/// The checks every write starts with: the browser may be written at all, and the everyday
/// browsers need their confirmation flag.
fn gate(browser: &Browser, opts: &ApplyOptions<'_>) -> Result<(), ApplyError> {
    check_browser(&browser.id)?;
    if browser.id == "chrome" && !opts.chrome_confirmed {
        return Err(ApplyError::ChromeNotConfirmed);
    }
    if FIREFOX_DAILY.contains(&browser.id.as_str()) && !opts.firefox_confirmed {
        return Err(ApplyError::FirefoxNotConfirmed(browser.name.clone()));
    }
    Ok(())
}

/// Changes the shortcuts of a browser as planned (see `shortcut.rs`). `icon` is the file the
/// plan's icon was prepared from; it is copied under `%LOCALAPPDATA%\browser-forge\icons`.
pub fn apply_shortcuts(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &planner::ShortcutPlan,
    icon: Option<&detect::PreparedIcon>,
    tool_version: &str,
    opts: ApplyOptions<'_>,
) -> Result<ApplyOutcome, ApplyError> {
    shortcut::apply(backend, browser, plan, icon, tool_version, opts)
}

/// [`apply`] with extra permissions (the confirmations, and the machine view the closed-browser
/// check needs). A Chromium plan may change both policies (registry) and keys of the profiles'
/// `Preferences` files (see `prefs_file.rs`); a plan with only the second needs no administrator.
pub fn apply_with(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &BrowserPlan,
    tool_version: &str,
    opts: ApplyOptions<'_>,
) -> Result<ApplyOutcome, ApplyError> {
    gate(browser, &opts)?;
    if browser.adapter == "gecko" {
        return gecko::apply(backend, browser, plan, tool_version, opts);
    }
    if !prefs_file::planned(plan) {
        return apply_registry(backend, browser, plan, tool_version, opts);
    }
    // Refuse before anything is written: the browser must be closed for the file part.
    let exe = browser.process.get("windows").cloned().ok_or_else(|| {
        ApplyError::BadPlan(format!("{}: no process name in the catalog", browser.name))
    })?;
    gecko::ensure_not_running(opts, &browser.name, &exe)?;
    let registry_planned = plan
        .policies
        .iter()
        .any(|o| matches!(o.action, Action::Add | Action::Change));
    let mut out = if registry_planned {
        apply_registry(backend, browser, plan, tool_version, opts)?
    } else {
        ApplyOutcome {
            written: 0,
            unchanged: plan
                .policies
                .iter()
                .filter(|o| o.action == Action::Unchanged)
                .count(),
            backup: None,
            backups: Vec::new(),
            state: String::new(),
            records: Vec::new(),
        }
    };
    let files_out = prefs_file::apply(backend, browser, plan, tool_version, opts)?;
    out.written += files_out.written;
    out.unchanged += files_out.unchanged;
    if out.backup.is_none() {
        out.backup = files_out.backup;
    }
    out.backups.extend(files_out.backups);
    out.state = files_out.state;
    out.records.extend(files_out.records);
    Ok(out)
}

/// The registry part of [`apply_with`]: the plan's policies to `HKLM`.
fn apply_registry(
    backend: &mut dyn Backend,
    browser: &Browser,
    plan: &BrowserPlan,
    tool_version: &str,
    _opts: ApplyOptions<'_>,
) -> Result<ApplyOutcome, ApplyError> {
    if plan.browser != browser.id {
        return Err(ApplyError::BadPlan(format!(
            "the plan is for '{}', not '{}'",
            plan.browser, browser.id
        )));
    }
    if !plan.detected {
        return Err(ApplyError::NotDetected(browser.name.clone()));
    }
    if plan.policy_scope != Some(PolicyScope::Machine) {
        return Err(ApplyError::BadPlan(
            "only machine scope (HKLM) can be written".into(),
        ));
    }
    for op in plan
        .policies
        .iter()
        .filter(|o| matches!(o.action, Action::Add | Action::Change))
    {
        if op.hive != Some(Hive::LocalMachine) || op.level != Some(Level::Mandatory) {
            return Err(ApplyError::BadPlan(format!(
                "{}: only HKLM / mandatory can be written",
                op.name
            )));
        }
    }
    if !backend.is_elevated() {
        return Err(ApplyError::NotElevated);
    }
    let entries = registry_entries(browser, plan);
    let now = backend.now();
    let (reg, storage, _) = backend.parts();
    let mut st = load_state(storage)?;

    // 1. Read everything first; abort before any write if something is not as expected.
    let mut items: Vec<Item<'_>> = Vec::new();
    let mut unchanged = 0;
    let mut created_so_far: BTreeSet<String> = BTreeSet::new();
    for e in &entries {
        if e.hive != Hive::LocalMachine {
            return Err(ApplyError::BadPlan("only HKLM can be written".into()));
        }
        let after = stored(&e.data);
        let before = match reg.read_value(&e.key, &e.name).map_err(io_err)? {
            None => None,
            Some(RawValue::Other(kind)) => {
                return Err(ApplyError::UnsupportedExisting {
                    key: e.key.clone(),
                    name: e.name.clone(),
                    kind,
                });
            }
            Some(v) => v.stored(),
        };
        if before.as_ref() == Some(&after) {
            unchanged += 1;
            continue;
        }
        if e.action == Action::Add && before.is_some() {
            return Err(ApplyError::ChangedSincePlan {
                key: e.key.clone(),
                name: e.name.clone(),
            });
        }
        let mut created = Vec::new();
        let mut prefix = String::new();
        for part in e.key.split('\\') {
            if !prefix.is_empty() {
                prefix.push('\\');
            }
            prefix.push_str(part);
            let lower = prefix.to_lowercase();
            if !created_so_far.contains(&lower) && !reg.key_exists(&prefix).map_err(io_err)? {
                created_so_far.insert(lower);
                created.push(prefix.clone());
            }
        }
        items.push(Item {
            key: &e.key,
            name: &e.name,
            features: &e.features,
            before,
            after,
            created,
        });
    }
    if items.is_empty() {
        return Ok(ApplyOutcome {
            written: 0,
            unchanged,
            backup: None,
            backups: Vec::new(),
            state: storage.describe(),
            records: Vec::new(),
        });
    }

    // 2. Back up the affected keys as .reg, before the first write.
    let mut keys: Vec<&str> = Vec::new();
    for it in &items {
        if !keys.iter().any(|k| k.eq_ignore_ascii_case(it.key)) {
            keys.push(it.key);
        }
    }
    let mut contents = Vec::new();
    for k in keys {
        contents.push((k.to_owned(), reg.read_key(k).map_err(io_err)?));
    }
    let file = format!("backup-{}-{}.reg", file_stamp(&now), browser.id);
    let backup_location = storage
        .write_backup(&file, &backup::render_backup(&now, &browser.id, &contents))
        .map_err(io_err)?;

    // 3. Record the intent in the state file before touching the registry.
    let first = st.records.len();
    for it in &items {
        st.records.push(Record {
            time: now.clone(),
            tool_version: tool_version.to_owned(),
            browser: browser.id.clone(),
            hive: "HKLM".into(),
            key: it.key.to_owned(),
            name: it.name.to_owned(),
            features: it.features.to_vec(),
            before: it.before.clone(),
            after: it.after.clone(),
            created_keys: it.created.clone(),
            status: Status::Pending,
            reverted_at: None,
            backup: Some(file.clone()),
            process: None,
        });
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;

    // 4. Write, marking each record as it is confirmed.
    let total = items.len();
    for (n, it) in items.iter().enumerate() {
        let result = (|| {
            if !it.created.is_empty() {
                reg.create_key(it.key)?;
            }
            reg.set_value(it.key, it.name, &it.after)
        })();
        match result {
            Ok(()) => st.records[first + n].status = Status::Applied,
            Err(e) => {
                let _ = storage.write_state(&st.to_json());
                return Err(ApplyError::Partial {
                    browser: browser.id.clone(),
                    done: n,
                    total,
                    cause: e.to_string(),
                    undo: undo_command(&browser.id, &st.records[first..]),
                });
            }
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;
    Ok(ApplyOutcome {
        written: total,
        unchanged,
        backup: Some(backup_location.clone()),
        backups: vec![backup_location],
        state: storage.describe(),
        records: st.records[first..].to_vec(),
    })
}

#[derive(Debug, Default)]
pub struct RevertOutcome {
    /// Values put back to what they were (or deleted if they did not exist).
    pub restored: usize,
    /// Values that already were the original.
    pub already_original: usize,
    pub keys_removed: usize,
    /// `key\name` of registry values somebody changed after the apply; left alone.
    pub changed_since: Vec<String>,
    /// `path: name` of file settings somebody changed after the apply; left alone.
    pub changed_files: Vec<String>,
    /// Prefs put back (or removed) in `prefs.js`.
    pub prefs_restored: usize,
    /// Things about `prefs.js` the user should know: a pref changed since, a missing backup.
    pub pref_warnings: Vec<String>,
    /// `key\name` of settings shared with a feature that was not selected; left alone.
    pub shared: Vec<String>,
    /// `key\name` of settings that still hold Browser Forge's value after the revert wrote them
    /// back; they stay applied, so a later `check` or `revert` sees them.
    pub still_present: Vec<String>,
    pub nothing_selected: bool,
}

/// Whether Browser Forge's value of a record is (still) on disk or in the registry. Used after a
/// revert, before a record is marked reverted: one that left our value in place must stay applied.
fn still_ours(reg: &dyn Registry, files: &dyn Files, r: &Record) -> std::io::Result<bool> {
    if r.before.as_ref() == Some(&r.after) {
        return Ok(false); // the original is the same value; nothing tells them apart
    }
    if !r.is_file() {
        return Ok(reg
            .read_value(&r.key, &r.name)?
            .and_then(|v| v.stored())
            .is_some_and(|v| v == r.after));
    }
    let path = std::path::Path::new(&r.key);
    let StoredValue::Json(after) = &r.after else {
        return Ok(false);
    };
    if r.name == shortcut::SHORTCUT {
        let want = after.get("sha256").and_then(|v| v.as_str());
        return Ok(files
            .read_bytes(path)?
            .is_some_and(|b| Some(::shortcut::sha256_hex(&b).as_str()) == want));
    }
    let Some(text) = files.read(path)? else {
        return Ok(false);
    };
    if r.name == gecko::USER_JS_BLOCK {
        let block = after.get("block").and_then(|v| v.as_str());
        return Ok(block.is_some() && crate::same_block(crate::current_block(&text), block));
    }
    if r.name == gecko::USER_CHROME_BLOCK {
        let block = after.get("block").and_then(|v| v.as_str());
        return Ok(block.is_some() && crate::same_block(crate::current_css_block(&text), block));
    }
    let Ok(root) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
    else {
        return Ok(false);
    };
    if let Some(key) = r.name.strip_prefix(prefs_file::PREFIX) {
        return Ok(planner::chromium_prefs::get_path(&root, key) == Some(after));
    }
    Ok(root.get("policies").and_then(|p| p.get(&r.name)) == Some(after))
}

enum Step {
    Restored,
    Original,
    Changed,
}

fn revert_one(reg: &mut dyn Registry, r: &Record) -> std::io::Result<Step> {
    let current = match reg.read_value(&r.key, &r.name)? {
        None => None,
        Some(RawValue::Other(_)) => return Ok(Step::Changed),
        Some(v) => v.stored(),
    };
    if current.as_ref() == Some(&r.after) {
        match &r.before {
            Some(v) => reg.set_value(&r.key, &r.name, v)?,
            None => reg.delete_value(&r.key, &r.name)?,
        }
        Ok(Step::Restored)
    } else if current == r.before {
        Ok(Step::Original)
    } else {
        Ok(Step::Changed)
    }
}

/// Puts back what [`apply`] changed, as recorded in the state file.
pub fn revert(backend: &mut dyn Backend, selector: &Selector) -> Result<RevertOutcome, ApplyError> {
    revert_with(backend, selector, ApplyOptions::default())
}

/// [`revert`] with the machine view, which restoring `user.js` needs (it is refused while the
/// browser runs).
pub fn revert_with(
    backend: &mut dyn Backend,
    selector: &Selector,
    opts: ApplyOptions<'_>,
) -> Result<RevertOutcome, ApplyError> {
    if selector.is_empty() {
        return Err(ApplyError::EmptySelector);
    }
    let elevated = backend.is_elevated();
    let now = backend.now();
    let (reg, storage, files) = backend.parts();
    let mut st = load_state(storage)?;
    let selection = st.select_for_revert(selector);
    for &i in &selection.chosen {
        let r = &st.records[i];
        check_browser(&r.browser)?;
        if r.hive != "HKLM" && !r.is_file() {
            return Err(ApplyError::BadPlan(format!(
                "{}: only HKLM and file records can be reverted",
                r.name
            )));
        }
    }
    // Registry values need an administrator; a revert that only restores files is left to the
    // file system's permissions (a per-user install needs no administrator).
    let files_only =
        !selection.chosen.is_empty() && selection.chosen.iter().all(|&i| st.records[i].is_file());
    if !elevated && !files_only {
        return Err(ApplyError::NotElevated);
    }
    // Refuse before anything is changed if a browser holds a file we are about to restore.
    let mut running_checked: Vec<&str> = Vec::new();
    for &i in &selection.chosen {
        let r = &st.records[i];
        if let Some(exe) = r.process.as_deref() {
            if !running_checked.contains(&exe) {
                gecko::ensure_not_running(opts, &r.browser, exe)?;
                running_checked.push(exe);
            }
        }
    }
    let describe = |r: &Record| format!("{}\\{}", r.key, r.name);
    let mut out = RevertOutcome {
        shared: selection
            .shared
            .iter()
            .map(|&i| describe(&st.records[i]))
            .collect(),
        nothing_selected: selection.chosen.is_empty(),
        ..RevertOutcome::default()
    };

    let mut reverted: Vec<usize> = Vec::new();
    let mut failure: Option<ApplyError> = None;
    for &i in &selection.chosen {
        let r = st.records[i].clone();
        let step = if r.is_file() && r.name == shortcut::SHORTCUT {
            shortcut::revert_record(files, &r)
        } else if r.is_file() && r.name.starts_with(prefs_file::PREFIX) {
            prefs_file::revert_record(files, &r)
        } else if r.is_file() {
            gecko::revert_record(files, &*storage, &r, &mut out)
        } else {
            revert_one(reg, &r)
        };
        match step {
            Ok(step) => match step {
                Step::Restored | Step::Original => {
                    if matches!(step, Step::Restored) {
                        out.restored += 1;
                    } else {
                        out.already_original += 1;
                    }
                    st.records[i].status = Status::Reverted;
                    st.records[i].reverted_at = Some(now.clone());
                    reverted.push(i);
                }
                Step::Changed if r.is_file() => {
                    out.changed_files.push(format!("{}: {}", r.key, r.name))
                }
                Step::Changed => out.changed_since.push(describe(&r)),
            },
            Err(e) => {
                failure = Some(io_err(e));
                break;
            }
        }
    }
    // A record is reverted only if Browser Forge's value is really gone. Otherwise (something put
    // it back while we wrote, or the write did not take) it stays applied and is reported.
    if failure.is_none() {
        let mut kept = Vec::new();
        for &i in &reverted {
            match still_ours(reg, files, &st.records[i]) {
                Ok(false) => kept.push(i),
                Ok(true) => {
                    let r = &mut st.records[i];
                    r.status = Status::Applied;
                    r.reverted_at = None;
                    out.still_present.push(format!("{}\\{}", r.key, r.name));
                }
                Err(e) => {
                    failure = Some(io_err(e));
                    break;
                }
            }
        }
        reverted = kept;
    }
    // Remove keys Browser Forge created, deepest first, only if they are empty again. Keys are
    // taken from every record, not only the ones reverted now: the record that created a key may
    // have been reverted by an earlier, partial revert while other values still lived in it.
    // A deleted key is dropped from the records, so a key somebody else creates later is safe.
    // Registry keys and file paths are kept apart: file records are cleaned up by `gecko`.
    if failure.is_none() && !reverted.is_empty() {
        let mut candidates: Vec<String> = Vec::new();
        for r in st.records.iter().rev().filter(|r| !r.is_file()) {
            for key in r.created_keys.iter().rev() {
                if !candidates.iter().any(|c| c.eq_ignore_ascii_case(key)) {
                    candidates.push(key.clone());
                }
            }
        }
        // Deepest keys first, so a parent is empty by the time it is looked at.
        candidates.sort_by_key(|k| std::cmp::Reverse(k.matches('\\').count()));
        for key in candidates {
            match reg.read_key(&key) {
                Ok(Some(c)) if c.values.is_empty() && c.subkeys.is_empty() => {
                    if let Err(e) = reg.delete_key(&key) {
                        failure = Some(io_err(e));
                        break;
                    }
                    out.keys_removed += 1;
                    for r in st.records.iter_mut().filter(|r| !r.is_file()) {
                        r.created_keys.retain(|k| !k.eq_ignore_ascii_case(&key));
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    failure = Some(io_err(e));
                    break;
                }
            }
        }
        // Icon files first, so that the directory they were in can be removed after them.
        if failure.is_none() {
            if let Err(e) = shortcut::cleanup_icons(files, &st) {
                failure = Some(io_err(e));
            }
        }
        if failure.is_none() {
            match gecko::cleanup(files, &mut st) {
                Ok(n) => out.keys_removed += n,
                Err(e) => failure = Some(io_err(e)),
            }
        }
    }
    storage.write_state(&st.to_json()).map_err(io_err)?;
    match failure {
        Some(e) => Err(e),
        None => Ok(out),
    }
}
