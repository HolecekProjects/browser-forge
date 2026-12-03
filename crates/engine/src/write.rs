//! Apply and revert, shared by the CLI and the GUI: the checks that must hold before anything is
//! written (a supported browser, the daily-browser confirmation, administrator rights) and the
//! calls into the writers in `adapters`. Callers only ask and report; every rule lives here, so
//! no front end can skip one.

use crate::{compute_plan, compute_shortcuts, PlanRequest};
use adapters::apply::{
    apply_shortcuts, apply_with, read_state, revert_with, ApplyError, ApplyOptions, Backend,
    RevertOutcome, FIREFOX_DAILY, WRITABLE_BROWSERS,
};
use catalog::Catalog;
use detect::System;
use planner::Action;
use state::{Record, Selector};

/// What to apply: the plan request plus the confirmations the user gave.
#[derive(Clone, Debug, Default)]
pub struct ApplyRequest {
    pub plan: PlanRequest,
    /// The user confirmed that writing to Chrome (their daily browser) is wanted.
    pub chrome_confirmed: bool,
    /// The same for Firefox and Firefox Developer Edition.
    pub firefox_confirmed: bool,
    /// Only the shortcut features; leave policies and preferences alone.
    pub shortcuts_only: bool,
}

/// Refusals that need nothing read: no browser named, an unknown or unsupported browser, a daily
/// browser without its confirmation, a registry write without administrator rights.
pub fn apply_gates(cat: &Catalog, backend: &dyn Backend, req: &ApplyRequest) -> Result<(), String> {
    let browsers = &req.plan.browsers;
    if browsers.is_empty() {
        return Err(format!(
            "apply needs --browser; these can be written in this phase: {}",
            WRITABLE_BROWSERS.join(", ")
        ));
    }
    for id in browsers {
        if cat.browser(id).is_none() {
            return Err(format!("unknown browser '{id}'"));
        }
        if !WRITABLE_BROWSERS.contains(&id.as_str()) {
            return Err(ApplyError::Unsupported(id.clone()).to_string());
        }
    }
    if browsers.iter().any(|b| b == "chrome") && !req.chrome_confirmed {
        return Err(ApplyError::ChromeNotConfirmed.to_string());
    }
    if let Some(id) = browsers
        .iter()
        .find(|b| FIREFOX_DAILY.contains(&b.as_str()))
        .filter(|_| !req.firefox_confirmed)
    {
        let name = cat.browser(id).map_or(id.as_str(), |b| b.name.as_str());
        return Err(ApplyError::FirefoxNotConfirmed(name.to_owned()).to_string());
    }
    // A registry write always needs an administrator; a Gecko one only for a machine-wide
    // install, which is known once the plan is made (see `apply_elevation`).
    let registry_browser = |id: &String| cat.browser(id).is_none_or(|b| b.adapter != "gecko");
    if !req.shortcuts_only && browsers.iter().any(registry_browser) && !backend.is_elevated() {
        return Err(ApplyError::NotElevated.to_string());
    }
    Ok(())
}

/// How many policies and managed prefs a browser's plan would add or change.
pub fn changes(b: &planner::BrowserPlan, shortcuts_only: bool) -> (usize, usize) {
    if shortcuts_only {
        return (0, 0);
    }
    let policies = b
        .policies
        .iter()
        .filter(|p| matches!(p.action, Action::Add | Action::Change))
        .count();
    let prefs = b
        .profiles
        .iter()
        .flat_map(|p| &p.ops)
        .filter(|o| o.managed && matches!(o.action, Action::Add | Action::Change))
        .count();
    (policies, prefs)
}

/// A plan ready to be applied.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub plan: planner::Plan,
    pub shortcuts: Vec<planner::ShortcutPlan>,
    /// Values and shortcuts that would change; 0 means there is nothing to write.
    pub to_write: usize,
}

/// Checks the gates and plans. Reads only.
pub fn prepare_apply(
    cat: &Catalog,
    sys: &dyn System,
    backend: &dyn Backend,
    req: &ApplyRequest,
) -> Result<Prepared, String> {
    apply_gates(cat, backend, req)?;
    let plan = compute_plan(cat, sys, &req.plan)?;
    let shortcuts = compute_shortcuts(cat, sys, &req.plan, &plan)?;
    let to_write = plan
        .browsers
        .iter()
        .map(|b| {
            let (p, f) = changes(b, req.shortcuts_only);
            p + f
        })
        .sum::<usize>()
        + shortcuts
            .iter()
            .map(|s| s.to_write().count())
            .sum::<usize>();
    Ok(Prepared {
        plan,
        shortcuts,
        to_write,
    })
}

