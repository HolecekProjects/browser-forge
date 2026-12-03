//! Drift check: does everything Browser Forge applied (and has not reverted) still look as written,
//! and has anything it reverted come back?
//!
//! Read-only: it compares each active record of the state with the machine, through the
//! [`detect::System`] view that cannot write. A browser update or reinstall can bring a value back
//! to the default, remove `policies.json` (it lives in the install directory), reset a shortcut, or
//! rewrite `Preferences`; this finds those, so a `plan` / `apply` can put them right.

use crate::current_block;
use detect::{Hive, RegValue, System};
use planner::chromium_prefs::get_path;
use shortcut::sha256_hex;
use state::{Record, State, Status, StoredValue, PREFS_RECORD_PREFIX};
use std::path::Path;

/// `Record::name` of a `user.js` block record and of a shortcut record (see `apply`).
const USER_JS_BLOCK: &str = "user.js block";
const SHORTCUT: &str = "shortcut";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drift {
    /// As written.
    Intact,
    /// Present with another value.
    Changed,
    /// The value, key or file is gone.
    Missing,
    /// Could not be read or understood, so nothing can be said.
    Unreadable,
    /// Reverted, but Browser Forge's value is there again (a browser update that kept a copy of the
    /// install directory, a restore from a backup). Not covered by `apply`'s state any more.
    CameBack,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub browser: String,
    /// Where: `HKLM\...\Name`, or a file path and the item in it.
    pub what: String,
    pub features: Vec<String>,
    pub drift: Drift,
    pub expected: String,
    pub found: String,
    /// When Browser Forge applied it.
    pub applied_at: String,
}

type Verdict = (Drift, String, String, String);

fn text_of(v: &StoredValue) -> String {
    match v {
        StoredValue::Dword(n) => n.to_string(),
        StoredValue::String(s) => format!("\"{s}\""),
        StoredValue::Json(j) => j.to_string(),
    }
}

fn short(s: &str) -> String {
    const MAX: usize = 80;
    let one_line: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > MAX {
        let cut: String = one_line.chars().take(MAX).collect();
        format!("{cut}...")
    } else {
        one_line
    }
}

fn registry(r: &Record, sys: &dyn System) -> Verdict {
    let what = format!("HKLM\\{}\\{}", r.key, r.name);
    let expected = text_of(&r.after);
    let Some(key) = sys.registry_key(Hive::LocalMachine, &r.key) else {
        return (Drift::Missing, what, expected, "the key is gone".into());
    };
    let value = key
        .values
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&r.name))
        .map(|(_, v)| v);
    match (value, &r.after) {
        (None, _) => (Drift::Missing, what, expected, "the value is gone".into()),
        (Some(RegValue::Dword(n)), StoredValue::Dword(w)) if n == w => {
            (Drift::Intact, what, expected, n.to_string())
        }
        (Some(RegValue::Str(s)), StoredValue::String(w)) if s == w => {
            (Drift::Intact, what, expected, format!("\"{s}\""))
        }
        (Some(RegValue::Dword(n)), _) => (Drift::Changed, what, expected, n.to_string()),
        (Some(RegValue::Str(s)), _) => (Drift::Changed, what, expected, format!("\"{s}\"")),
        (Some(RegValue::Other), _) => (
            Drift::Changed,
            what,
            expected,
            "a value of another type".into(),
        ),
    }
}

fn read_json(sys: &dyn System, path: &Path) -> Result<serde_json::Value, Drift> {
    let text = sys.read_to_string(path).map_err(|_| Drift::Missing)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| Drift::Unreadable)
}

fn shortcut_record(r: &Record, sys: &dyn System, after: &serde_json::Value) -> Verdict {
    let what = format!("{} (shortcut)", r.key);
    let want = after
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let expected = format!("as written, sha256 {}", &want[..want.len().min(12)]);
    match sys.read_bytes(Path::new(&r.key)) {
        Err(_) => (
            Drift::Missing,
            what,
            expected,
            "the shortcut is gone".into(),
        ),
        Ok(bytes) => {
            let sha = sha256_hex(&bytes);
            if sha == want {
                (Drift::Intact, what, expected, "as written".into())
            } else {
                (
                    Drift::Changed,
                    what,
                    expected,
                    format!("changed, sha256 {}", &sha[..sha.len().min(12)]),
                )
            }
        }
    }
}

/// `Record::name` of a `userChrome.css` block record (see the Gecko writer).
const USER_CHROME_BLOCK: &str = "userChrome.css block";

fn user_chrome_record(r: &Record, sys: &dyn System, after: &serde_json::Value) -> Verdict {
    let what = format!("{} (Browser Forge block)", r.key);
    let block = after.get("block").and_then(|v| v.as_str()).unwrap_or("");
    let expected = format!("{} line(s) between the markers", block.lines().count());
    match sys.read_to_string(Path::new(&r.key)) {
        Err(_) => (
            Drift::Missing,
            what,
            expected,
            "userChrome.css is gone".into(),
        ),
        Ok(text) => match crate::current_css_block(&text) {
            Some(b) if crate::same_block(Some(b), Some(block)) => {
                (Drift::Intact, what, expected, "as written".into())
            }
            Some(b) => (
                Drift::Changed,
                what,
                expected,
                format!("{} line(s), edited", b.lines().count()),
            ),
            None => (Drift::Missing, what, expected, "the block is gone".into()),
        },
    }
}

