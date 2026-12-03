//! Reading an existing `user.js` (read-only parsing; nothing here writes).

use catalog::Json;
use indexmap::IndexMap;

/// The lines that enclose the block Browser Forge manages in a profile's `user.js`.
pub const BEGIN: &str = "// BEGIN browser-forge";
pub const END: &str = "// END browser-forge";
/// The markers written before the rename (browserutil 1.0.0 and older). They are still read, so
/// revert and check find a block written then; the next write replaces them with the new ones.
pub const LEGACY_BEGIN: &str = "// BEGIN browserutil";
pub const LEGACY_END: &str = "// END browserutil";

#[derive(Debug, Default, Clone)]
pub struct UserJs {
    /// `user_pref` lines outside the Browser Forge block (the user's own).
    pub outside: IndexMap<String, Json>,
    /// `user_pref` lines inside the Browser Forge block (ours).
    pub inside: IndexMap<String, Json>,
}

pub fn parse(text: &str) -> UserJs {
    let mut out = UserJs::default();
    let mut in_block = false;
    for line in text.lines().map(str::trim) {
        if line == BEGIN || line == LEGACY_BEGIN {
            in_block = true;
        } else if line == END || line == LEGACY_END {
            in_block = false;
        } else if let Some((name, value)) = parse_pref(line) {
            let target = if in_block {
                &mut out.inside
            } else {
                &mut out.outside
            };
            target.insert(name, value);
        }
    }
    out
}

/// `user_pref("name", value);`
pub fn parse_pref(line: &str) -> Option<(String, Json)> {
    let body = line.strip_prefix("user_pref(")?.strip_suffix(");")?;
    let rest = body.strip_prefix('"')?;
    let (name, value) = rest.split_once("\",")?;
    let value = value.trim();
    let parsed = serde_json::from_str(value).unwrap_or_else(|_| Json::String(value.to_owned()));
    Some((name.to_owned(), parsed))
}
