//! Planning of shortcut changes (the `shortcut` mechanism of the catalog): a new icon, a new
//! description (the "name"), and launchers per profile. Pure: it gets the shortcuts that were
//! found and the icon that was prepared as data, and says what would change.
//!
//! Rules that keep it safe:
//! * only shortcuts that start the browser itself were found in the first place (see `detect`);
//! * a shortcut pinned to the taskbar gets a new icon only: its name is the file name that the
//!   pin refers to, and its AppUserModelID, item-ID list and taskbar registry data are never
//!   touched by anything;
//! * an existing shortcut is never renamed: "name" sets its description (the tooltip);
//! * a shortcut in a OneDrive folder is skipped unless the user allowed it, because the icon
//!   file lives on this PC only;
//! * launcher arguments are checked against the forbidden switches of the safety rules.

use crate::params::{resolve, Resolved};
use crate::types::{Action, Message, Severity};
use catalog::{Browser, Catalog, Json, Param, SafetyRules};
use detect::{InstalledBrowser, Place, PreparedIcon, Profile, ShortcutScan};
use serde::Serialize;
use std::path::PathBuf;

/// `--param feature.param=value`: a parameter value chosen by the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamOverride {
    pub feature: String,
    pub param: String,
    pub value: String,
}

impl ParamOverride {
    /// `app.custom-icon.icon=C:\icons\work.ico` (the feature id may contain dots; the parameter
    /// is what follows the last one).
    pub fn parse(text: &str) -> Result<ParamOverride, String> {
        let (key, value) = text
            .split_once('=')
            .ok_or_else(|| format!("{text}: expected FEATURE.PARAM=VALUE"))?;
        let (feature, param) = key
            .rsplit_once('.')
            .filter(|(f, p)| !f.is_empty() && !p.is_empty())
            .ok_or_else(|| format!("{text}: expected FEATURE.PARAM=VALUE"))?;
        Ok(ParamOverride {
            feature: feature.to_owned(),
            param: param.to_owned(),
            value: value.to_owned(),
        })
    }
}

/// Everything the planner needs to plan the shortcuts of one browser.
pub struct ShortcutInput<'a> {
    pub browser: &'a Browser,
    pub installed: Option<&'a InstalledBrowser>,
    pub scan: &'a ShortcutScan,
    /// The icon the user gave, prepared by `detect::prepare_icon`.
    pub icon: Option<&'a Result<PreparedIcon, String>>,
    /// The profiles launchers are made for.
    pub profiles: &'a [Profile],
    pub allow_synced: bool,
    pub overrides: &'a [ParamOverride],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShortcutKind {
    /// Change an existing shortcut.
    Edit,
    /// Create a launcher for one profile, as a copy of `base`.
    Create {
        base: PathBuf,
        base_sha256: String,
        profile: String,
    },
}