fn user_js_record(r: &Record, sys: &dyn System, after: &serde_json::Value) -> Verdict {
    let what = format!("{} (Browser Forge block)", r.key);
    let block = after.get("block").and_then(|v| v.as_str()).unwrap_or("");
    let expected = format!("{} line(s) between the markers", block.lines().count());
    match sys.read_to_string(Path::new(&r.key)) {
        Err(_) => (Drift::Missing, what, expected, "user.js is gone".into()),
        Ok(text) => match current_block(&text) {
            Some(b) if crate::same_block(Some(b), Some(block)) => {
                (Drift::Intact, what, expected, "as written".into())
            }
            Some(b) => (
                Drift::Changed,
                what,
                expected,
                format!("{} line(s), edited", b.lines().count()),
            ),
            None => (Drift::Missing, what, expected, "the block is gone".into()),
        },
    }
}

/// A key of `Preferences` (`key`) or a policy of `policies.json` (`policy`).
fn json_item(
    what: String,
    expected: &serde_json::Value,
    found: Result<Option<&serde_json::Value>, Drift>,
    gone: &str,
) -> Verdict {
    let expected_text = short(&expected.to_string());
    match found {
        Err(Drift::Missing) => (
            Drift::Missing,
            what,
            expected_text,
            "the file is gone".into(),
        ),
        Err(d) => (d, what, expected_text, "not valid JSON".into()),
        Ok(Some(v)) if v == expected => (Drift::Intact, what, expected_text, short(&v.to_string())),
        Ok(Some(v)) => (Drift::Changed, what, expected_text, short(&v.to_string())),
        Ok(None) => (Drift::Missing, what, expected_text, gone.into()),
    }
}

fn file_record(r: &Record, sys: &dyn System) -> Verdict {
    let path = Path::new(&r.key);
    let after = match &r.after {
        StoredValue::Json(j) => j.clone(),
        other => serde_json::Value::String(text_of(other)),
    };
    if r.name == SHORTCUT {
        return shortcut_record(r, sys, &after);
    }
    if r.name == USER_JS_BLOCK {
        return user_js_record(r, sys, &after);
    }
    if r.name == USER_CHROME_BLOCK {
        return user_chrome_record(r, sys, &after);
    }
    if let Some(key) = r.name.strip_prefix(PREFS_RECORD_PREFIX) {
        let root = read_json(sys, path);
        let found = root.as_ref().map(|v| get_path(v, key)).map_err(|d| *d);
        return json_item(
            format!("{} ({key})", r.key),
            &after,
            found,
            "the key is gone",
        );
    }
    // A policy of `policies.json`.
    let root = read_json(sys, path);
    let found = root
        .as_ref()
        .map(|v| v.get("policies").and_then(|p| p.get(&r.name)))
        .map_err(|d| *d);
    let mut verdict = json_item(
        format!("{} ({})", r.key, r.name),
        &after,
        found,
        "the policy is gone",
    );
    if verdict.0 == Drift::Missing && verdict.3 == "the file is gone" {
        verdict.3 = "policies.json is gone (an update or reinstall may have removed it)".into();
    }
    verdict
}

/// One finding per active (applied, not reverted) record, in state order; then one per reverted
/// setting whose Browser Forge value is back (see [`Drift::CameBack`]).
pub fn check(st: &State, sys: &dyn System) -> Vec<Finding> {
    let verdict = |r: &Record| {
        if r.is_file() {
            file_record(r, sys)
        } else {
            registry(r, sys)
        }
    };
    let mut findings: Vec<Finding> = st
        .records
        .iter()
        .filter(|r| r.status == Status::Applied)
        .map(|r| {
            let (drift, what, expected, found) = verdict(r);
            Finding {
                browser: r.browser.clone(),
                what,
                features: r.features.clone(),
                drift,
                expected,
                found,
                applied_at: r.time.clone(),
            }
        })
        .collect();
    // Reverted settings: only the latest record of each place, only places nothing applied
    // covers now, and not Preferences keys (the user can set the same value in the browser).
    let same_place = |a: &Record, b: &Record| {
        a.browser == b.browser
            && a.hive == b.hive
            && a.key.eq_ignore_ascii_case(&b.key)
            && a.name.eq_ignore_ascii_case(&b.name)
    };
    for (i, r) in st.records.iter().enumerate() {
        if r.status != Status::Reverted
            || r.name.starts_with(PREFS_RECORD_PREFIX)
            || r.before.as_ref() == Some(&r.after)
            || st.records[i + 1..].iter().any(|later| same_place(later, r))
            || st
                .records
                .iter()
                .any(|a| a.status == Status::Applied && same_place(a, r))
        {
            continue;
        }
        let (drift, what, _, found) = verdict(r);
        if drift == Drift::Intact {
            findings.push(Finding {
                browser: r.browser.clone(),
                what,
                features: r.features.clone(),
                drift: Drift::CameBack,
                expected: format!(
                    "the original (reverted {})",
                    r.reverted_at.as_deref().unwrap_or("earlier")
                ),
                found: format!(
                    "Browser Forge's value again: {found} (a browser update or restore may have put it back)"
                ),
                applied_at: r.time.clone(),
            });
        }
    }
    findings
}
