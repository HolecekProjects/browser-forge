//! The `browser-forge` command line.
//!
//! Read-only commands: `list`, `validate`, `plan --dry-run`, `history`. Writing commands:
//! `apply` and `revert`, which only work for the browser `chromium` (HKLM, mandatory level), only
//! as an administrator and only after confirmation. A `plan` without `--dry-run` is refused.

mod output;
mod profile_file;
mod writes;

use adapters::apply::{Backend, ReadOnlyBackend};
use adapters::{registry_entries, render_reg_file};
use catalog::{validate, Catalog};
use clap::{Args, Parser, Subcommand, ValueEnum};
use detect::{detect_browsers, System};
use std::ffi::OsString;
use std::io::{BufRead, Write};

use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "browser-forge",
    version,
    about = "Configure browsers through their supported policy mechanisms (writes: chromium only for now)"
)]
struct Cli {
    /// Read the catalog from this directory instead of the one built into the binary.
    #[arg(long, global = true, value_name = "DIR")]
    catalog: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show installed browsers (with profiles), presets and catalog size.
    #[command(alias = "detect")]
    List(ListArgs),
    /// Validate the catalog with the same rules as tools/catalog.py.
    Validate,
    /// Show what a preset would change. Nothing is ever written.
    Plan(PlanArgs),
    /// Write a preset's policies to HKLM. Only `chromium` is supported yet; needs administrator rights.
    Apply(ApplyArgs),
    /// Undo what `apply` wrote, restoring the original values recorded in state.json.
    Revert(RevertArgs),
    /// Show what Browser Forge has written (state.json).
    History(HistoryArgs),
    /// Compare what Browser Forge applied with the machine: what a browser update brought back or removed. Reads only.
    Check(CheckArgs),
    /// Print the features applied on this machine as a profile (browser-forge.yaml). Reads only.
    Export(ExportArgs),
    /// Plan (or with --apply, apply) the browsers listed in a profile file.
    Import(ImportArgs),
}

#[derive(Args)]
struct CheckArgs {
    /// Only these browsers (default: every browser with something applied).
    #[arg(long, value_delimiter = ',')]
    browser: Vec<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ExportArgs {
    /// Only these browsers (default: every browser with something applied).
    #[arg(long, value_delimiter = ',')]
    browser: Vec<String>,
}

#[derive(Args)]
struct ImportArgs {
    /// The profile file (see `export`).
    file: PathBuf,
    /// Write it. Without this only the plan is shown.
    #[arg(long)]
    apply: bool,
    /// Do not ask for confirmation (with --apply).
    #[arg(long)]
    yes: bool,
    /// Required to write to Chrome, as for `apply`.
    #[arg(long = "i-know-chrome-is-my-daily-browser")]
    chrome_confirmed: bool,
    /// Required to write to Firefox and Firefox Developer Edition, as for `apply`.
    #[arg(long = "i-know-firefox-is-my-daily-browser")]
    firefox_confirmed: bool,
    #[arg(short, long)]
    verbose: bool,
}

#[derive(Args)]
struct ApplyArgs {
    /// Choose a feature parameter: FEATURE.PARAM=VALUE, e.g. app.custom-icon.icon=C:\icons\work.ico
    #[arg(long = "param", value_name = "FEATURE.PARAM=VALUE")]
    param: Vec<String>,
    /// Also change shortcuts in folders that OneDrive synchronises (the icon file exists on this PC only).
    #[arg(long)]
    allow_synced_folders: bool,
    /// Only the shortcut features: leave policies, preferences and the rest of the preset alone.
    #[arg(long)]
    shortcuts_only: bool,
    /// Write per-profile files (Preferences, user.js) to this profile directory only, given by
    /// path: a test profile the browser does not list. Without it, the default profile.
    #[arg(long, value_name = "PATH")]
    profile_dir: Option<std::path::PathBuf>,
    #[arg(long)]
    preset: String,
    /// Browser id; required. Only `chromium` can be written in this phase.
    #[arg(long, value_delimiter = ',')]
    browser: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    addon: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    enable: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    disable: Vec<String>,
    /// Do not ask for confirmation.
    #[arg(long)]
    yes: bool,
    /// Required to write to Chrome, which is most people's everyday browser.
    #[arg(long = "i-know-chrome-is-my-daily-browser")]
    chrome_confirmed: bool,
    /// Required to write to Firefox and Firefox Developer Edition.
    #[arg(long = "i-know-firefox-is-my-daily-browser")]
    firefox_confirmed: bool,
    #[arg(short, long)]
    verbose: bool,
}

#[derive(Args)]
struct RevertArgs {
    /// Revert the settings of this feature (repeat or comma-separate).
    #[arg(long, value_delimiter = ',')]
    feature: Vec<String>,
    /// Revert everything written for this browser.
    #[arg(long)]
    browser: Option<String>,
    /// Revert everything Browser Forge wrote.
    #[arg(long)]
    all: bool,
    /// Do not ask for confirmation.
    #[arg(long)]
    yes: bool,
    /// Required with --yes when no --feature is given (--browser alone or --all): every apply
    /// for that browser is undone, not only the last one.
    #[arg(long = "i-know-this-reverts-everything")]
    everything_confirmed: bool,
}

#[derive(Args)]
struct HistoryArgs {
    #[arg(long)]
    json: bool,
}

/// Terminal input for confirmations.
pub(crate) struct Console<'a> {
    pub input: &'a mut dyn BufRead,
    /// Whether a person is at the keyboard (stdin is a terminal).
    pub interactive: bool,
}

