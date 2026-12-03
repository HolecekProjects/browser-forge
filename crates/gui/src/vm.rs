//! View-model: what the window shows, as plain data. Built from the catalog, the detected
//! browsers, the state file and a plan from `engine`; no I/O here, so it is unit-tested.

use catalog::Catalog;
use detect::InstalledBrowser;
use planner::{BrowserPlan, SkipKind};
use state::{State, Status};
use std::collections::{BTreeMap, BTreeSet};

/// One detected browser in the left panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserRow {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub install_dir: String,
    /// `per-user` or `machine-wide`.
    pub scope: &'static str,
    pub running: bool,
    /// Settings Browser Forge wrote for this browser and has not reverted.
    pub applied: usize,
    /// Tested on a real machine (catalog `verified`), or only catalog + adapter.
    pub verified: bool,
}

/// Whether a feature can be set for the selected browser, and why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable(String),
}

/// One feature in the right panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub risk: String,
    pub availability: Availability,
}

/// A catalog category (Look & feel, Privacy, ...) with its features.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryRows {
    pub category: String,
    pub title: String,
    pub features: Vec<FeatureRow>,
}

/// The left panel: one row per detected install, in detection order. `running` answers whether
/// a process runs from an executable path (the window passes `System::is_exe_running`), so
/// browsers that share a process name (Firefox and Developer Edition) are told apart.
pub fn browser_rows(
    cat: &Catalog,
    installed: &[InstalledBrowser],
    st: &State,
    running: &dyn Fn(&std::path::Path) -> bool,
) -> Vec<BrowserRow> {
    installed
        .iter()
        .map(|b| {
            let def = cat.browser(&b.id);
            BrowserRow {
                id: b.id.clone(),
                name: b.name.clone(),
                version: b.version.clone(),
                install_dir: b.install_dir.display().to_string(),
                scope: if b.scope == detect::Scope::User {
                    "per-user"
                } else {
                    "machine-wide"
                },
                running: running(&b.exe),
                applied: st
                    .records
                    .iter()
                    .filter(|r| r.browser == b.id && r.status == Status::Applied)
                    .count(),
                verified: def.is_some_and(|d| d.verified),
            }
        })
        .collect()
}

/// The requests whose plans tell which features a browser can take: every feature of the
/// catalog, for that browser only, split into groups without conflicting features (the planner
/// refuses `conflicts_with` pairs in one selection). The planner's skips give the reasons;
/// nothing is written.
pub fn availability_requests(cat: &Catalog, browser: &str) -> Vec<engine::PlanRequest> {
    let conflict = |a: &str, b: &str| {
        let lists = |x: &str, y: &str| {
            cat.feature(x)
                .is_some_and(|f| f.conflicts_with.iter().any(|c| c == y))
        };
        lists(a, b) || lists(b, a)
    };
    let mut groups: Vec<Vec<String>> = Vec::new();
    for id in cat.features().filter_map(|(_, f)| f.id.clone()) {
        match groups
            .iter_mut()
            .find(|g| !g.iter().any(|other| conflict(other, &id)))
        {
            Some(g) => g.push(id),
            None => groups.push(vec![id]),
        }
    }
    groups
        .into_iter()
        .map(|enable| engine::PlanRequest {
            preset: "none".into(),
            browsers: vec![browser.to_owned()],
            enable,
            ..engine::PlanRequest::default()
        })
        .collect()
}

/// The right panel for one browser: every catalog feature, grouped by category, with whether the
/// plans for that browser (see [`availability_requests`]) have something to write for it. With
/// no plans (nothing selected yet) every feature shows as available.
pub fn feature_rows(cat: &Catalog, plans: &[&BrowserPlan]) -> Vec<CategoryRows> {
    feature_rows_with(cat, plans, &BTreeSet::new())
}

/// The features whose only setting for this browser is a shortcut (icon, name, launchers,
/// launch arguments): the shortcut planner (`engine::compute_shortcuts`) handles them, so the
/// policy planner has nothing to say about them. Read from the catalog: the browser must have
/// the `shortcut` capability and one of the blocks it inherits must have a `shortcut` entry.
pub fn shortcut_features(cat: &Catalog, browser: &str) -> BTreeSet<String> {
    let Some(def) = cat.browser(browser) else {
        return BTreeSet::new();
    };
    if !def.has_capability("shortcut") {
        return BTreeSet::new();
    }
    cat.features()
        .filter(|(_, f)| !f.skip_for.iter().any(|s| s == browser))
        .filter(|(_, f)| {
            f.apply.as_ref().is_some_and(|apply| {
                def.inherits
                    .iter()
                    .filter_map(|key| apply.get(key).and_then(|b| b.get("shortcut")))
                    .filter_map(|s| s.as_object())
                    // Launch switches alone (`args`) only go into the per-profile launchers.
                    .any(|s| s.keys().any(|k| k != "args"))
            })
        })
        .filter_map(|(_, f)| f.id.clone())
        .collect()
}

