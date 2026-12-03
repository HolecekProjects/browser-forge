//! Human-readable output.

use catalog::Catalog;
use detect::{InstalledBrowser, Scope};
use planner::{Action, BrowserPlan, Plan, PolicyOp, PrefOp, Severity, SkipKind};
use std::collections::BTreeMap;
use std::io::{self, Write};

fn short(v: &catalog::Json) -> String {
    let text = v.to_string();
    if text.chars().count() > 72 {
        format!("{}…", text.chars().take(72).collect::<String>())
    } else {
        text
    }
}

fn mark(a: Action) -> &'static str {
    match a {
        Action::Add => "+",
        Action::Change => "~",
        Action::Unchanged => "=",
        Action::KeepExisting => "!",
    }
}

fn scope_name(s: Scope) -> &'static str {
    match s {
        Scope::Machine => "machine-wide",
        Scope::User => "per-user",
    }
}

pub fn print_list(
    out: &mut dyn Write,
    cat: &Catalog,
    installed: &[InstalledBrowser],
    all: bool,
) -> io::Result<()> {
    writeln!(out, "Installed browsers")?;
    if installed.is_empty() {
        writeln!(out, "  (none detected)")?;
    }
    for b in installed {
        writeln!(
            out,
            "  {:<16} {:<28} {:<16} {}",
            b.id,
            b.name,
            b.version.as_deref().unwrap_or("?"),
            scope_name(b.scope)
        )?;
        writeln!(out, "  {:<16} {}", "", b.install_dir.display())?;
        if !b.profiles.is_empty() {
            let names: Vec<String> = b
                .profiles
                .iter()
                .map(|p| {
                    let label = p
                        .name
                        .as_deref()
                        .map_or_else(|| p.dir.clone(), |n| format!("{} ({n})", p.dir));
                    if p.is_default {
                        format!("{label}*")
                    } else {
                        label
                    }
                })
                .collect();
            writeln!(out, "  {:<16} profiles: {}", "", names.join(", "))?;
        }
    }
    let missing: Vec<String> = cat
        .browsers
        .browsers
        .iter()
        .filter(|b| (all || b.phase == 1) && !installed.iter().any(|i| i.id == b.id))
        .map(|b| b.id.clone())
        .collect();
    if !missing.is_empty() {
        writeln!(out, "\nSupported, not detected: {}", missing.join(", "))?;
    }
    let presets: Vec<&str> = cat.presets.presets.keys().map(String::as_str).collect();
    let addons: Vec<&str> = cat.presets.addons.keys().map(String::as_str).collect();
    writeln!(out, "\nPresets: {}", presets.join(", "))?;
    writeln!(out, "Add-ons: {}", addons.join(", "))?;
    writeln!(
        out,
        "Catalog: {} browsers, {} features",
        cat.browsers.browsers.len(),
        cat.feature_ids().len()
    )?;
    Ok(())
}

fn print_policy(out: &mut dyn Write, op: &PolicyOp) -> io::Result<()> {
    let feature = match op.features.as_slice() {
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
        [] => String::new(),
    };
    write!(
        out,
        "    {} {} = {}",
        mark(op.action),
        op.name,
        short(&op.desired)
    )?;
    if op.action == Action::KeepExisting || (op.action == Action::Change && op.existing.is_some()) {
        if let Some(ex) = &op.existing {
            write!(out, "   [existing: {}]", short(ex))?;
        }
    }
    writeln!(out, "   ({feature})")
}

fn print_pref(out: &mut dyn Write, op: &PrefOp) -> io::Result<()> {
    write!(
        out,
        "    {} {} = {}",
        mark(op.action),
        op.name,
        short(&op.desired)
    )?;
    if let (Action::KeepExisting | Action::Change, Some(ex)) = (op.action, &op.existing) {
        write!(out, "   [existing: {}]", short(ex))?;
    }
    writeln!(
        out,
        "   ({})",
        op.features.first().map_or("", String::as_str)
    )
}

pub fn print_plan(
    out: &mut dyn Write,
    plan: &Plan,
    cat: &Catalog,
    verbose: bool,
    dry_run: bool,
) -> io::Result<()> {
    writeln!(
        out,
        "Plan: preset '{}', {} features selected",
        plan.preset,
        plan.features.len()
    )?;
    if dry_run {
        writeln!(
            out,
            "DRY RUN: nothing is written to the registry or to any file."
        )?;
    } else {
        writeln!(
            out,
            "Nothing has been written yet; it is written only after you confirm."
        )?;
    }
    for b in &plan.browsers {
        print_browser(out, b, cat, verbose)?;
    }
    writeln!(
        out,
        "\nLegend: + add   ~ change   = already set   ! existing value kept"
    )
}