/// What a shortcut has now (before) or would have (after).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ShortcutFields {
    pub icon: Option<String>,
    pub description: Option<String>,
    pub arguments: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShortcutOp {
    pub features: Vec<String>,
    pub path: PathBuf,
    pub place: Place,
    pub machine_wide: bool,
    pub synced: bool,
    pub aumid: Option<String>,
    pub kind: ShortcutKind,
    /// Hash of the file as planned (empty for a launcher that does not exist yet).
    pub sha256: String,
    pub before: ShortcutFields,
    pub after: ShortcutFields,
    /// `Add` (create), `Change` or `Unchanged`; `KeepExisting` if skipped (see `skipped`).
    pub action: Action,
    pub skipped: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShortcutPlan {
    pub browser: String,
    pub name: String,
    pub detected: bool,
    pub ops: Vec<ShortcutOp>,
    /// The icon that shortcuts will refer to.
    pub icon: Option<PreparedIcon>,
    pub requires_admin: bool,
    pub messages: Vec<Message>,
}

impl ShortcutPlan {
    /// Operations that will be carried out.
    pub fn to_write(&self) -> impl Iterator<Item = &ShortcutOp> {
        self.ops
            .iter()
            .filter(|o| o.skipped.is_none() && matches!(o.action, Action::Add | Action::Change))
    }
}

#[derive(Default)]
struct Spec {
    icon: Option<String>,
    name: Option<String>,
    per_profile: bool,
    args: Vec<String>,
    features: Vec<String>,
}

fn note(messages: &mut Vec<Message>, severity: Severity, text: String) {
    messages.push(Message { severity, text });
}

fn effective_params(
    feat_id: &str,
    params: &[Param],
    overrides: &[ParamOverride],
    messages: &mut Vec<Message>,
) -> Vec<Param> {
    let mut out = params.to_vec();
    for o in overrides.iter().filter(|o| o.feature == feat_id) {
        match out.iter_mut().find(|p| p.id == o.param) {
            Some(p) => {
                p.default =
                    serde_json::from_str(&o.value).unwrap_or_else(|_| Json::String(o.value.clone()))
            }
            None => note(
                messages,
                Severity::Warning,
                format!("{feat_id} has no parameter '{}'", o.param),
            ),
        }
    }
    out
}

fn collect_spec(
    cat: &Catalog,
    features: &[String],
    input: &ShortcutInput<'_>,
    messages: &mut Vec<Message>,
) -> Spec {
    let b = input.browser;
    let mut spec = Spec::default();
    for id in features {
        let Some(feat) = cat.feature(id) else {
            continue;
        };
        if feat.skip_for.contains(&b.id) {
            continue;
        }
        let params = effective_params(id, &feat.params, input.overrides, messages);
        for key in &b.inherits {
            let Some(content) = feat
                .apply
                .as_ref()
                .and_then(|a| a.get(key))
                .and_then(|block| block.get("shortcut"))
                .and_then(Json::as_object)
            else {
                continue;
            };
            let mut used = false;
            for (setting, value) in content {
                match setting.as_str() {
                    // `{profile}` is filled in per launcher, so the arguments are taken as they are.
                    // Several features add theirs (the launcher's `--profile-directory` and a
                    // switch such as `--no-pings`): added, never replaced.
                    "args" => {
                        for a in value.as_array().into_iter().flatten() {
                            if let Some(a) =
                                a.as_str().filter(|a| !spec.args.iter().any(|x| x == a))
                            {
                                spec.args.push(a.to_owned());
                            }
                        }
                        used = true;
                    }
                    "icon" | "name" | "per_profile" => match resolve(value, &params) {
                        Resolved::Value(v) => {
                            used = true;
                            match (setting.as_str(), v) {
                                ("icon", Json::String(s)) if !s.is_empty() => spec.icon = Some(s),
                                ("name", Json::String(s)) if !s.trim().is_empty() => {
                                    spec.name = Some(s.trim().to_owned())
                                }
                                ("per_profile", Json::Bool(true)) => spec.per_profile = true,
                                _ => {}
                            }
                        }
                        Resolved::Omit => {}
                        Resolved::Unresolved(why) => note(
                            messages,
                            Severity::Warning,
                            format!("{id}: shortcut {setting}: {why}"),
                        ),
                    },
                    other => note(
                        messages,
                        Severity::Warning,
                        format!("{id}: unknown shortcut setting '{other}'"),
                    ),
                }
            }
            if used && !spec.features.contains(id) {
                spec.features.push(id.clone());
            }
        }
    }
    spec
}

/// A value for a command line: quoted if it has spaces or other characters the shell would split.
fn quote(value: &str) -> String {
    if value.contains([' ', '(', ')', '\t']) {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        value.to_owned()
    }
}

fn file_name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned
        .trim()
        .trim_end_matches('.')
        .chars()
        .take(100)
        .collect()
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

pub fn plan_shortcuts(
    cat: &Catalog,
    features: &[String],
    input: &ShortcutInput<'_>,
) -> ShortcutPlan {
    let b = input.browser;
    let mut messages = Vec::new();
    let spec = collect_spec(cat, features, input, &mut messages);
    let mut plan = ShortcutPlan {
        browser: b.id.clone(),
        name: b.name.clone(),
        detected: input.installed.is_some(),
        ops: Vec::new(),
        icon: None,
        requires_admin: false,
        messages,
    };
    if spec.icon.is_none() && spec.name.is_none() && !spec.per_profile {
        return plan;
    }
    if input.installed.is_none() {
        note(
            &mut plan.messages,
            Severity::Warning,
            "browser not detected on this machine; no shortcuts to change".into(),
        );
        return plan;
    }

    // The icon: only a file the user gave; the built-in sets are not available yet.
    let mut new_icon: Option<String> = None;
    if let Some(wanted) = &spec.icon {
        if wanted.starts_with("builtin:") {
            note(
                &mut plan.messages,
                Severity::Warning,
                "built-in icons are not available yet; give your own .ico or .png with --param app.custom-icon.icon=FILE".into(),
            );
        } else {
            match input.icon {
                Some(Ok(icon)) => {
                    new_icon = Some(icon.dest.to_string_lossy().into_owned());
                    plan.icon = Some(icon.clone());
                    for w in &icon.warnings {
                        note(&mut plan.messages, Severity::Warning, w.clone());
                    }
                }
                Some(Err(e)) => note(
                    &mut plan.messages,
                    Severity::Warning,
                    format!("icon not used: {e}"),
                ),
                None => note(
                    &mut plan.messages,
                    Severity::Warning,
                    "no icon file was prepared".into(),
                ),
            }
        }
    }

    if input.scan.files.is_empty() {
        note(
            &mut plan.messages,
            Severity::Info,
            "no shortcut that starts this browser was found on the desktop, in the Start menu or on the taskbar".into(),
        );
    }
    if input.scan.files.iter().any(|f| f.place == Place::Taskbar) && spec.name.is_some() {
        note(
            &mut plan.messages,
            Severity::Info,
            "a shortcut pinned to the taskbar keeps its name: only its icon is changed".into(),
        );
    }

    for f in &input.scan.files {
        let before = ShortcutFields {
            icon: f.icon.as_ref().map(|(p, _)| p.clone()),
            description: f.description.clone(),
            arguments: f.arguments.clone(),
        };
        let mut after = before.clone();
        let icon_index_ok = f.icon.as_ref().is_none_or(|(_, i)| *i == 0);
        if let Some(icon) = &new_icon {
            let already = f
                .icon
                .as_ref()
                .is_some_and(|(p, i)| *i == 0 && p.eq_ignore_ascii_case(icon));
            if !already || !icon_index_ok {
                after.icon = Some(icon.clone());
            }
        }
        if let Some(name) = &spec.name {
            if f.place != Place::Taskbar {
                after.description = Some(name.clone());
            }
        }
        let changed = after != before;
        let skipped = if f.synced && !input.allow_synced && changed {
            Some("in a OneDrive folder: the icon file exists on this PC only; allow with --allow-synced-folders".to_owned())
        } else {
            None
        };
        plan.ops.push(ShortcutOp {
            features: spec.features.clone(),
            path: f.path.clone(),
            place: f.place,
            machine_wide: f.machine_wide,
            synced: f.synced,
            aumid: f.aumid.clone(),
            kind: ShortcutKind::Edit,
            sha256: f.sha256.clone(),
            before,
            after,
            action: if skipped.is_some() {
                Action::KeepExisting
            } else if changed {
                Action::Change
            } else {
                Action::Unchanged
            },
            skipped,
        });
    }

    if spec.per_profile {
        plan_launchers(cat, input, &spec, new_icon.as_deref(), &mut plan);
    }
    let admin = plan.to_write().any(|o| o.machine_wide);
    plan.requires_admin = admin;
    plan
}

fn plan_launchers(
    cat: &Catalog,
    input: &ShortcutInput<'_>,
    spec: &Spec,
    new_icon: Option<&str>,
    plan: &mut ShortcutPlan,
) {
    let b = input.browser;
    let Some(dir) = &input.scan.launcher_dir else {
        note(
            &mut plan.messages,
            Severity::Warning,
            "the Start menu folder of the user is unknown; no launchers are made".into(),
        );
        return;
    };
    // A launcher is a copy of the browser's own shortcut: the user's Start menu one if there is
    // one, else the all-users one, else a desktop one. Never a taskbar pin or a synced file.
    let rank = |f: &&detect::ShortcutFile| match (f.place, f.machine_wide) {
        (Place::StartMenu, false) => 0,
        (Place::StartMenu, true) => 1,
        _ => 2,
    };
    let Some(base) = input
        .scan
        .files
        .iter()
        .filter(|f| f.place != Place::Taskbar && !f.synced)
        .min_by_key(rank)
    else {
        note(
            &mut plan.messages,
            Severity::Warning,
            "there is no shortcut to copy, so no launchers are made".into(),
        );
        return;
    };
    let (rules, _) = SafetyRules::new(&cat.safety);
    for profile in input.profiles {
        // Chromium names a profile by its folder, Gecko by the name in profiles.ini.
        let value = if b.engine == "gecko" {
            profile.name.clone().unwrap_or_else(|| profile.dir.clone())
        } else {
            profile.dir.clone()
        };
        let tokens: Vec<String> = spec
            .args
            .iter()
            .map(|a| a.replace("{profile}", &quote(&value)))
            .collect();
        let forbidden = tokens
            .iter()
            .map(|t| t.trim_matches('"'))
            .find(|t| t.starts_with('-') && rules.switch_forbidden(t));
        if let Some(bad) = forbidden {
            note(
                &mut plan.messages,
                Severity::Warning,
                format!(
                    "the switch {bad} is forbidden by the safety rules; no launcher for {value}"
                ),
            );
            continue;
        }
        let mut args = base.arguments.clone().unwrap_or_default();
        for t in &tokens {
            if !args.is_empty() {
                args.push(' ');
            }
            args.push_str(t);
        }
        let label = match &spec.name {
            Some(n) => format!("{n} - {value}"),
            None => format!("{} - {value}", b.name),
        };
        let path = dir.join(format!("{}.lnk", file_name(&label)));
        if input.scan.files.iter().any(|f| same_path(&f.path, &path)) {
            note(
                &mut plan.messages,
                Severity::Info,
                format!("{} already exists; it is not created again", path.display()),
            );
            continue;
        }
        plan.ops.push(ShortcutOp {
            features: spec.features.clone(),
            path,
            place: Place::StartMenu,
            machine_wide: false,
            synced: false,
            aumid: base.aumid.clone(),
            kind: ShortcutKind::Create {
                base: base.path.clone(),
                base_sha256: base.sha256.clone(),
                profile: value,
            },
            sha256: String::new(),
            before: ShortcutFields::default(),
            after: ShortcutFields {
                icon: new_icon
                    .map(str::to_owned)
                    .or_else(|| base.icon.as_ref().map(|(p, _)| p.clone())),
                description: Some(label),
                arguments: Some(args),
            },
            action: Action::Add,
            skipped: None,
        });
    }
}