#[derive(Args)]
struct ListArgs {
    /// Also list browsers of later phases that are not installed.
    #[arg(long)]
    all: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum ScopeArg {
    /// HKLM, needs administrator rights when applied.
    Machine,
    /// HKCU, current user only.
    User,
}

#[derive(Args)]
pub(crate) struct PlanArgs {
    /// Choose a feature parameter: FEATURE.PARAM=VALUE, e.g. app.custom-icon.icon=C:\icons\work.ico
    #[arg(long = "param", value_name = "FEATURE.PARAM=VALUE")]
    param: Vec<String>,
    /// Also change shortcuts in folders that OneDrive synchronises (the icon file exists on this PC only).
    #[arg(long)]
    allow_synced_folders: bool,
    /// Only the shortcut features: leave policies, preferences and the rest of the preset alone.
    #[arg(long)]
    shortcuts_only: bool,
    #[arg(long)]
    preset: String,
    /// Browser id (repeat or comma-separate). Default: every detected browser.
    #[arg(long, value_delimiter = ',')]
    browser: Vec<String>,
    /// Add-on set to include (e.g. performance).
    #[arg(long, value_delimiter = ',')]
    addon: Vec<String>,
    /// Feature id to add on top of the preset.
    #[arg(long, value_delimiter = ',')]
    enable: Vec<String>,
    /// Feature id to remove from the preset.
    #[arg(long, value_delimiter = ',')]
    disable: Vec<String>,
    /// Where Chromium policies would be written.
    #[arg(long, value_enum, default_value_t = ScopeArg::Machine)]
    scope: ScopeArg,
    /// Required: show the plan only. Applying is not implemented yet.
    #[arg(long)]
    dry_run: bool,
    /// Plan user.js for every Firefox profile (default: the default profile only).
    #[arg(long)]
    all_profiles: bool,
    /// Plan user.js for the Firefox profile with this directory name or display name.
    #[arg(long)]
    profile: Option<String>,
    /// Plan per-profile files for this profile directory only, given by path (a test profile the
    /// browser does not list, e.g. one started with --user-data-dir).
    #[arg(long, value_name = "PATH")]
    profile_dir: Option<std::path::PathBuf>,
    #[arg(long)]
    json: bool,
    /// Print the registry entries of Chromium browsers as .reg text (stdout only).
    #[arg(long)]
    reg: bool,
    #[arg(short, long)]
    verbose: bool,
}

/// Runs the CLI with a backend that cannot write (`apply` and `revert` then refuse). `sys` is the
/// read-only view of the machine.
pub fn run<I, T>(args: I, sys: &dyn System, out: &mut dyn Write, err: &mut dyn Write) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run_with(
        args,
        sys,
        &mut ReadOnlyBackend::new(),
        &mut std::io::empty(),
        false,
        out,
        err,
    )
}

