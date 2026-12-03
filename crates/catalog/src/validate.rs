//! Catalog validation: a port of `validate()` in `tools/catalog.py`.
//!
//! Messages and their order follow the Python tool. Differences, all of which make the Rust
//! validator stricter or more robust and never more lenient:
//!
//! * unknown YAML fields are rejected while loading (`deny_unknown_fields`), Python ignores them;
//! * an invalid regex in `forbidden_patterns` is reported instead of raising;
//! * a malformed shape (non-mapping `apply` block or mechanism) never panics.

use crate::model::{Catalog, Feature, Json, SafetyFile};
use crate::safety::SafetyRules;
use crate::util::{fnmatch, py_eq, py_repr, py_str};
use std::collections::{HashMap, HashSet};

const RISKS: [&str; 3] = ["safe", "changes-behavior", "may-break"];
const MECHANISMS: [&str; 8] = [
    "policies",
    "prefs",
    "prefs_file",
    "defaults",
    "overrides_cfg",
    "shortcut",
    "flags",
    "userchrome",
];
/// Keys allowed at block / mechanism level that are not settings.
pub(crate) const RESERVED: [&str; 1] = ["verify"];
/// Blocks shared by several browsers. A literal `null` policy ("this browser does not get it") is
/// only allowed in a browser-specific block (edge, brave, chrome, ...), never in these.
pub const SHARED_BLOCKS: [&str; 2] = ["chromium", "gecko"];
/// `prefs` blocks are written to `librewolf.overrides.cfg` on browsers with that capability, so
/// the pref safety rules apply to both.
const PREFS_TARGETS: [&str; 2] = ["prefs", "overrides_cfg"];

/// Returns every problem found; an empty list means the catalog is valid.
pub fn validate(c: &Catalog) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    let bdefs = &c.browsers.browsers;
    let inherit_keys: HashSet<&str> = bdefs
        .iter()
        .flat_map(|b| b.inherits.iter().map(String::as_str))
        .collect();
    let browser_ids: HashSet<&str> = bdefs.iter().map(|b| b.id.as_str()).collect();
    let all_ids: HashSet<&str> = c.features().filter_map(|(_, f)| f.id.as_deref()).collect();

    // Later duplicates replace the entry but keep the position of the first one (Python dict).
    let mut order: Vec<String> = Vec::new();
    let mut ids: HashMap<&str, &Feature> = HashMap::new();
    for (cat, feat) in c.features() {
        let Some(fid) = feat.id.as_deref().filter(|s| !s.is_empty()) else {
            errors.push(format!("{}: feature without id", cat.file));
            continue;
        };
        if ids.contains_key(fid) {
            errors.push(format!("duplicate feature id {fid}"));
        } else {
            order.push(fid.to_owned());
        }
        ids.insert(fid, feat);
        match feat.risk.as_deref() {
            Some(r) if RISKS.contains(&r) => {}
            other => errors.push(format!(
                "{fid}: invalid risk {}",
                other.map_or("None".into(), py_str)
            )),
        }
        if feat.title.as_deref().is_none_or(str::is_empty) {
            errors.push(format!("{fid}: missing title"));
        }
        for (key, block) in feat.apply.iter().flatten() {
            if !inherit_keys.contains(key.as_str()) {
                errors.push(format!(
                    "{fid}: apply key {} is not inherited by any browser",
                    py_str(key)
                ));
            }
            let Some(block) = block.as_object() else {
                errors.push(format!("{fid}.{key}: block must be a mapping"));
                continue;
            };
            for mech in block.keys() {
                if !MECHANISMS.contains(&mech.as_str()) && !RESERVED.contains(&mech.as_str()) {
                    errors.push(format!("{fid}.{key}: unknown mechanism {}", py_str(mech)));
                }
            }
            if SHARED_BLOCKS.contains(&key.as_str()) {
                let nulls = block
                    .get("policies")
                    .and_then(Json::as_object)
                    .into_iter()
                    .flatten();
                for (name, value) in nulls {
                    if value.is_null() && !RESERVED.contains(&name.as_str()) {
                        errors.push(format!(
                            "{fid}.{key}: null policy {name} is only allowed in a browser-specific block (it means 'this browser does not get it'), not in the shared '{key}' block"
                        ));
                    }
                }
            }
        }
        for ext in &feat.extensions {
            if !c.extensions.extensions.contains_key(ext) {
                errors.push(format!("{fid}: unknown extension {}", py_str(ext)));
            }
        }
        for sup in &feat.supersedes {
            if !all_ids.contains(sup.as_str()) {
                errors.push(format!("{fid}: supersedes unknown feature {}", py_str(sup)));
            }
        }
        for sid in &feat.skip_for {
            if !browser_ids.contains(sid.as_str()) {
                errors.push(format!("{fid}: skip_for unknown browser {}", py_str(sid)));
            }
        }
    }

    for fid in &order {
        for other in &ids[fid.as_str()].conflicts_with {
            match ids.get(other.as_str()) {
                None => errors.push(format!(
                    "{fid}: conflicts_with unknown feature {}",
                    py_str(other)
                )),
                Some(o) if !o.conflicts_with.contains(fid) => {
                    errors.push(format!("{fid}: conflict with {other} is not symmetric"));
                }
                Some(_) => {}
            }
        }
    }

    check_safety(&c.safety, &order, &ids, &mut errors);
    check_presets(c, &order, &ids, &mut errors);
    errors
}

