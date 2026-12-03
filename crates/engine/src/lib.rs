//! The part of Browser Forge that the CLI and the GUI share: turn a selection (preset, add-ons,
//! features, browsers) into a plan for the browsers on this machine. It only reads, through
//! [`detect::System`]; writing stays in `adapters`.

pub mod profile;
pub mod write;

use catalog::Catalog;
use detect::{
    detect_browsers, read_chromium_policies, read_gecko_state, read_preferences, read_user_js,
    GeckoState, InstalledBrowser, PolicyEntry, Profile, System,
};
use planner::{plan, BrowserInput, PolicyScope, Selection};

/// What to plan: the same choices as the `plan` / `apply` command line, as plain data.
#[derive(Clone, Debug, Default)]
pub struct PlanRequest {
    pub preset: String,
    /// Browser ids; empty means every detected browser.
    pub browsers: Vec<String>,
    pub addons: Vec<String>,
    pub enable: Vec<String>,
    pub disable: Vec<String>,
    /// Where Chromium policies go.
    pub scope: Scope,
    /// Plan per-profile files for every profile, not only the default one.
    pub all_profiles: bool,
    /// Only the profile with this directory name or display name.
    pub profile: Option<String>,
    /// Only this profile directory, given by path: a profile the browser does not list (a
    /// throwaway test profile started with `--user-data-dir` or `-profile`). Wins over `profile`.
    pub profile_dir: Option<std::path::PathBuf>,
    /// Feature parameters, `FEATURE.PARAM=VALUE`.
    pub params: Vec<String>,
    /// Also change shortcuts in folders that OneDrive synchronises.
    pub allow_synced_folders: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Machine,
    User,
}

struct Gathered {
    id: String,
    installed: Option<InstalledBrowser>,
    also: Vec<InstalledBrowser>,
    policies: Vec<PolicyEntry>,
    gecko: Option<GeckoState>,
    profiles: Vec<(Profile, Option<String>)>,
    /// Chromium: `User Data\Local State` and its text (chrome://flags live there).
    local_state: Option<(std::path::PathBuf, String)>,
}

