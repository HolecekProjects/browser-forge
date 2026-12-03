//! `gecko` adapter: a plan as `policies.json` and `user.js` text. Pure string building; the
//! caller decides what (if anything) to do with the text.

use catalog::Json;
use planner::userjs::{BEGIN, END, LEGACY_BEGIN, LEGACY_END};
use planner::{Action, BrowserPlan, PrefOp};

/// The `policies.json` content after merging the plan into `existing` (other keys, other
/// top-level entries and key order are preserved). `Err` if `existing` is not valid JSON.
pub fn render_policies_json(existing: Option<&str>, plan: &BrowserPlan) -> Result<String, String> {
    let mut root: Json = match existing {
        Some(text) => serde_json::from_str(text)
            .map_err(|e| format!("existing policies.json is not valid JSON: {e}"))?,
        None => Json::Object(serde_json::Map::new()),
    };
    let Some(root_map) = root.as_object_mut() else {
        return Err("existing policies.json is not a JSON object".into());
    };
    let policies = root_map
        .entry("policies")
        .or_insert_with(|| Json::Object(serde_json::Map::new()));
    let Some(policies) = policies.as_object_mut() else {
        return Err("\"policies\" in policies.json is not an object".into());
    };
    for op in plan
        .policies
        .iter()
        .filter(|o| matches!(o.action, Action::Add | Action::Change))
    {
        policies.insert(op.name.clone(), op.result.clone());
    }
    let mut text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// JavaScript literal for a pref value (a JSON string is a valid JS string).
fn js_literal(v: &Json) -> String {
    v.to_string()
}

/// The Browser Forge block (markers included, every line ended by `nl`) for the managed prefs, or
/// `None` if there are none.
pub fn render_user_js_block_with(ops: &[PrefOp], nl: &str) -> Option<String> {
    let lines: Vec<String> = ops
        .iter()
        .filter(|o| o.managed)
        .map(|o| {
            format!(
                "user_pref({}, {});",
                Json::String(o.name.clone()),
                js_literal(&o.desired)
            )
        })
        .collect();
    (!lines.is_empty()).then(|| {
        let mut block = String::new();
        for line in std::iter::once(BEGIN.to_owned())
            .chain(lines)
            .chain(std::iter::once(END.to_owned()))
        {
            block.push_str(&line);
            block.push_str(nl);
        }
        block
    })
}

/// The Browser Forge block with `\n` line ends.
pub fn render_user_js_block(ops: &[PrefOp]) -> Option<String> {
    render_user_js_block_with(ops, "\n")
}

/// The line ending a file uses: `\r\n` if it has any, else `\n`.
pub fn newline_of(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Byte range of the block in `text`: from the start of the BEGIN line to the end of the END line,
/// including that line's terminator. `None` if there is no complete block.
/// A block with the markers from before the rename counts too (see [`LEGACY_BEGIN`]).
pub fn block_range(text: &str) -> Option<(usize, usize)> {
    block_range_in(text, BEGIN, END).or_else(|| block_range_in(text, LEGACY_BEGIN, LEGACY_END))
}

/// The markers of the Browser Forge block in a profile's `chrome\userChrome.css`. CSS comments:
/// a `//` line would be read as part of the next rule's selector and drop that rule.
pub const CSS_BEGIN: &str = "/* BEGIN browser-forge */";
pub const CSS_END: &str = "/* END browser-forge */";
/// The `userChrome.css` markers from before the rename (browserutil 1.0.0 and older).
pub const LEGACY_CSS_BEGIN: &str = "/* BEGIN browserutil */";
pub const LEGACY_CSS_END: &str = "/* END browserutil */";

/// The `userChrome.css` block range, new markers first, then the old ones.
fn css_block_range(text: &str) -> Option<(usize, usize)> {
    block_range_in(text, CSS_BEGIN, CSS_END)
        .or_else(|| block_range_in(text, LEGACY_CSS_BEGIN, LEGACY_CSS_END))
}

/// The block with the markers from before the rename turned into the current ones, so a block
/// written by browserutil and the same block written now compare equal.
pub fn with_current_markers(block: &str) -> String {
    let mut out = String::with_capacity(block.len() + 8);
    for line in block.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let eol = &line[bare.len()..];
        let mapped = match bare {
            LEGACY_BEGIN => BEGIN,
            LEGACY_END => END,
            LEGACY_CSS_BEGIN => CSS_BEGIN,
            LEGACY_CSS_END => CSS_END,
            other => other,
        };
        out.push_str(mapped);
        out.push_str(eol);
    }
    out
}

/// Whether two blocks (either may be missing) are the same, whatever markers each carries.
pub fn same_block(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b || with_current_markers(a) == with_current_markers(b),
        (None, None) => true,
        _ => false,
    }
}

/// [`block_range`] with other markers (the `userChrome.css` block).
pub fn block_range_in(text: &str, begin: &str, end_marker: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let end = pos + line.len();
        let bare = line.trim_end_matches(['\r', '\n']);
        if start.is_none() && bare == begin {
            start = Some(pos);
        } else if let (Some(s), true) = (start, bare == end_marker) {
            return Some((s, end));
        }
        pos = end;
    }
    None
}

/// The block as it stands in `text`.
pub fn current_block(text: &str) -> Option<&str> {
    block_range(text).map(|(a, b)| &text[a..b])
}

