//! Deep merge and comparison of policy values.

use catalog::Json;

/// A normal form for comparing a planned value with what the registry / `policies.json` holds:
/// booleans become `0` / `1` (Chromium stores them as DWORD), and strings that contain a JSON
/// object or array (dictionary policies) are parsed.
pub fn canon(v: &Json) -> Json {
    match v {
        Json::Bool(b) => Json::from(u8::from(*b)),
        Json::Number(n) => n
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 9e15)
            .map_or_else(|| v.clone(), |f| Json::from(f as i64)),
        Json::String(s) if s.trim_start().starts_with(['{', '[']) => {
            serde_json::from_str::<Json>(s).map_or_else(|_| v.clone(), |parsed| canon(&parsed))
        }
        Json::Array(a) => Json::Array(a.iter().map(canon).collect()),
        Json::Object(o) => Json::Object(o.iter().map(|(k, v)| (k.clone(), canon(v))).collect()),
        other => other.clone(),
    }
}

pub fn same(a: &Json, b: &Json) -> bool {
    canon(a) == canon(b)
}

/// Merges `add` into `base`. Objects merge key by key, arrays are unioned (order kept), scalars
/// that differ are recorded in `conflicts` (by path); `add` wins only if `add_wins`.
pub fn deep_merge(
    base: &mut Json,
    add: &Json,
    add_wins: bool,
    path: &str,
    conflicts: &mut Vec<String>,
) {
    match (&mut *base, add) {
        (Json::Object(b), Json::Object(a)) => {
            for (k, v) in a {
                let child = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                match b.get_mut(k) {
                    Some(existing) => deep_merge(existing, v, add_wins, &child, conflicts),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (Json::Array(b), Json::Array(a)) => {
            for item in a {
                if !b.iter().any(|x| same(x, item)) {
                    b.push(item.clone());
                }
            }
        }
        _ => {
            if !same(base, add) {
                conflicts.push(path.to_owned());
                if add_wins {
                    *base = add.clone();
                }
            }
        }
    }
}
