//! Small helpers that mirror Python behaviour used by `tools/catalog.py`.

use crate::model::Json;

/// `fnmatch.fnmatchcase` for the subset of syntax the catalog uses: `*` and `?`.
pub fn fnmatch(name: &str, pattern: &str) -> bool {
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut i, mut j) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while i < n.len() {
        if j < p.len() && (p[j] == '?' || p[j] == n[i]) {
            i += 1;
            j += 1;
        } else if j < p.len() && p[j] == '*' {
            star = Some(j);
            mark = i;
            j += 1;
        } else if let Some(s) = star {
            j = s + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    while j < p.len() && p[j] == '*' {
        j += 1;
    }
    j == p.len()
}

/// Python `repr()` of a string (single quotes unless the text contains `'` and no `"`).
pub fn py_str(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{}\"", s.replace('\\', "\\\\"))
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

/// Python `repr()` of a parsed YAML value, so messages read the same as the Python tool's.
pub fn py_repr(v: &Json) -> String {
    match v {
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Number(n) => n.to_string(),
        Json::String(s) => py_str(s),
        Json::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Json::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}: {}", py_str(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Python `==` for scalars: `True == 1`, `False == 0`, `1 == 1.0`.
pub fn py_eq(a: &Json, b: &Json) -> bool {
    fn num(v: &Json) -> Option<f64> {
        match v {
            Json::Bool(b) => Some(f64::from(u8::from(*b))),
            Json::Number(n) => n.as_f64(),
            _ => None,
        }
    }
    match (num(a), num(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn glob_matches_like_fnmatch() {
        assert!(fnmatch("ai.assistant", "ai.*"));
        assert!(fnmatch("ai.", "ai.*"));
        assert!(!fnmatch("promo.x", "ai.*"));
        assert!(fnmatch(
            "security.ssl.x_disable_y",
            "security.ssl.*_disable*"
        ));
        assert!(fnmatch("abc", "a?c"));
        assert!(!fnmatch("abc", "a?"));
        assert!(fnmatch(
            "--ignore-certificate-errors-spki",
            "--ignore-certificate-errors*"
        ));
        assert!(!fnmatch("--no-sandbox", "--no-sandbo"));
    }

    #[test]
    fn python_repr() {
        assert_eq!(
            py_repr(&json!({"a": [true, null, 1, "x"]})),
            "{'a': [True, None, 1, 'x']}"
        );
        assert_eq!(py_str("it's"), "\"it's\"");
    }

    #[test]
    fn python_equality() {
        assert!(py_eq(&json!(false), &json!(0)));
        assert!(py_eq(&json!(1), &json!(1.0)));
        assert!(!py_eq(&json!("0"), &json!(0)));
    }
}