/// Runs the CLI with a real (or mock) write backend and terminal input. Only `main` passes the
/// real Windows backend.
pub fn run_with<I, T>(
    args: I,
    sys: &dyn System,
    backend: &mut dyn Backend,
    input: &mut dyn BufRead,
    interactive: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => {
            let code = if e.use_stderr() { 2 } else { 0 };
            let target: &mut dyn Write = if code == 0 { out } else { err };
            let _ = write!(target, "{}", e.render());
            return code;
        }
    };
    let mut console = Console { input, interactive };
    match dispatch(cli, sys, backend, &mut console, out) {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            1
        }
    }
}

fn io<T>(r: std::io::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

fn dispatch(
    cli: Cli,
    sys: &dyn System,
    backend: &mut dyn Backend,
    console: &mut Console<'_>,
    out: &mut dyn Write,
) -> Result<i32, String> {
    let cat = match &cli.catalog {
        Some(dir) => Catalog::from_dir(dir),
        None => Catalog::embedded(),
    }
    .map_err(|e| e.to_string())?;
    run_command(cli.command, &cat, sys, backend, console, out)
}

fn run_command(
    command: Command,
    cat: &Catalog,
    sys: &dyn System,
    backend: &mut dyn Backend,
    console: &mut Console<'_>,
    out: &mut dyn Write,
) -> Result<i32, String> {
    match command {
        Command::Validate => {
            let errors = validate(cat);
            if errors.is_empty() {
                io(writeln!(
                    out,
                    "OK: {} features, {} browsers, {} presets",
                    cat.feature_ids().len(),
                    cat.browsers.browsers.len(),
                    cat.presets.presets.len()
                ))?;
                return Ok(0);
            }
            for e in &errors {
                io(writeln!(out, "{e}"))?;
            }
            io(writeln!(out, "{} problem(s)", errors.len()))?;
            Ok(1)
        }
        Command::List(args) => {
            let installed = detect_browsers(cat, sys);
            if args.json {
                let doc = serde_json::json!({
                    "installed": installed,
                    "presets": cat.presets.presets.keys().collect::<Vec<_>>(),
                    "addons": cat.presets.addons.keys().collect::<Vec<_>>(),
                    "catalog": {"browsers": cat.browsers.browsers.len(), "features": cat.feature_ids().len()},
                });
                io(writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?
                ))?;
            } else {
                io(output::print_list(out, cat, &installed, args.all))?;
            }
            Ok(0)
        }
        Command::Plan(args) => plan_command(cat, sys, out, &args),
        Command::Apply(args) => writes::apply_command(cat, sys, backend, console, out, &args),
        Command::Revert(args) => writes::revert_command(sys, backend, console, out, &args),
        Command::History(args) => writes::history_command(backend, out, &args),
        Command::Check(args) => writes::check_command(sys, backend, out, &args.browser, args.json),
        Command::Export(args) => profile_file::export(backend, &args.browser, out),
        Command::Import(args) => import_command(cat, sys, backend, console, out, &args),
    }
}

/// `import`: the entries of a profile file, one browser after another, as `plan --dry-run` or (with
/// `--apply`) as `apply`. The file only supplies the selection; confirmations come from here.
fn import_command(
    cat: &Catalog,
    sys: &dyn System,
    backend: &mut dyn Backend,
    console: &mut Console<'_>,
    out: &mut dyn Write,
    args: &ImportArgs,
) -> Result<i32, String> {
    let doc = profile_file::read(sys, cat, &args.file)?;
    if doc.browsers.is_empty() {
        io(writeln!(
            out,
            "The profile names no browser: nothing to do."
        ))?;
        return Ok(0);
    }
    let mut worst = 0;
    for (browser, entry) in &doc.browsers {
        io(writeln!(
            out,
            "\n=== import: {browser} ({}) ===",
            if args.apply { "apply" } else { "plan only" }
        ))?;
        let mut extra: Vec<&str> = Vec::new();
        if args.apply {
            if args.yes {
                extra.push("--yes");
            }
            if args.chrome_confirmed {
                extra.push("--i-know-chrome-is-my-daily-browser");
            }
            if args.firefox_confirmed {
                extra.push("--i-know-firefox-is-my-daily-browser");
            }
        } else {
            extra.push("--dry-run");
        }
        if args.verbose {
            extra.push("--verbose");
        }
        let argv = profile_file::argv(
            if args.apply { "apply" } else { "plan" },
            browser,
            entry,
            &extra,
        );
        let cli = Cli::try_parse_from(argv).map_err(|e| e.to_string())?;
        match run_command(cli.command, cat, sys, backend, console, out) {
            Ok(code) => worst = worst.max(code),
            Err(message) => {
                io(writeln!(out, "error: {message}"))?;
                worst = worst.max(1);
            }
        }
    }
    Ok(worst)
}