/// Whether the feature force-installs a browser extension (by policy): the window warns that it
/// cannot be uninstalled in the browser until the feature is reverted.
pub fn installs_extension(cat: &Catalog, feature: &str) -> bool {
    cat.feature(feature)
        .is_some_and(|f| f.apply.is_none() && (!f.extensions.is_empty() || feature == "ext.custom"))
}

/// [`feature_rows`], with features known to be available whatever the plans say (the shortcut
/// features of [`shortcut_features`]).
pub fn feature_rows_with(
    cat: &Catalog,
    plans: &[&BrowserPlan],
    also_available: &BTreeSet<String>,
) -> Vec<CategoryRows> {
    let planned: BTreeSet<&str> = plans
        .iter()
        .flat_map(|p| {
            p.policies.iter().flat_map(|o| o.features.iter()).chain(
                p.profiles
                    .iter()
                    .flat_map(|pr| pr.ops.iter().flat_map(|o| o.features.iter())),
            )
        })
        .map(String::as_str)
        .collect();
    cat.categories
        .iter()
        .map(|c| CategoryRows {
            category: c.category.clone(),
            title: c.title.clone(),
            features: c
                .features
                .iter()
                .filter_map(|f| {
                    let id = f.id.clone()?;
                    let availability = if plans.is_empty() {
                        Availability::Available
                    } else {
                        reason(
                            plans,
                            &id,
                            planned.contains(id.as_str()) || also_available.contains(&id),
                            &f.params.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
                        )
                    };
                    Some(FeatureRow {
                        title: f.title.clone().unwrap_or_else(|| id.clone()),
                        description: f.description.clone().unwrap_or_default(),
                        risk: f.risk.clone().unwrap_or_default(),
                        id,
                        availability,
                    })
                })
                .collect(),
        })
        .collect()
}

fn reason(plans: &[&BrowserPlan], id: &str, planned: bool, params: &[&str]) -> Availability {
    if planned {
        return Availability::Available;
    }
    let skips: Vec<_> = plans
        .iter()
        .flat_map(|p| p.skipped.iter())
        .filter(|s| s.feature == id)
        .collect();
    // Only waiting for what the person fills in (ext.custom's list, empty by default): the
    // switch is available and the parameter is asked for next to it.
    if !skips.is_empty()
        && skips.iter().all(|s| {
            s.kind == SkipKind::Unresolved
                && params
                    .iter()
                    .any(|p| s.detail.starts_with(&format!("{p}: ")))
        })
    {
        return Availability::Available;
    }
    match skips.first() {
        Some(s) => Availability::Unavailable(match s.kind {
            SkipKind::SkipFor => "not for this browser (catalog)".into(),
            SkipKind::NoCapability => format!("the browser cannot do this: {}", s.detail),
            SkipKind::NotImplemented => format!("not implemented yet: {}", s.detail),
            SkipKind::Unresolved => format!("needs a parameter: {}", s.detail),
            SkipKind::Safety => format!("blocked by the safety rules: {}", s.detail),
            SkipKind::NotInBrowser => "the browser has no such setting".into(),
        }),
        None => Availability::Unavailable("no setting for this browser".into()),
    }
}

// ------------------------------------------------------------------ plan preview (stage B)

/// The request for the features checked for one browser: the same as
/// `plan --preset none --browser <id> --enable <features>` on the command line.
pub fn selection_request(browser: &str, checked: &[String]) -> engine::PlanRequest {
    engine::PlanRequest {
        preset: "none".into(),
        browsers: vec![browser.to_owned()],
        enable: checked.to_vec(),
        ..engine::PlanRequest::default()
    }
}

/// One line of the preview: where, what, from what to what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    /// The registry key, file or shortcut the value lives in.
    pub place: String,
    pub name: String,
    /// `(absent)` when it does not exist yet.
    pub old: String,
    pub new: String,
    pub action: planner::Action,
    pub features: String,
}

