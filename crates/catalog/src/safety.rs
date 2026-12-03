//! The hard safety rules of `catalog/safety.yaml` as a reusable checker.
//!
//! Used by [`crate::validate`] (CI gate on the catalog) and by the planner as a second line of
//! defence, so both always apply exactly the same rules.

use crate::model::{ForbiddenPolicy, Json, SafetyFile};
use crate::util::{fnmatch, py_eq, py_str};
use regex::Regex;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct SafetyRules {
    names: HashSet<String>,
    values: HashMap<String, Vec<Json>>,
    patterns: Vec<Regex>,
    prefs: Vec<String>,
    switches: Vec<String>,
}

impl SafetyRules {
    /// Compiles the rules. Invalid regexes are returned as messages and skipped.
    pub fn new(safety: &SafetyFile) -> (Self, Vec<String>) {
        let mut rules = Self {
            names: HashSet::new(),
            values: HashMap::new(),
            patterns: Vec::new(),
            prefs: safety.forbidden_prefs.clone(),
            switches: safety.forbidden_switches.clone(),
        };
        for item in &safety.forbidden_policies {
            match item {
                ForbiddenPolicy::Name(n) => {
                    rules.names.insert(n.clone());
                }
                ForbiddenPolicy::Values(map) => {
                    rules
                        .values
                        .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
                }
            }
        }
        let mut errors = Vec::new();
        for p in &safety.forbidden_patterns {
            match Regex::new(&format!("^(?:{p})$")) {
                Ok(r) => rules.patterns.push(r),
                Err(e) => errors.push(format!(
                    "safety: invalid forbidden_patterns regex {}: {e}",
                    py_str(p)
                )),
            }
        }
        (rules, errors)
    }

    /// The policy name is forbidden whatever its value.
    pub fn policy_forbidden(&self, name: &str) -> bool {
        self.names.contains(name) || self.patterns.iter().any(|p| p.is_match(name))
    }

    /// The policy is forbidden only with this value (e.g. `SafeBrowsingProtectionLevel = 0`).
    pub fn value_forbidden(&self, name: &str, value: &Json) -> bool {
        self.values
            .get(name)
            .is_some_and(|vals| vals.iter().any(|v| py_eq(v, value)))
    }

    pub fn pref_forbidden(&self, name: &str) -> bool {
        self.prefs.iter().any(|g| fnmatch(name, g))
    }

    /// `switch` may be written with or without the leading `--`.
    pub fn switch_forbidden(&self, switch: &str) -> bool {
        let sw = if switch.starts_with('-') {
            switch.to_owned()
        } else {
            format!("--{switch}")
        };
        self.switches.iter().any(|g| fnmatch(&sw, g))
    }
}