fn print_browser(
    out: &mut dyn Write,
    b: &BrowserPlan,
    cat: &Catalog,
    verbose: bool,
) -> io::Result<()> {
    let version = b
        .install
        .as_ref()
        .and_then(|i| i.version.clone())
        .unwrap_or_default();
    let how = b.install.as_ref().map_or("not detected".to_owned(), |i| {
        scope_name(i.scope).to_owned()
    });
    writeln!(out, "\n== {} {version} ({how})", b.name)?;
    if let (Some(scope), Some(def)) = (b.policy_scope, cat.browser(&b.browser)) {
        let hive = if scope == planner::PolicyScope::Machine {
            "HKLM"
        } else {
            "HKCU"
        };
        let key = adapters::policy_key(def, detect::Level::Mandatory).unwrap_or_default();
        let admin = if b.requires_admin {
            "  (needs administrator)"
        } else {
            ""
        };
        writeln!(out, "   target: {hive}\\{key}, mandatory{admin}")?;
    } else if let Some(path) = &b.policies_json_path {
        let admin = if b.requires_admin {
            "  (needs administrator)"
        } else {
            ""
        };
        writeln!(out, "   target: {}{admin}", path.display())?;
    }
    if !b.policies.is_empty() {
        writeln!(out, "  policies:")?;
        for op in &b.policies {
            print_policy(out, op)?;
        }
    }
    for p in &b.profiles {
        if let Some(file) = &p.file {
            // Not a profile: Local State of User Data (chrome://flags).
            writeln!(out, "  {file} ({}):", p.path.display())?;
        } else {
            writeln!(
                out,
                "  {}, profile {} ({}):",
                if b.engine == "gecko" {
                    "user.js"
                } else {
                    "Preferences"
                },
                p.dir,
                p.name.as_deref().unwrap_or("-")
            )?;
        }
        for op in &p.ops {
            print_pref(out, op)?;
        }
    }
    let c = b.counts();
    writeln!(
        out,
        "  summary: {} to add, {} to change, {} already set, {} existing kept",
        c.add, c.change, c.unchanged, c.keep_existing
    )?;

    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for s in &b.skipped {
        let label = match s.kind {
            SkipKind::SkipFor => "not meaningful for this browser",
            SkipKind::NoCapability => "browser cannot do it",
            SkipKind::NotImplemented => "not planned in this phase",
            SkipKind::Unresolved => "unresolved parameter",
            SkipKind::Safety => "refused by safety filter",
            SkipKind::NotInBrowser => "not available in this browser",
        };
        *by_kind.entry(label.to_owned()).or_default() += 1;
    }
    if !by_kind.is_empty() || b.not_applicable > 0 {
        let mut parts: Vec<String> = by_kind.iter().map(|(k, n)| format!("{n} {k}")).collect();
        if b.not_applicable > 0 {
            parts.push(format!("{} without a setting here", b.not_applicable));
        }
        writeln!(out, "  skipped: {}", parts.join(", "))?;
    }
    if verbose {
        for s in &b.skipped {
            writeln!(out, "    - {}: {}", s.feature, s.detail)?;
        }
    }
    for m in b
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Warning)
    {
        writeln!(out, "  WARNING: {}", m.text)?;
    }
    for m in b.messages.iter().filter(|m| {
        m.severity == Severity::Info && (verbose || !m.text.contains("not filtered yet"))
    }) {
        writeln!(out, "  info: {}", m.text)?;
    }
    Ok(())
}

/// The shortcut part of a plan: exactly which files would change and how.
pub fn print_shortcuts(out: &mut dyn Write, plans: &[planner::ShortcutPlan]) -> io::Result<()> {
    use planner::{Action, ShortcutKind};
    for sp in plans {
        writeln!(out, "\n== {} shortcuts", sp.name)?;
        if let Some(icon) = &sp.icon {
            let sizes: Vec<String> = icon.sizes.iter().map(|(w, h)| format!("{w}x{h}")).collect();
            writeln!(
                out,
                "  icon file: {} -> {} ({})",
                icon.source.display(),
                icon.dest.display(),
                sizes.join(", ")
            )?;
        }
        for op in &sp.ops {
            let mark = match (&op.skipped, op.action) {
                (Some(_), _) => "!",
                (_, Action::Add) => "+",
                (_, Action::Change) => "~",
                _ => "=",
            };
            let mut tags = vec![op.place.label().to_owned()];
            if op.machine_wide {
                tags.push("all users, needs administrator".into());
            }
            if op.synced {
                tags.push("OneDrive folder".into());
            }
            writeln!(out, "  {mark} {}  [{}]", op.path.display(), tags.join(", "))?;
            if let ShortcutKind::Create { base, profile, .. } = &op.kind {
                writeln!(
                    out,
                    "      new launcher for profile {profile}, a copy of {}",
                    base.display()
                )?;
            }
            let shown = |v: &Option<String>| v.clone().unwrap_or_else(|| "(none)".into());
            if op.after.icon != op.before.icon {
                let before = op
                    .before
                    .icon
                    .clone()
                    .unwrap_or_else(|| "(the program's own icon)".into());
                writeln!(out, "      icon: {before} -> {}", shown(&op.after.icon))?;
            }
            if op.after.description != op.before.description {
                writeln!(
                    out,
                    "      description: {} -> {}",
                    shown(&op.before.description),
                    shown(&op.after.description)
                )?;
            }
            if op.after.arguments != op.before.arguments {
                writeln!(out, "      arguments: {}", shown(&op.after.arguments))?;
            }
            if let Some(aumid) = &op.aumid {
                writeln!(out, "      AppUserModelID {aumid} stays as it is")?;
            }
            if let Some(why) = &op.skipped {
                writeln!(out, "      skipped: {why}")?;
            }
        }
        let count = |a: Action| {
            sp.ops
                .iter()
                .filter(|o| o.skipped.is_none() && o.action == a)
                .count()
        };
        let skipped = sp.ops.iter().filter(|o| o.skipped.is_some()).count();
        writeln!(
            out,
            "  summary: {} to create, {} to change, {} already as wanted, {} skipped{}",
            count(Action::Add),
            count(Action::Change),
            count(Action::Unchanged),
            skipped,
            if sp.requires_admin {
                " (needs administrator)"
            } else {
                ""
            }
        )?;
        for m in &sp.messages {
            let label = if m.severity == Severity::Warning {
                "WARNING"
            } else {
                "info"
            };
            writeln!(out, "  {label}: {}", m.text)?;
        }
    }
    Ok(())
}