/// The preview for one browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanView {
    pub browser: String,
    pub name: String,
    pub requires_admin: bool,
    /// Lines that would change something (add or change).
    pub writes: Vec<DiffLine>,
    /// Lines already as planned, or kept because another value is there.
    pub other: Vec<DiffLine>,
    /// Things to know before applying: values of someone else that stay, a running browser, ...
    pub warnings: Vec<String>,
    /// Settings that go back to what they were, because an applied feature was switched off
    /// (see [`revert_lines`]).
    pub reverts: Vec<String>,
}

impl PlanView {
    /// Nothing would be written or reverted.
    pub fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.reverts.is_empty()
    }
}

/// The features applied for a browser now (state.json).
pub fn applied_features(applied: &[AppliedBrowser], browser: &str) -> BTreeSet<String> {
    applied
        .iter()
        .filter(|a| a.browser == browser)
        .flat_map(|a| a.features.iter().map(|(f, _)| f.clone()))
        .collect()
}

/// One line per record a revert would restore: where, and the value it goes back to.
pub fn revert_lines(records: &[state::Record]) -> Vec<String> {
    records
        .iter()
        .map(|r| {
            let place = if r.is_file() {
                format!("{} ({})", r.key, r.name)
            } else {
                format!("{}:{}/{}", r.hive, r.key, r.name)
            };
            let back = r
                .before
                .as_ref()
                .map_or_else(|| "(absent)".to_owned(), stored);
            format!(
                "{place}: {} -> {back}  [{}]",
                stored(&r.after),
                r.features.join(", ")
            )
        })
        .collect()
}

fn text(v: Option<&catalog::Json>) -> String {
    v.map_or_else(|| "(absent)".to_owned(), |v| v.to_string())
}

fn target(cat: &Catalog, b: &BrowserPlan) -> String {
    if let (Some(scope), Some(def)) = (b.policy_scope, cat.browser(&b.browser)) {
        let hive = if scope == planner::PolicyScope::Machine {
            "HKLM"
        } else {
            "HKCU"
        };
        let key = adapters::policy_key(def, detect::Level::Mandatory).unwrap_or_default();
        return format!("{hive}\\{key}");
    }
    b.policies_json_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

/// The preview of a plan: per browser, the values that would be written and the warnings.
/// `running` tells whether the browser runs (its profile files cannot be written then).
pub fn plan_views(
    cat: &Catalog,
    plan: &planner::Plan,
    shortcuts: &[planner::ShortcutPlan],
    running: &dyn Fn(&str) -> bool,
) -> Vec<PlanView> {
    use planner::Action;
    plan.browsers
        .iter()
        .map(|b| {
            let mut lines = Vec::new();
            let place = target(cat, b);
            for op in &b.policies {
                lines.push(DiffLine {
                    place: place.clone(),
                    name: op.name.clone(),
                    old: text(op.existing.as_ref()),
                    new: op.result.to_string(),
                    action: op.action,
                    features: op.features.join(", "),
                });
            }
            // The file in the profile directory that holds the values.
            let profile_file = if b.engine == "gecko" {
                "user.js"
            } else {
                "Preferences"
            };
            for p in &b.profiles {
                for op in &p.ops {
                    lines.push(DiffLine {
                        place: p
                            .path
                            .join(p.file.as_deref().unwrap_or(profile_file))
                            .display()
                            .to_string(),
                        name: op.name.clone(),
                        old: text(op.existing.as_ref()),
                        new: op.desired.to_string(),
                        action: op.action,
                        features: op.features.join(", "),
                    });
                }
            }
            let mut requires_admin = b.requires_admin;
            for s in shortcuts.iter().filter(|s| s.browser == b.browser) {
                requires_admin |= s.requires_admin;
                for op in s.ops.iter().filter(|o| o.skipped.is_none()) {
                    lines.push(DiffLine {
                        place: op.path.display().to_string(),
                        name: "shortcut".into(),
                        old: format!("{:?}", op.before.icon),
                        new: format!("{:?}", op.after.icon),
                        action: op.action,
                        features: op.features.join(", "),
                    });
                }
            }
            let mut warnings = Vec::new();
            for l in lines.iter().filter(|l| l.action == Action::KeepExisting) {
                warnings.push(format!(
                    "{} {}: another value is already set ({}); it is kept, Browser Forge's {} is not written",
                    l.place, l.name, l.old, l.new
                ));
            }
            let profile_writes = b.profiles.iter().any(|p| {
                p.ops
                    .iter()
                    .any(|o| matches!(o.action, Action::Add | Action::Change))
            });
            let exe = cat
                .browser(&b.browser)
                .and_then(|d| d.process.get("windows"))
                .cloned()
                .unwrap_or_default();
            if profile_writes && !exe.is_empty() && running(&exe) {
                warnings.push(format!(
                    "{} is running ({exe}): close it before applying, its profile files are refused while it runs",
                    b.name
                ));
            }
            for m in &b.messages {
                if m.severity != planner::Severity::Info {
                    warnings.push(m.text.clone());
                }
            }
            let (writes, other) = lines
                .into_iter()
                .partition(|l| matches!(l.action, Action::Add | Action::Change));
            PlanView {
                browser: b.browser.clone(),
                name: b.name.clone(),
                requires_admin,
                writes,
                other,
                warnings,
                reverts: Vec::new(),
            }
        })
        .collect()
}

// ------------------------------------------------------- applied, history, check (stage C)

/// What Browser Forge applied for one browser, by feature: the revert panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedBrowser {
    pub browser: String,
    /// Feature ids with how many applied settings each has, in first-applied order.
    pub features: Vec<(String, usize)>,
}