fn plan_command(
    cat: &Catalog,
    sys: &dyn System,
    out: &mut dyn Write,
    args: &PlanArgs,
) -> Result<i32, String> {
    if !args.dry_run {
        return Err("applying is not implemented in this build; pass --dry-run to see the plan (nothing is written)".into());
    }
    let result = compute_plan(cat, sys, args)?;
    let shortcuts = compute_shortcuts(cat, sys, args, &result)?;

    if args.json {
        let rendered: Vec<_> = result
            .browsers
            .iter()
            .filter_map(|b| {
                Some((
                    b.browser.clone(),
                    registry_entries(cat.browser(&b.browser)?, b),
                ))
            })
            .filter(|(_, e)| !e.is_empty())
            .collect();
        let doc = serde_json::json!({"dry_run": true, "plan": result, "registry": rendered.into_iter().collect::<std::collections::BTreeMap<_, _>>(), "shortcuts": shortcuts});
        io(writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?
        ))?;
    } else if args.reg {
        for b in &result.browsers {
            let Some(def) = cat.browser(&b.browser) else {
                continue;
            };
            let entries = registry_entries(def, b);
            if !entries.is_empty() {
                io(write!(
                    out,
                    "; {} ({} entries) - dry run, not imported\r\n{}",
                    b.name,
                    entries.len(),
                    render_reg_file(&entries)
                ))?;
            }
        }
    } else {
        if args.shortcuts_only {
            io(writeln!(
                out,
                "Plan: preset '{}', shortcut features only\nDRY RUN: nothing is written to the registry or to any file.",
                result.preset
            ))?;
        } else {
            io(output::print_plan(out, &result, cat, args.verbose, true))?;
        }
        io(output::print_shortcuts(out, &shortcuts))?;
    }
    Ok(0)
}

/// Detects, gathers existing state and plans; the part of `plan` that `apply` reuses. The work is
/// done by `engine`, which the GUI uses too.
pub(crate) fn compute_plan(
    cat: &Catalog,
    sys: &dyn System,
    args: &PlanArgs,
) -> Result<planner::Plan, String> {
    engine::compute_plan(cat, sys, &args.request())
}

/// Plans the shortcut features of the selected features (see `engine::compute_shortcuts`).
pub(crate) fn compute_shortcuts(
    cat: &Catalog,
    sys: &dyn System,
    args: &PlanArgs,
    plan: &planner::Plan,
) -> Result<Vec<planner::ShortcutPlan>, String> {
    engine::compute_shortcuts(cat, sys, &args.request(), plan)
}

impl PlanArgs {
    /// The same choices as plain data, for `engine`.
    fn request(&self) -> engine::PlanRequest {
        engine::PlanRequest {
            preset: self.preset.clone(),
            browsers: self.browser.clone(),
            addons: self.addon.clone(),
            enable: self.enable.clone(),
            disable: self.disable.clone(),
            scope: match self.scope {
                ScopeArg::Machine => engine::Scope::Machine,
                ScopeArg::User => engine::Scope::User,
            },
            all_profiles: self.all_profiles,
            profile: self.profile.clone(),
            profile_dir: self.profile_dir.clone(),
            params: self.param.clone(),
            allow_synced_folders: self.allow_synced_folders,
        }
    }
}
