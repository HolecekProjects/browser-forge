//! The commands that change something: `apply`, `revert`, and `history` (which only reads).
//!
//! All writing happens inside `adapters::apply`; this module plans, asks and reports.

use crate::{io, output, ApplyArgs, Console, HistoryArgs, PlanArgs, RevertArgs, ScopeArg};
use adapters::apply::{read_state, Backend};
use catalog::Catalog;
use detect::System;
use planner::Action;
use state::{Record, Selector, Status, StoredValue};
use std::io::Write;

/// A record's value for people: a shortcut record is summarised instead of dumped.
fn value_text(r: &Record, after: bool) -> String {
    if r.name != "shortcut" {
        return if after {
            show(&Some(r.after.clone()))
        } else {
            show(&r.before)
        };
    }
    if after {
        let field = |k: &str| {
            r.after_json()
                .and_then(|a| a.get(k))
                .and_then(|v| v.as_str())
                .map_or("unchanged".to_owned(), str::to_owned)
        };
        format!(
            "icon {}, description {}",
            field("icon"),
            field("description")
        )
    } else if r.before.is_some() {
        "the original shortcut".into()
    } else {
        "(not there: a launcher Browser Forge created)".into()
    }
}

fn show(v: &Option<StoredValue>) -> String {
    match v {
        None => "(absent)".into(),
        Some(StoredValue::Dword(n)) => format!("dword {n}"),
        Some(StoredValue::String(s)) if s.chars().count() > 50 => {
            format!("\"{}…\"", s.chars().take(50).collect::<String>())
        }
        Some(StoredValue::String(s)) => format!("\"{s}\""),
        Some(StoredValue::Json(v)) => {
            let text = v.to_string();
            if text.chars().count() > 60 {
                format!("{}…", text.chars().take(60).collect::<String>())
            } else {
                text
            }
        }
    }
}

/// Where a record's setting lives: `HKLM\key\name` for the registry, `path: name` for a file.
fn where_of(r: &Record) -> String {
    if r.is_file() {
        format!("{}: {}", r.key, r.name)
    } else {
        format!("HKLM\\{}\\{}", r.key, r.name)
    }
}

/// Asks for confirmation unless `--yes`. A script without `--yes` is refused rather than guessed.
fn confirm(
    yes: bool,
    console: &mut Console<'_>,
    out: &mut dyn Write,
    question: &str,
) -> Result<(), String> {
    if yes {
        return Ok(());
    }
    if !console.interactive {
        return Err("confirmation required: pass --yes (not running in an interactive terminal); nothing was changed".into());
    }
    io(write!(out, "{question} Type 'yes' to continue: "))?;
    io(out.flush())?;
    let mut answer = String::new();
    io(console.input.read_line(&mut answer))?;
    if answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err("aborted: nothing was changed".into())
    }
}

/// A revert without `--feature` undoes every apply ever made for the browser (or for all of
/// them), not just the last one. `--yes` alone is not enough for that: it takes
/// `--i-know-this-reverts-everything`, or typing the browser id at the prompt.
fn confirm_everything(
    args: &RevertArgs,
    preview: &engine::write::RevertPreview,
    console: &mut Console<'_>,
    out: &mut dyn Write,
) -> Result<(), String> {
    let (scope, word, browser_arg) = match (&args.browser, args.all) {
        (Some(b), false) => (b.clone(), b.clone(), format!(" --browser {b}")),
        _ => ("every browser".to_owned(), "all".to_owned(), String::new()),
    };
    io(writeln!(
        out,
        "\nThis restores everything Browser Forge wrote for {scope}: {} value(s) from {} apply run(s), features: {}.",
        preview.chosen.len(),
        preview.runs,
        preview.features.join(", ")
    ))?;
    io(writeln!(
        out,
        "To undo only some of them: browser-forge revert{browser_arg} --feature <id>[,<id>...]"
    ))?;
    if args.everything_confirmed {
        return confirm(args.yes, console, out, "Restore all of them?");
    }
    if args.yes || !console.interactive {
        return Err(format!("reverting everything for {scope} needs --i-know-this-reverts-everything (--yes alone is not enough), or run it in a terminal without --yes and confirm; nothing was changed"));
    }
    io(write!(out, "Type '{word}' to restore all of them: "))?;
    io(out.flush())?;
    let mut answer = String::new();
    io(console.input.read_line(&mut answer))?;
    if answer.trim() == word {
        Ok(())
    } else {
        Err("aborted: nothing was changed".into())
    }
}