/// The applied (not reverted) settings of the state, grouped by browser and feature.
pub fn applied(st: &State) -> Vec<AppliedBrowser> {
    let mut out: Vec<AppliedBrowser> = Vec::new();
    for r in st.records.iter().filter(|r| r.status == Status::Applied) {
        let pos = match out.iter().position(|b| b.browser == r.browser) {
            Some(p) => p,
            None => {
                out.push(AppliedBrowser {
                    browser: r.browser.clone(),
                    features: Vec::new(),
                });
                out.len() - 1
            }
        };
        let features = &mut out[pos].features;
        for f in &r.features {
            match features.iter_mut().find(|(id, _)| id == f) {
                Some((_, n)) => *n += 1,
                None => features.push((f.clone(), 1)),
            }
        }
    }
    out
}

/// One line of the history: one setting Browser Forge wrote, latest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub time: String,
    pub browser: String,
    pub features: String,
    pub place: String,
    pub before: String,
    pub after: String,
    /// `applied`, `reverted` or `pending`.
    pub status: &'static str,
    pub reverted_at: Option<String>,
}

fn stored(v: &state::StoredValue) -> String {
    match v {
        state::StoredValue::Dword(n) => n.to_string(),
        state::StoredValue::String(s) => format!("{s:?}"),
        state::StoredValue::Json(j) => {
            let s = j.to_string();
            if s.chars().count() > 80 {
                format!("{}...", s.chars().take(80).collect::<String>())
            } else {
                s
            }
        }
    }
}

/// Every record of the state, latest first.
pub fn history(st: &State) -> Vec<HistoryRow> {
    st.records
        .iter()
        .rev()
        .map(|r| HistoryRow {
            time: r.time.clone(),
            browser: r.browser.clone(),
            features: r.features.join(", "),
            place: if r.is_file() {
                format!("{} ({})", r.key, r.name)
            } else {
                format!("{}:{}/{}", r.hive, r.key, r.name)
            },
            before: r
                .before
                .as_ref()
                .map_or_else(|| "(absent)".to_owned(), stored),
            after: stored(&r.after),
            status: match r.status {
                Status::Applied => "applied",
                Status::Reverted => "reverted",
                Status::Pending => "pending",
            },
            reverted_at: r.reverted_at.clone(),
        })
        .collect()
}

/// One line of the drift check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckRow {
    pub browser: String,
    pub what: String,
    /// `ok`, `CHANGED`, `MISSING`, `UNREADABLE` or `CAME BACK`, as the CLI prints them.
    pub status: &'static str,
    pub expected: String,
    pub found: String,
    pub features: String,
}

/// The findings of `adapters::check::check`, problems first.
pub fn check_rows(findings: &[adapters::check::Finding]) -> Vec<CheckRow> {
    use adapters::check::Drift;
    let mut rows: Vec<CheckRow> = findings
        .iter()
        .map(|f| CheckRow {
            browser: f.browser.clone(),
            what: f.what.clone(),
            status: match f.drift {
                Drift::Intact => "ok",
                Drift::Changed => "CHANGED",
                Drift::Missing => "MISSING",
                Drift::Unreadable => "UNREADABLE",
                Drift::CameBack => "CAME BACK",
            },
            expected: f.expected.clone(),
            found: f.found.clone(),
            features: f.features.join(", "),
        })
        .collect();
    rows.sort_by_key(|r| r.status == "ok");
    rows
}