/// The `userChrome.css` block of `text`, if there is a complete one.
pub fn current_css_block(text: &str) -> Option<&str> {
    css_block_range(text).map(|(a, b)| &text[a..b])
}

/// [`put_block`] for the `userChrome.css` block.
pub fn put_css_block(text: &str, block: &str) -> (String, String) {
    put_block_in(text, block, css_block_range(text))
}

/// [`remove_block`] for the `userChrome.css` block.
pub fn remove_css_block(text: &str, separator: &str) -> String {
    remove_block_in(text, separator, css_block_range(text))
}

/// The Browser Forge block of `userChrome.css`: the chosen snippets, one per line, between the
/// markers. `None` without snippets.
pub fn render_css_block(snippets: &[String], nl: &str) -> Option<String> {
    let lines: Vec<&str> = snippets
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    (!lines.is_empty()).then(|| {
        let mut block = String::new();
        for line in std::iter::once(CSS_BEGIN)
            .chain(lines)
            .chain(std::iter::once(CSS_END))
        {
            block.push_str(line);
            block.push_str(nl);
        }
        block
    })
}

/// `text` with the block replaced by `block`, or, if there is none, with `block` appended (a
/// line terminator is added first if the file does not end with one). Returns the new text and the
/// separator that was added, so that [`remove_block`] can take it out again byte for byte.
pub fn put_block(text: &str, block: &str) -> (String, String) {
    put_block_in(text, block, block_range(text))
}

fn put_block_in(text: &str, block: &str, range: Option<(usize, usize)>) -> (String, String) {
    match range {
        Some((a, b)) => (
            format!("{}{block}{}", &text[..a], &text[b..]),
            String::new(),
        ),
        None => {
            let separator = if text.is_empty() || text.ends_with('\n') {
                String::new()
            } else {
                newline_of(text).to_owned()
            };
            (format!("{text}{separator}{block}"), separator)
        }
    }
}

/// `text` without the block (and without the `separator` that [`put_block`] added in front of it).
pub fn remove_block(text: &str, separator: &str) -> String {
    remove_block_in(text, separator, block_range(text))
}

fn remove_block_in(text: &str, separator: &str, range: Option<(usize, usize)>) -> String {
    let Some((a, b)) = range else {
        return text.to_owned();
    };
    let before = &text[..a];
    let before = if !separator.is_empty() && before.ends_with(separator) && b == text.len() {
        &before[..before.len() - separator.len()]
    } else {
        before
    };
    format!("{before}{}", &text[b..])
}

/// `user.js` after replacing (or appending) the Browser Forge block; everything outside the block is
/// kept byte for byte. With no managed prefs the existing text is returned unchanged.
pub fn render_user_js(existing: Option<&str>, ops: &[PrefOp]) -> String {
    let existing = existing.unwrap_or_default();
    match render_user_js_block_with(ops, newline_of(existing)) {
        Some(block) => put_block(existing, &block).0,
        None => existing.to_owned(),
    }
}

/// The line `user_pref("<name>", <value>);` of a `prefs.js`-style text: its byte range (with the
/// line terminator) and its value. The last one wins, as in the browser.
pub fn find_pref_line(text: &str, name: &str) -> Option<(usize, usize, Json)> {
    let mut found = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let end = pos + line.len();
        if let Some((n, value)) = planner::userjs::parse_pref(line.trim()) {
            if n == name {
                found = Some((pos, end, value));
            }
        }
        pos = end;
    }
    found
}

/// The value of a pref in a `prefs.js`-style text.
pub fn pref_value(text: &str, name: &str) -> Option<Json> {
    find_pref_line(text, name).map(|(_, _, v)| v)
}

/// `text` with the pref's line given the value `value` (formatted the way the browser writes it);
/// the line keeps its position and its line ending. `None` if the pref has no line.
pub fn replace_pref(text: &str, name: &str, value: &Json) -> Option<String> {
    let (a, b, _) = find_pref_line(text, name)?;
    let line = &text[a..b];
    let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
    Some(format!(
        "{}user_pref({}, {value});{ending}{}",
        &text[..a],
        Json::String(name.to_owned()),
        &text[b..]
    ))
}

/// `text` with a new line for a pref that has none, put where the browser keeps it (prefs.js is
/// sorted by name) and with the file's line ending. `None` if the pref already has a line.
pub fn insert_pref(text: &str, name: &str, value: &Json) -> Option<String> {
    if find_pref_line(text, name).is_some() {
        return None;
    }
    let nl = newline_of(text);
    let line = format!("user_pref({}, {value});{nl}", Json::String(name.to_owned()));
    let mut pos = 0;
    let mut at = None;
    for l in text.split_inclusive('\n') {
        if planner::userjs::parse_pref(l.trim()).is_some_and(|(n, _)| n.as_str() > name) {
            at = Some(pos);
            break;
        }
        pos += l.len();
    }
    let mut out = text.to_owned();
    match at {
        Some(at) => out.insert_str(at, &line),
        None => {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str(&line);
        }
    }
    Some(out)
}

/// `text` without the pref's line (and its line ending). `None` if the pref has no line.
pub fn remove_pref(text: &str, name: &str) -> Option<String> {
    let (a, b, _) = find_pref_line(text, name)?;
    Some(format!("{}{}", &text[..a], &text[b..]))
}