pub(crate) fn apply_command(
    cat: &Catalog,
    sys: &dyn System,
    backend: &mut dyn Backend,
    console: &mut Console<'_>,
    out: &mut dyn Write,
    args: &ApplyArgs,
) -> Result<i32, String> {
    let plan_args = PlanArgs {
        preset: args.preset.clone(),
        browser: args.browser.clone(),
        addon: args.addon.clone(),
        enable: args.enable.clone(),
        disable: args.disable.clone(),
        scope: ScopeArg::Machine,
        dry_run: true,
        all_profiles: false,
        profile: None,
        profile_dir: args.profile_dir.clone(),
        json: false,
        reg: false,
        verbose: args.verbose,
        param: args.param.clone(),
        allow_synced_folders: args.allow_synced_folders,
        shortcuts_only: args.shortcuts_only,
    };
    let req = engine::write::ApplyRequest {
        plan: plan_args.request(),
        chrome_confirmed: args.chrome_confirmed,
        firefox_confirmed: args.firefox_confirmed,
        shortcuts_only: args.shortcuts_only,
    };
    // The refusals that need nothing read come first (engine::write::apply_gates), then the plan.
    let prepared = engine::write::prepare_apply(cat, sys, &*backend, &req)?;
    let (result, shortcuts) = (&prepared.plan, &prepared.shortcuts);
    if args.shortcuts_only {
        io(writeln!(
            out,
            "Plan: preset '{}', shortcut features only\nNothing has been written yet; it is written only after you confirm.",
            result.preset
        ))?;
    } else {
        io(output::print_plan(out, result, cat, args.verbose, false))?;
    }
    io(output::print_shortcuts(out, shortcuts))?;

    let changes = |b: &planner::BrowserPlan| engine::write::changes(b, args.shortcuts_only);
    if prepared.to_write == 0 {
        io(writeln!(
            out,
            "\nNothing to write: every planned policy is already set or kept."
        ))?;
        return Ok(0);
    }
    engine::write::apply_elevation(cat, &*backend, &prepared, &req)?;
    let location = backend.parts().1.describe();
    let registry: Vec<&planner::BrowserPlan> = result
        .browsers
        .iter()
        .filter(|b| b.policy_scope.is_some() && changes(b).0 > 0)
        .collect();
    let files: Vec<&planner::BrowserPlan> = result
        .browsers
        .iter()
        .filter(|b| b.policy_scope.is_none() && changes(b) != (0, 0))
        .collect();
    if !registry.is_empty() {
        let n: usize = registry.iter().map(|b| changes(b).0).sum();
        io(writeln!(
            out,
            "\nThis will write {n} policies to HKLM (mandatory level) for {}.",
            registry
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        io(writeln!(out, "The browser will then show \"Managed by your organization\"; that is how browsers mark any policy."))?;
        io(writeln!(
            out,
            "Before writing, the affected keys are exported to a .reg backup next to {location}."
        ))?;
    }
    for b in &files {
        let (policies, prefs) = changes(b);
        if policies > 0 {
            if let Some(path) = &b.policies_json_path {
                io(writeln!(
                    out,
                    "\nThis will merge {policies} policies into {} for {}.",
                    path.display(),
                    b.name
                ))?;
            }
        }
        for p in b.profiles.iter().filter(|p| {
            p.ops
                .iter()
                .any(|o| o.managed && matches!(o.action, Action::Add | Action::Change))
        }) {
            io(writeln!(
                out,
                "\nThis will write {prefs} prefs to the Browser Forge block (// BEGIN browser-forge ... // END browser-forge) of {} for {}.",
                p.path.join("user.js").display(),
                b.name
            ))?;
        }
        if prefs > 0 {
            io(writeln!(
                out,
                "{} must be closed while user.js is changed; the apply is refused if it runs.",
                b.name
            ))?;
        }
        io(writeln!(
            out,
            "Before writing, policies.json, user.js and prefs.js are copied unchanged next to {location}."
        ))?;
    }
    for s in shortcuts.iter().filter(|s| s.to_write().count() > 0) {
        io(writeln!(
            out,
            "\nThis will change or create {} shortcut(s) for {}, exactly the ones listed above. Their target and AppUserModelID stay as they are; each original is copied unchanged next to {location}.",
            s.to_write().count(),
            s.name
        ))?;
    }
    confirm(args.yes, console, out, "Write these values?")?;

    engine::write::execute_apply(cat, sys, backend, &prepared, &req, &mut |done| {
        let head = match done.kind {
            engine::write::WrittenKind::Settings => format!(
                "\nWrote {} value(s) for {} ({} already had the planned value).",
                done.written, done.name, done.unchanged
            ),
            engine::write::WrittenKind::Shortcuts => format!(
                "\nChanged {} shortcut(s) for {} ({} needed no change).",
                done.written, done.name, done.unchanged
            ),
        };
        io(writeln!(out, "{head}"))?;
        for backup in &done.backups {
            io(writeln!(out, "Backup: {backup}"))?;
        }
        io(writeln!(out, "State:  {}", done.state))?;
        if let Some(undo) = &done.undo {
            io(writeln!(out, "Undo:   {undo}"))?;
        }
        Ok(())
    })?;
    Ok(0)
}

pub(crate) fn revert_command(
    sys: &dyn System,
    backend: &mut dyn Backend,
    console: &mut Console<'_>,
    out: &mut dyn Write,
    args: &RevertArgs,
) -> Result<i32, String> {
    let selector = Selector {
        features: args.feature.clone(),
        browser: args.browser.clone(),
        all: args.all,
    };
    let preview = engine::write::revert_preview(backend, &selector)?;
    let location = &preview.location;
    for r in &preview.shared {
        io(writeln!(
            out,
            "Skipping {}: also requested by a feature that is not selected ({}).",
            where_of(r),
            r.features.join(", ")
        ))?;
    }
    if preview.chosen.is_empty() {
        io(writeln!(out, "Nothing to revert (state: {location})."))?;
        return Ok(0);
    }
    io(writeln!(
        out,
        "Will restore {} value(s), from {location}:",
        preview.chosen.len()
    ))?;
    for r in &preview.chosen {
        io(writeln!(
            out,
            "  {}: {} -> {}",
            where_of(r),
            value_text(r, true),
            value_text(r, false)
        ))?;
    }
    if preview.everything {
        confirm_everything(args, &preview, console, out)?;
    } else {
        confirm(args.yes, console, out, "Restore the original values?")?;
    }

    // The confirmations above are the only way to reach this line.
    let done = engine::write::revert(sys, backend, &selector, true)?;
    let noun = if preview.chosen.iter().any(Record::is_file) {
        "key(s) or file(s)"
    } else {
        "key(s)"
    };
    io(writeln!(out, "\nRestored {} value(s); {} were already original; removed {} {noun} created by Browser Forge.", done.restored, done.already_original, done.keys_removed))?;
    for c in &done.changed_since {
        io(writeln!(
            out,
            "WARNING: HKLM\\{c} was changed after the apply; left as it is."
        ))?;
    }
    for c in &done.changed_files {
        io(writeln!(
            out,
            "WARNING: {c} was changed after the apply; left as it is."
        ))?;
    }
    if done.prefs_restored > 0 {
        io(writeln!(
            out,
            "Put back {} pref(s) in prefs.js that the browser had copied from user.js.",
            done.prefs_restored
        ))?;
    }
    for w in &done.pref_warnings {
        io(writeln!(out, "WARNING: {w}"))?;
    }
    for c in &done.still_present {
        io(writeln!(
            out,
            "WARNING: {c} still holds Browser Forge's value after the revert; it stays applied (see `browser-forge check`)."
        ))?;
    }
    if !done.changed_since.is_empty()
        || !done.changed_files.is_empty()
        || !done.still_present.is_empty()
    {
        return Ok(1);
    }
    Ok(0)
}

/// `check`: compares every active record with the machine. Exit code 3 if anything drifted.
pub(crate) fn check_command(
    sys: &dyn System,
    backend: &mut dyn Backend,
    out: &mut dyn Write,
    only: &[String],
    as_json: bool,
) -> Result<i32, String> {
    use adapters::check::{check, Drift};
    let (st, location) = read_state(backend).map_err(|e| e.to_string())?;
    let findings: Vec<_> = check(&st, sys)
        .into_iter()
        .filter(|f| only.is_empty() || only.contains(&f.browser))
        .collect();
    let count = |d: Drift| findings.iter().filter(|f| f.drift == d).count();
    let drifted = findings.len() - count(Drift::Intact);
    let label = |d: Drift| match d {
        Drift::Intact => "ok",
        Drift::Changed => "CHANGED",
        Drift::Missing => "MISSING",
        Drift::Unreadable => "UNREADABLE",
        Drift::CameBack => "CAME BACK",
    };
    if as_json {
        let rows: Vec<_> = findings
            .iter()
            .map(|f| {
                serde_json::json!({
                    "browser": f.browser, "what": f.what, "features": f.features,
                    "status": label(f.drift), "expected": f.expected, "found": f.found,
                    "applied_at": f.applied_at,
                })
            })
            .collect();
        let doc = serde_json::json!({"state": location, "checked": rows.len(), "drifted": drifted, "findings": rows});
        io(writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?
        ))?;
        return Ok(if drifted == 0 { 0 } else { 3 });
    }
    io(writeln!(out, "State: {location}"))?;
    if findings.is_empty() {
        io(writeln!(
            out,
            "Nothing is applied, so there is nothing to check."
        ))?;
        return Ok(0);
    }
    let mut browsers: Vec<&str> = findings.iter().map(|f| f.browser.as_str()).collect();
    browsers.sort_unstable();
    browsers.dedup();
    for b in browsers {
        let mine: Vec<_> = findings.iter().filter(|f| f.browser == b).collect();
        let bad = mine.iter().filter(|f| f.drift != Drift::Intact).count();
        io(writeln!(
            out,
            "{b}: {} checked, {} as written, {bad} drifted",
            mine.len(),
            mine.len() - bad
        ))?;
        for f in mine.iter().filter(|f| f.drift != Drift::Intact) {
            io(writeln!(
                out,
                "  {} {}\n      expected {}, found {}   [{}]   applied {}",
                label(f.drift),
                f.what,
                f.expected,
                f.found,
                f.features.join(", "),
                f.applied_at
            ))?;
        }
    }
    io(writeln!(
        out,
        "\nSummary: {} checked, {} as written, {} changed, {} missing, {} unreadable.",
        findings.len(),
        count(Drift::Intact),
        count(Drift::Changed),
        count(Drift::Missing),
        count(Drift::Unreadable)
    ))?;
    if count(Drift::CameBack) > 0 {
        io(writeln!(
            out,
            "{} reverted value(s) came back. Remove them by hand (see above); Browser Forge no longer tracks them as applied.",
            count(Drift::CameBack)
        ))?;
    }
    if drifted > 0 {
        io(writeln!(
            out,
            "To put it right, run `browser-forge apply` again with the same selection (`browser-forge export` lists the features); an unchanged value is skipped."
        ))?;
    }
    Ok(if drifted == 0 { 0 } else { 3 })
}

pub(crate) fn history_command(
    backend: &mut dyn Backend,
    out: &mut dyn Write,
    args: &HistoryArgs,
) -> Result<i32, String> {
    let (st, location) = read_state(backend).map_err(|e| e.to_string())?;
    if args.json {
        io(write!(out, "{}", st.to_json()))?;
        return Ok(0);
    }
    io(writeln!(out, "State: {location}"))?;
    if st.records.is_empty() {
        io(writeln!(out, "Nothing has been written yet."))?;
    }
    for r in &st.records {
        let status = match r.status {
            Status::Pending => "pending",
            Status::Applied => "applied",
            Status::Reverted => "reverted",
        };
        io(writeln!(
            out,
            "{} {:<8} {} {}: {} -> {}  [{}]",
            r.time,
            status,
            r.browser,
            where_of(r),
            value_text(r, false),
            value_text(r, true),
            r.features.join(", ")
        ))?;
    }
    Ok(0)
}