/// The revert of exactly the features one apply wrote for one browser (the GUI's "Undo").
pub fn undo_selector(browser: &str, features: &[String]) -> state::Selector {
    state::Selector {
        features: features.to_vec(),
        browser: Some(browser.to_owned()),
        all: false,
    }
}

// ------------------------------------------------- presets, parameters, profiles (stage D)

/// The presets of the catalog, as (id, title), in catalog order.
pub fn presets(cat: &Catalog) -> Vec<(String, String)> {
    cat.presets
        .presets
        .iter()
        .map(|(id, p)| (id.clone(), p.title.clone().unwrap_or_else(|| id.clone())))
        .collect()
}

/// The features a preset selects, with what it extends: the same as `--preset` on the command
/// line.
pub fn preset_features(cat: &Catalog, preset: &str) -> Result<Vec<String>, String> {
    planner::select_features(
        cat,
        &planner::Selection {
            preset: preset.to_owned(),
            addons: Vec::new(),
            enable: Vec::new(),
            disable: Vec::new(),
        },
    )
    .map_err(|e| e.to_string())
}

/// One parameter of a feature (an icon file, a name, a choice).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamSpec {
    /// `FEATURE.PARAM`, as on the command line.
    pub key: String,
    pub kind: String,
    pub default: String,
    pub choices: Vec<String>,
}

fn json_text(v: &catalog::Json) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

/// The parameters of a feature.
pub fn feature_params(cat: &Catalog, feature: &str) -> Vec<ParamSpec> {
    cat.feature(feature)
        .map(|f| {
            f.params
                .iter()
                .map(|p| ParamSpec {
                    key: format!("{feature}.{}", p.id),
                    kind: p.kind.clone(),
                    default: json_text(&p.default),
                    choices: p
                        .choices
                        .as_ref()
                        .map(|c| c.keys().cloned().collect())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The request for the checked features of one browser with the parameters chosen for them
/// (empty values are left out, so the catalog default applies).
pub fn selection_request_with(
    browser: &str,
    checked: &[String],
    params: &BTreeMap<String, String>,
) -> engine::PlanRequest {
    let mut req = selection_request(browser, checked);
    req.params = params
        .iter()
        .filter(|(k, v)| {
            !v.trim().is_empty()
                && k.rsplit_once('.')
                    .is_some_and(|(f, _)| checked.iter().any(|c| c == f))
        })
        .map(|(k, v)| format!("{k}={}", v.trim()))
        .collect();
    req
}

/// The GUI's selection as a profile: per browser, the checked features and their parameters.
pub fn profile_of(
    checked: &BTreeMap<String, BTreeSet<String>>,
    params: &BTreeMap<String, BTreeMap<String, String>>,
) -> engine::profile::ProfileDoc {
    engine::profile::ProfileDoc {
        version: engine::profile::VERSION,
        browsers: checked
            .iter()
            .filter(|(_, f)| !f.is_empty())
            .map(|(browser, features)| {
                let mine: BTreeMap<String, String> = params
                    .get(browser)
                    .map(|p| {
                        p.iter()
                            .filter(|(k, v)| {
                                !v.trim().is_empty()
                                    && k.rsplit_once('.')
                                        .is_some_and(|(f, _)| features.contains(f))
                            })
                            .map(|(k, v)| (k.clone(), v.trim().to_owned()))
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    browser.clone(),
                    engine::profile::Entry::features(features.iter().cloned().collect(), mine),
                )
            })
            .collect(),
    }
}

/// The checked features and parameters per browser of a loaded profile. Presets and add-ons are
/// expanded the way `--preset` / `--addon` are.
pub type Selected = (
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, BTreeMap<String, String>>,
);

/// A loaded profile as the GUI's selection.
pub fn selection_of(cat: &Catalog, doc: &engine::profile::ProfileDoc) -> Result<Selected, String> {
    let mut checked = BTreeMap::new();
    let mut params = BTreeMap::new();
    for (browser, e) in &doc.browsers {
        let features = planner::select_features(
            cat,
            &planner::Selection {
                preset: e.preset.clone(),
                addons: e.addons.clone(),
                enable: e.enable.clone(),
                disable: e.disable.clone(),
            },
        )
        .map_err(|err| format!("{browser}: {err}"))?;
        checked.insert(browser.clone(), features.into_iter().collect());
        params.insert(browser.clone(), e.params.clone());
    }
    Ok((checked, params))
}