/// Detects, gathers the existing state and plans. Reads only.
pub fn compute_plan(
    cat: &Catalog,
    sys: &dyn System,
    req: &PlanRequest,
) -> Result<planner::Plan, String> {
    // Parameters the user chose (`--param`) become the defaults of a copy of the catalog, so
    // policies and preferences get them, not only the shortcuts.
    let with_params = with_params(cat, &req.params)?;
    let cat = &with_params;
    let installed = detect_browsers(cat, sys);
    let ids: Vec<String> = if req.browsers.is_empty() {
        let mut seen: Vec<String> = Vec::new();
        for b in &installed {
            if !seen.contains(&b.id) {
                seen.push(b.id.clone());
            }
        }
        seen
    } else {
        for id in &req.browsers {
            if cat.browser(id).is_none() {
                let known: Vec<&str> = cat
                    .browsers
                    .browsers
                    .iter()
                    .map(|b| b.id.as_str())
                    .collect();
                return Err(format!(
                    "unknown browser '{id}' (known: {})",
                    known.join(", ")
                ));
            }
        }
        req.browsers.clone()
    };
    if ids.is_empty() {
        return Err(
            "no browsers detected; pass --browser <id> to plan for a browser that is not installed"
                .into(),
        );
    }

    let mut gathered: Vec<Gathered> = Vec::new();
    for id in ids {
        let Some(def) = cat.browser(&id) else {
            continue;
        };
        let mut found = installed.iter().filter(|b| b.id == id).cloned();
        let main = found.next();
        let also: Vec<InstalledBrowser> = found.collect();
        let policies = if def.adapter == "chromium-policy" {
            read_chromium_policies(sys, def)
        } else {
            Vec::new()
        };
        let gecko = match (&main, def.adapter.as_str()) {
            (Some(m), "gecko") => Some(read_gecko_state(sys, def, m)),
            _ => None,
        };
        let profiles = match (&main, def.adapter.as_str()) {
            (Some(m), "gecko") => chosen_profiles(m, req)
                .into_iter()
                .map(|p| {
                    let js = read_user_js(sys, &p);
                    (p, js)
                })
                .collect(),
            (Some(m), "chromium-policy") => chosen_profiles(m, req)
                .into_iter()
                .map(|p| {
                    let text = read_preferences(sys, &p);
                    (p, text)
                })
                .collect(),
            _ => Vec::new(),
        };
        let local_state = match (&main, def.adapter.as_str()) {
            (Some(m), "chromium-policy") => m.user_data.as_ref().and_then(|dir| {
                let path = dir.join("Local State");
                sys.read_to_string(&path).ok().map(|text| (path, text))
            }),
            _ => None,
        };
        gathered.push(Gathered {
            id,
            local_state,
            installed: main,
            also,
            policies,
            gecko,
            profiles,
        });
    }

    let inputs: Vec<BrowserInput<'_>> = gathered
        .iter()
        .filter_map(|g| {
            Some(BrowserInput {
                browser: cat.browser(&g.id)?,
                installed: g.installed.as_ref(),
                scope: match req.scope {
                    Scope::Machine => PolicyScope::Machine,
                    Scope::User => PolicyScope::User,
                },
                chromium_policies: &g.policies,
                gecko: g.gecko.as_ref(),
                profiles: &g.profiles,
                local_state: g
                    .local_state
                    .as_ref()
                    .map(|(p, t)| (p.as_path(), t.as_str())),
            })
        })
        .collect();
    let selection = Selection {
        preset: req.preset.clone(),
        addons: req.addons.clone(),
        enable: req.enable.clone(),
        disable: req.disable.clone(),
    };
    let mut result = plan(cat, &selection, &inputs).map_err(|e| e.to_string())?;
    for (b, g) in result.browsers.iter_mut().zip(&gathered) {
        for other in &g.also {
            b.messages.push(planner::Message {
                severity: planner::Severity::Info,
                text: format!(
                    "also installed {} at {}; machine policies apply to it too",
                    if other.scope == detect::Scope::User {
                        "per-user"
                    } else {
                        "machine-wide"
                    },
                    other.install_dir.display()
                ),
            });
        }
    }
    Ok(result)
}

/// Plans the shortcut features (icon, name, launchers) of the selected features for every
/// browser of the plan. Reads shortcuts and the icon file; writes nothing.
pub fn compute_shortcuts(
    cat: &Catalog,
    sys: &dyn System,
    req: &PlanRequest,
    plan: &planner::Plan,
) -> Result<Vec<planner::ShortcutPlan>, String> {
    let overrides = req
        .params
        .iter()
        .map(|p| planner::ParamOverride::parse(p))
        .collect::<Result<Vec<_>, _>>()?;
    for o in &overrides {
        if !plan.features.contains(&o.feature) {
            return Err(format!(
                "--param {}.{}: the feature {} is not selected; add --enable {}",
                o.feature, o.param, o.feature, o.feature
            ));
        }
    }
    let icon = overrides
        .iter()
        .rev()
        .find(|o| o.feature == "app.custom-icon" && o.param == "icon")
        .map(|o| detect::prepare_icon(sys, &o.value));
    let installed = detect_browsers(cat, sys);
    let mut out = Vec::new();
    for b in &plan.browsers {
        let Some(def) = cat.browser(&b.browser) else {
            continue;
        };
        let main = installed.iter().find(|i| i.id == b.browser);
        let scan = main
            .map(|m| detect::find_shortcuts(sys, def, m))
            .unwrap_or_default();
        let profiles = main.map(|m| chosen_profiles(m, req)).unwrap_or_default();
        let sp = planner::plan_shortcuts(
            cat,
            &plan.features,
            &planner::ShortcutInput {
                browser: def,
                installed: main,
                scan: &scan,
                icon: icon.as_ref(),
                profiles: &profiles,
                allow_synced: req.allow_synced_folders,
                overrides: &overrides,
            },
        );
        if !sp.ops.is_empty() || !sp.messages.is_empty() {
            out.push(sp);
        }
    }
    Ok(out)
}

