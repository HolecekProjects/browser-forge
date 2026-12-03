//! Reading an existing `user.js` (read-only parsing; nothing here writes).

use catalog::Json;
use indexmap::IndexMap;

/// The lines that enclose the block browserutil manages in a profile's `user.js`.
pub const BEGIN: &str = "// BEGIN browserutil";
pub const END: &str = "// END browserutil";

#[derive(Debug, Default, Clone)]
pub struct UserJs {
    /// `user_pref` lines outside the BrowserUtil block (the user's own).
    pub outside: IndexMap<String, Json>,
    /// `user_pref` lines inside the BrowserUtil block (ours).
    pub inside: IndexMap<String, Json>,
}

pub fn parse(text: &str) -> UserJs {
    let mut out = UserJs::default();
    let mut in_block = false;
    for line in text.lines().map(str::trim) {
        if line == BEGIN {
            in_block = true;
        } else if line == END {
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