/// The administrator check that needs the plan: a machine-wide Gecko install or a machine-wide
/// shortcut.
pub fn apply_elevation(
    cat: &Catalog,
    backend: &dyn Backend,
    prepared: &Prepared,
    req: &ApplyRequest,
) -> Result<(), String> {
    let gecko_machine = prepared.plan.browsers.iter().any(|b| {
        b.requires_admin
            && changes(b, req.shortcuts_only) != (0, 0)
            && cat
                .browser(&b.browser)
                .is_some_and(|d| d.adapter == "gecko")
    });
    let shortcut_machine = prepared.shortcuts.iter().any(|s| s.requires_admin);
    if (gecko_machine || shortcut_machine) && !backend.is_elevated() {
        return Err(ApplyError::NotElevated.to_string());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrittenKind {
    /// Policies and preferences.
    Settings,
    Shortcuts,
}

/// What one writer call did, for the report.
#[derive(Clone, Debug)]
pub struct Written {
    pub browser: String,
    pub name: String,
    pub kind: WrittenKind,
    pub written: usize,
    pub unchanged: usize,
    pub backups: Vec<String>,
    pub state: String,
    /// The command that undoes exactly this write.
    pub undo: Option<String>,
}

/// Writes a prepared plan, browser by browser, then the shortcuts. `on_written` is called after
/// each writer so the caller can report even if a later one fails. Call `apply_gates` (done by
/// `prepare_apply`) and `apply_elevation` first.
pub fn execute_apply(
    cat: &Catalog,
    sys: &dyn System,
    backend: &mut dyn Backend,
    prepared: &Prepared,
    req: &ApplyRequest,
    on_written: &mut dyn FnMut(&Written) -> Result<(), String>,
) -> Result<(), String> {
    let opts = || ApplyOptions {
        chrome_confirmed: req.chrome_confirmed,
        firefox_confirmed: req.firefox_confirmed,
        sys: Some(sys),
    };
    let browsers: &[planner::BrowserPlan] = if req.shortcuts_only {
        &[]
    } else {
        &prepared.plan.browsers
    };
    for plan in browsers {
        let Some(def) = cat.browser(&plan.browser) else {
            continue;
        };
        let done = apply_with(backend, def, plan, env!("CARGO_PKG_VERSION"), opts())
            .map_err(|e| e.to_string())?;
        on_written(&Written {
            browser: plan.browser.clone(),
            name: plan.name.clone(),
            kind: WrittenKind::Settings,
            written: done.written,
            unchanged: done.unchanged,
            backups: done.backups.clone(),
            state: done.state.clone(),
            undo: (!done.records.is_empty())
                .then(|| adapters::apply::undo_command(&plan.browser, &done.records)),
        })?;
    }
    for s in prepared
        .shortcuts
        .iter()
        .filter(|s| s.to_write().count() > 0)
    {
        let Some(def) = cat.browser(&s.browser) else {
            continue;
        };
        let done = apply_shortcuts(
            backend,
            def,
            s,
            s.icon.as_ref(),
            env!("CARGO_PKG_VERSION"),
            opts(),
        )
        .map_err(|e| e.to_string())?;
        on_written(&Written {
            browser: s.browser.clone(),
            name: s.name.clone(),
            kind: WrittenKind::Shortcuts,
            written: done.written,
            unchanged: done.unchanged,
            backups: done.backups.clone(),
            state: done.state.clone(),
            undo: (!done.records.is_empty())
                .then(|| adapters::apply::undo_command(&s.browser, &done.records)),
        })?;
    }
    Ok(())
}

/// A revert without `--feature` (`--browser X` or `--all`) undoes every apply ever made for that
/// browser, not only the last one; it needs its own confirmation.
pub fn reverts_everything(selector: &Selector) -> bool {
    selector.all || selector.features.is_empty()
}

/// What a revert would do, read before asking.
#[derive(Clone, Debug)]
pub struct RevertPreview {
    /// Where the state file lives.
    pub location: String,
    /// The records that would be restored, latest first.
    pub chosen: Vec<Record>,
    /// Records left alone because a feature that is not selected also asked for them.
    pub shared: Vec<Record>,
    /// See [`reverts_everything`].
    pub everything: bool,
    /// How many separate applies the chosen records come from.
    pub runs: usize,
    /// The features of the chosen records.
    pub features: Vec<String>,
}

/// Reads the state and selects what `selector` would revert. Refuses an empty selector and a
/// registry revert without administrator rights.
pub fn revert_preview(
    backend: &mut dyn Backend,
    selector: &Selector,
) -> Result<RevertPreview, String> {
    if selector.is_empty() {
        return Err(ApplyError::EmptySelector.to_string());
    }
    let (st, location) = read_state(backend).map_err(|e| e.to_string())?;
    let selection = st.select_for_revert(selector);
    // Registry values need an administrator; restoring only files does not (the file system
    // decides), and an empty selection keeps the old behaviour of asking for one.
    let files_only =
        !selection.chosen.is_empty() && selection.chosen.iter().all(|&i| st.records[i].is_file());
    if !files_only && !backend.is_elevated() {
        return Err(ApplyError::NotElevated.to_string());
    }
    let chosen: Vec<Record> = selection
        .chosen
        .iter()
        .map(|&i| st.records[i].clone())
        .collect();
    let mut features: Vec<String> = Vec::new();
    let mut runs: Vec<&str> = Vec::new();
    for r in &chosen {
        for f in &r.features {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
        if !runs.contains(&r.time.as_str()) {
            runs.push(&r.time);
        }
    }
    let runs = runs.len();
    Ok(RevertPreview {
        location,
        shared: selection
            .shared
            .iter()
            .map(|&i| st.records[i].clone())
            .collect(),
        everything: reverts_everything(selector),
        runs,
        features,
        chosen,
    })
}

/// Restores the original values. A revert of everything for a browser (or for all of them) is
/// refused unless the caller passes `everything_confirmed`, which it may only do after the user
/// confirmed it explicitly (the CLI: the browser id typed, or the flag; the GUI: the same typed
/// confirmation).
pub fn revert(
    sys: &dyn System,
    backend: &mut dyn Backend,
    selector: &Selector,
    everything_confirmed: bool,
) -> Result<RevertOutcome, String> {
    if reverts_everything(selector) && !everything_confirmed {
        return Err("reverting everything for a browser needs an explicit confirmation; nothing was changed".into());
    }
    let opts = ApplyOptions {
        sys: Some(sys),
        ..ApplyOptions::default()
    };
    revert_with(backend, selector, opts).map_err(|e| e.to_string())
}