fn chosen_profiles(browser: &InstalledBrowser, req: &PlanRequest) -> Vec<Profile> {
    if let Some(path) = &req.profile_dir {
        return vec![Profile {
            dir: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            name: None,
            path: path.clone(),
            is_default: true,
        }];
    }
    if req.all_profiles {
        return browser.profiles.clone();
    }
    if let Some(wanted) = &req.profile {
        return browser
            .profiles
            .iter()
            .filter(|p| p.dir == *wanted || p.name.as_deref() == Some(wanted))
            .cloned()
            .collect();
    }
    browser
        .profiles
        .iter()
        .filter(|p| p.is_default)
        .cloned()
        .collect()
}

/// A copy of the catalog whose parameter defaults are the values the user chose
/// (`FEATURE.PARAM=VALUE`), each checked against the parameter's type.
pub fn with_params(cat: &Catalog, params: &[String]) -> Result<Catalog, String> {
    let mut out = cat.clone();
    for text in params {
        let o = planner::ParamOverride::parse(text)?;
        let feature = out
            .categories
            .iter_mut()
            .flat_map(|c| c.features.iter_mut())
            .find(|f| f.id.as_deref() == Some(o.feature.as_str()))
            .ok_or_else(|| format!("--param {text}: unknown feature '{}'", o.feature))?;
        let param = feature
            .params
            .iter_mut()
            .find(|p| p.id == o.param)
            .ok_or_else(|| {
                format!(
                    "--param {text}: {} has no parameter '{}'",
                    o.feature, o.param
                )
            })?;
        param.default =
            param_value(param, &o.value).map_err(|why| format!("--param {text}: {why}"))?;
    }
    Ok(out)
}

/// The text of a `--param` as a value of the parameter's type.
fn param_value(param: &catalog::Param, value: &str) -> Result<catalog::Json, String> {
    use catalog::Json;
    let is_choice = |k: &str| param.choices.as_ref().is_some_and(|c| c.contains_key(k));
    let choices = || {
        param
            .choices
            .as_ref()
            .map(|c| c.keys().cloned().collect::<Vec<_>>().join(", "))
            .unwrap_or_default()
    };
    Ok(match param.kind.as_str() {
        "choice" if param.choices.is_some() => {
            if !is_choice(value) {
                return Err(format!("'{value}' is not one of: {}", choices()));
            }
            Json::String(value.to_owned())
        }
        "multi" => {
            let keys: Vec<&str> = value
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .collect();
            if let Some(bad) = keys
                .iter()
                .find(|k| param.choices.is_some() && !is_choice(k))
            {
                return Err(format!("'{bad}' is not one of: {}", choices()));
            }
            Json::Array(
                keys.into_iter()
                    .map(|k| Json::String(k.to_owned()))
                    .collect(),
            )
        }
        "number" => {
            let n: f64 = value
                .trim()
                .parse()
                .map_err(|_| format!("'{value}' is not a number"))?;
            if n.fract() == 0.0 {
                Json::from(n as i64)
            } else {
                serde_json::Number::from_f64(n)
                    .map(Json::Number)
                    .ok_or_else(|| format!("'{value}' is not a number"))?
            }
        }
        "bool" => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Json::Bool(true),
            "false" | "0" | "no" | "off" => Json::Bool(false),
            _ => return Err(format!("'{value}' is not true or false")),
        },
        "list" => {
            let v = value.trim();
            if v.starts_with('[') {
                serde_json::from_str(v).map_err(|e| format!("not a JSON list: {e}"))?
            } else {
                Json::Array(
                    v.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| Json::String(s.to_owned()))
                        .collect(),
                )
            }
        }
        _ => Json::String(value.to_owned()),
    })
}