fn check_safety(
    safety: &SafetyFile,
    order: &[String],
    ids: &HashMap<&str, &Feature>,
    errors: &mut Vec<String>,
) {
    let (rules, regex_errors) = SafetyRules::new(safety);
    errors.extend(regex_errors);
    for fid in order {
        let feat = ids[fid.as_str()];
        for block in feat.apply.iter().flat_map(|a| a.values()) {
            for (mech, content) in block.as_object().into_iter().flatten() {
                let Some(content) = content
                    .as_object()
                    .filter(|_| !RESERVED.contains(&mech.as_str()))
                else {
                    continue;
                };
                for (name, value) in content {
                    if RESERVED.contains(&name.as_str()) {
                        continue;
                    }
                    if mech == "policies" {
                        if rules.policy_forbidden(name) {
                            errors.push(format!("SAFETY {fid}: forbidden policy {name}"));
                        }
                        if rules.value_forbidden(name, value) {
                            errors.push(format!(
                                "SAFETY {fid}: forbidden value {name}={}",
                                py_display(value)
                            ));
                        }
                    }
                    if PREFS_TARGETS.contains(&mech.as_str()) && rules.pref_forbidden(name) {
                        errors.push(format!("SAFETY {fid}: forbidden pref {name}"));
                    }
                    let switches: Vec<&str> = match (mech.as_str(), name.as_str()) {
                        ("shortcut", "args") => value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Json::as_str)
                            .collect(),
                        ("flags", n) => vec![n],
                        _ => Vec::new(),
                    };
                    for sw in switches {
                        let sw = if sw.starts_with('-') {
                            sw.to_owned()
                        } else {
                            format!("--{sw}")
                        };
                        if rules.switch_forbidden(&sw) {
                            errors.push(format!("SAFETY {fid}: forbidden switch {sw}"));
                        }
                    }
                }
            }
        }
    }
}

fn check_presets(
    c: &Catalog,
    order: &[String],
    ids: &HashMap<&str, &Feature>,
    errors: &mut Vec<String>,
) {
    let presets = &c.presets;
    for (pid, pdef) in presets.presets.iter().chain(presets.addons.iter()) {
        if let Some(ext) = pdef
            .extends
            .as_deref()
            .filter(|e| !presets.presets.contains_key(*e))
        {
            errors.push(format!(
                "preset {pid}: extends unknown preset {}",
                py_str(ext)
            ));
        }
        for pattern in &pdef.include {
            if !order.iter().any(|f| fnmatch(f, pattern)) {
                errors.push(format!(
                    "preset {pid}: {} matches no feature",
                    py_str(pattern)
                ));
            }
        }
    }
    for (pid, pdef) in &presets.presets {
        if pdef.allow_may_break {
            continue;
        }
        for fid in c.expand_with(pid, order) {
            if ids[fid.as_str()].risk.as_deref() == Some("may-break") {
                errors.push(format!("preset {pid}: includes may-break feature {fid}"));
            }
        }
    }

    // Two features in one preset must not write different values to the same setting, unless one
    // of them `supersedes` the other.
    let mut combos: Vec<Vec<&str>> = presets.presets.keys().map(|p| vec![p.as_str()]).collect();
    if presets.presets.contains_key("fortress") {
        combos.extend(presets.addons.keys().map(|a| vec!["fortress", a.as_str()]));
    }
    for combo in combos {
        let mut fids: Vec<String> = Vec::new();
        for p in &combo {
            for f in c.expand_with(p, order) {
                if !fids.contains(&f) {
                    fids.push(f);
                }
            }
        }
        let mut seen: HashMap<(&str, &str, &str), (&str, &Json)> = HashMap::new();
        for fid in &fids {
            let feat = ids[fid.as_str()];
            for (key, block) in feat.apply.iter().flatten() {
                for (mech, content) in block.as_object().into_iter().flatten() {
                    let Some(content) = content
                        .as_object()
                        .filter(|_| !RESERVED.contains(&mech.as_str()))
                    else {
                        continue;
                    };
                    for (name, value) in content {
                        if RESERVED.contains(&name.as_str())
                            || value.as_str().is_some_and(|s| s.contains('{'))
                        {
                            continue;
                        }
                        let slot = (key.as_str(), mech.as_str(), name.as_str());
                        if let Some(&(other, prev)) = seen.get(&slot) {
                            if !mergeable(prev, value)
                                && !feat.supersedes.iter().any(|s| s == other)
                                && !ids[other].supersedes.contains(fid)
                            {
                                errors.push(format!(
                                    "preset {}: {other} and {fid} both set {key}.{name} ({} vs {})",
                                    combo.join("+"),
                                    py_repr(prev),
                                    py_repr(value)
                                ));
                            }
                        }
                        seen.insert(slot, (fid.as_str(), value));
                    }
                }
            }
        }
    }
    for pid in presets.presets.keys() {
        let expanded = c.expand_with(pid, order);
        for a in &expanded {
            for b in &ids[a.as_str()].conflicts_with {
                if expanded.contains(b) {
                    errors.push(format!("preset {pid}: contains conflicting {a} and {b}"));
                }
            }
        }
    }
}

/// Object policies are deep-merged by the planner and lists are unioned; scalars must match.
pub(crate) fn mergeable(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Object(x), Json::Object(y)) => x
            .iter()
            .all(|(k, v)| y.get(k).is_none_or(|w| mergeable(v, w))),
        (Json::Array(_), Json::Array(_)) => true,
        _ => py_eq(a, b),
    }
}

/// Python `str()` of a value: strings without quotes, everything else like `repr()`.
fn py_display(v: &Json) -> String {
    v.as_str().map_or_else(|| py_repr(v), str::to_owned)
}
