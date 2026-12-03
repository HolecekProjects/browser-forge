//! Parameter templates: `"{param}"`, `"{param.field}"`, `"{param * 1024}"` and
//! `"{param|filter}"`.
//!
//! Only a value that is *entirely* one template is substituted; text that merely contains braces
//! (`https://x/?q={searchTerms}`) is a literal. A value that looks like a whole template but
//! cannot be read is never written as it is: it is unresolved.
//!
//! What a parameter stands for:
//! - `choice` whose choices are plain values (`quad9: https://dns.quad9.net/dns-query`): the
//!   value of the chosen key; whose choices are objects: the key, and `{param.field}` reads a
//!   field of the chosen object;
//! - `multi` with choices: the values of the chosen keys, in order;
//! - anything else: the value itself.
//!
//! Parameters take their `default`; a value the user chose (`--param`) reaches this module as the
//! default of a copy of the catalog (see `engine`).

use catalog::{Json, Param};

#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    Value(Json),
    /// The template resolved to `null`: do not write this setting.
    Omit,
    /// The template cannot be resolved (unknown parameter, field or filter).
    Unresolved(String),
}

pub fn resolve(value: &Json, params: &[Param]) -> Resolved {
    match value {
        Json::String(s) => match template(s) {
            Some(Template::Plain(reference, filter)) => resolve_template(reference, filter, params),
            Some(Template::Arithmetic(id, op, factor)) => arithmetic(id, op, factor, params),
            Some(Template::Invalid) => {
                Resolved::Unresolved(format!("'{s}' is not a template Browser Forge can read"))
            }
            None => Resolved::Value(value.clone()),
        },
        Json::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                match resolve(item, params) {
                    Resolved::Value(v) => out.push(v),
                    Resolved::Omit => {}
                    unresolved @ Resolved::Unresolved(_) => return unresolved,
                }
            }
            Resolved::Value(Json::Array(out))
        }
        Json::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                match resolve(v, params) {
                    Resolved::Value(v) => {
                        out.insert(k.clone(), v);
                    }
                    Resolved::Omit => {}
                    unresolved @ Resolved::Unresolved(_) => return unresolved,
                }
            }
            Resolved::Value(Json::Object(out))
        }
        other => Resolved::Value(other.clone()),
    }
}

enum Template<'a> {
    /// `{a.b}` or `{a.b|filter}`.
    Plain(&'a str, Option<&'a str>),
    /// `{a * 1024}` or `{a / 2}`.
    Arithmetic(&'a str, char, f64),
    /// Looks like a whole template, but is none of the above.
    Invalid,
}

fn is_reference(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// `"{...}"` with nothing outside the braces → the template; any other text → `None`. Text with
/// quotes or a colon inside the braces is JSON, not a template.
fn template(s: &str) -> Option<Template<'_>> {
    let inner = s.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains(['{', '}', '"', ':']) {
        return None;
    }
    if let Some((reference, filter)) = inner.split_once('|') {
        return Some(if is_reference(reference) {
            Template::Plain(reference, Some(filter))
        } else {
            Template::Invalid
        });
    }
    if is_reference(inner) {
        return Some(Template::Plain(inner, None));
    }
    for op in ['*', '/'] {
        if let Some((left, right)) = inner.split_once(op) {
            let (left, right) = (left.trim(), right.trim());
            return Some(match right.parse::<f64>() {
                Ok(factor) if is_reference(left) && !left.contains('.') => {
                    Template::Arithmetic(left, op, factor)
                }
                _ => Template::Invalid,
            });
        }
    }
    Some(Template::Invalid)
}

fn number(n: f64) -> Json {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        Json::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Json::Null, Json::Number)
    }
}

fn arithmetic(id: &str, op: char, factor: f64, params: &[Param]) -> Resolved {
    let Some(param) = params.iter().find(|p| p.id == id) else {
        return Resolved::Unresolved(format!("unknown parameter '{id}'"));
    };
    let Some(n) = param.default.as_f64() else {
        return Resolved::Unresolved(format!("'{id}' is not a number"));
    };
    match op {
        '*' => Resolved::Value(number(n * factor)),
        _ if factor != 0.0 => Resolved::Value(number(n / factor)),
        _ => Resolved::Unresolved(format!("'{id}' is divided by zero")),
    }
}

fn resolve_template(reference: &str, filter: Option<&str>, params: &[Param]) -> Resolved {
    let (id, field) = match reference.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (reference, None),
    };
    let Some(param) = params.iter().find(|p| p.id == id) else {
        return Resolved::Unresolved(format!("unknown parameter '{id}'"));
    };
    // The chosen choice (for a field) and what `{param}` alone stands for.
    let (chosen, value) = match (param.kind.as_str(), &param.choices, &param.default) {
        ("choice", Some(choices), Json::String(key)) => match choices.get(key) {
            Some(c @ Json::Object(_)) => (Some(c), Json::String(key.clone())),
            Some(c) => (Some(c), c.clone()),
            None => return Resolved::Unresolved(format!("'{key}' is not a choice of '{id}'")),
        },
        ("multi", Some(choices), Json::Array(keys)) => {
            let mut values = Vec::new();
            for key in keys {
                match key.as_str().and_then(|k| choices.get(k)) {
                    Some(v) => values.push(v.clone()),
                    None => {
                        return Resolved::Unresolved(format!("{key} is not a choice of '{id}'"))
                    }
                }
            }
            (None, Json::Array(values))
        }
        (_, _, default) => (None, default.clone()),
    };
    let value = match field {
        None => value,
        Some(f) => {
            let source = chosen.unwrap_or(&param.default);
            match source.get(f) {
                Some(v) => v.clone(),
                None => return Resolved::Unresolved(format!("'{id}' has no field '{f}'")),
            }
        }
    };
    if value.is_null() {
        return Resolved::Omit;
    }
    // A choice may itself be a template (`custom: "{custom_url}"`), or hold templates (an object
    // such as a Firefox search engine with `"{custom_name}"`).
    let value = match &value {
        Json::String(s) if template(s).is_some() => match resolve(&value, params) {
            Resolved::Value(v) => v,
            other => return other,
        },
        Json::Object(_) | Json::Array(_) => match resolve(&value, params) {
            Resolved::Value(v) => v,
            other => return other,
        },
        _ => value,
    };
    match filter {
        None => Resolved::Value(value),
        Some(f) => apply_filter(&value, f),
    }
}

fn text(v: Option<&Json>) -> String {
    v.and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn apply_filter(value: &Json, filter: &str) -> Resolved {
    if let Some(sep) = filter
        .strip_prefix("join(")
        .and_then(|r| r.strip_suffix(')'))
        .map(|a| a.trim_matches(|c| c == '\'' || c == '"'))
    {
        return match value {
            Json::Array(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned))
                    .collect();
                Resolved::Value(Json::String(parts.join(sep)))
            }
            _ => Resolved::Unresolved(format!("'{filter}' needs a list")),
        };
    }
    // `string`: a number as text, as Gecko string prefs want it (`1.25`, `1.0`).
    if filter == "string" {
        return match value {
            Json::Number(n) => {
                let f = n.as_f64().unwrap_or_default();
                let text = if n.is_f64() && f.fract() == 0.0 {
                    format!("{f:.1}")
                } else {
                    n.to_string()
                };
                Resolved::Value(Json::String(text))
            }
            Json::String(_) => Resolved::Value(value.clone()),
            _ => Resolved::Unresolved(format!("'{filter}' needs a number or text")),
        };
    }
    let Json::Array(items) = value else {
        return Resolved::Unresolved(format!("'{filter}' needs a list"));
    };
    match filter {
        // Chromium `SiteSearchSettings`: name, shortcut, url; shortcuts that start with `@` are
        // the featured ones (shown first in the address bar).
        "chromium_site_search" => Resolved::Value(Json::Array(
            items
                .iter()
                .map(|i| {
                    let keyword = text(i.get("keyword"));
                    serde_json::json!({
                        "featured": keyword.starts_with('@'),
                        "name": text(i.get("name")),
                        "shortcut": keyword,
                        "url": text(i.get("url")),
                    })
                })
                .collect(),
        )),
        // Firefox `SearchEngines.Add`: Name, URLTemplate, Alias.
        "firefox_engines" => Resolved::Value(Json::Array(
            items
                .iter()
                .map(|i| {
                    serde_json::json!({
                        "Name": text(i.get("name")),
                        "URLTemplate": text(i.get("url")),
                        "Method": "GET",
                        "Alias": text(i.get("keyword")),
                    })
                })
                .collect(),
        )),
        _ => Resolved::Unresolved(format!("unsupported filter '{filter}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn param(v: Json) -> Param {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_choice_of_plain_values_gives_the_value_not_the_key() {
        let p = [param(
            json!({"id": "provider", "type": "choice", "default": "quad9",
            "choices": {"quad9": "https://dns.quad9.net/dns-query", "custom": "{custom_url}"}}),
        )];
        assert_eq!(
            resolve(&json!("{provider}"), &p),
            Resolved::Value(json!("https://dns.quad9.net/dns-query"))
        );
        let p = [param(
            json!({"id": "level", "type": "choice", "default": "balanced",
            "choices": {"balanced": 1, "strict": 2}}),
        )];
        assert_eq!(resolve(&json!("{level}"), &p), Resolved::Value(json!(1)));
    }

    #[test]
    fn a_choice_of_objects_gives_the_key_and_its_fields() {
        let p = [param(
            json!({"id": "mode", "type": "choice", "default": "always",
            "choices": {"always": {"chromium": true}}}),
        )];
        assert_eq!(
            resolve(&json!("{mode}"), &p),
            Resolved::Value(json!("always"))
        );
        assert_eq!(
            resolve(&json!("{mode.chromium}"), &p),
            Resolved::Value(json!(true))
        );
    }

    #[test]
    fn a_choice_that_is_itself_a_template_needs_its_parameter() {
        let p = [param(
            json!({"id": "provider", "type": "choice", "default": "custom",
            "choices": {"custom": "{custom_url}"}}),
        )];
        assert!(matches!(
            resolve(&json!("{provider}"), &p),
            Resolved::Unresolved(_)
        ));
    }

    #[test]
    fn arithmetic_is_computed_and_never_written_as_text() {
        let p = [param(
            json!({"id": "megabytes", "type": "number", "default": 512}),
        )];
        assert_eq!(
            resolve(&json!("{megabytes * 1048576}"), &p),
            Resolved::Value(json!(536870912))
        );
        assert_eq!(
            resolve(&json!("{megabytes * 1024}"), &p),
            Resolved::Value(json!(524288))
        );
        assert!(matches!(
            resolve(&json!("{megabytes ^ 2}"), &p),
            Resolved::Unresolved(_)
        ));
        // Text around braces stays literal, and so does JSON.
        assert_eq!(
            resolve(&json!("https://x/?q={searchTerms}"), &p),
            Resolved::Value(json!("https://x/?q={searchTerms}"))
        );
        assert_eq!(
            resolve(&json!("{\"a\":1}"), &p),
            Resolved::Value(json!("{\"a\":1}"))
        );
    }

    #[test]
    fn string_filter_writes_numbers_as_text() {
        let p = [param(
            json!({"id": "scale", "type": "number", "default": 1.0}),
        )];
        assert_eq!(
            resolve(&json!("{scale|string}"), &p),
            Resolved::Value(json!("1.0"))
        );
        let p = [param(
            json!({"id": "scale", "type": "number", "default": 1.25}),
        )];
        assert_eq!(
            resolve(&json!("{scale|string}"), &p),
            Resolved::Value(json!("1.25"))
        );
    }

    #[test]
    fn multi_gives_the_values_of_the_chosen_keys() {
        let p = [param(
            json!({"id": "s", "type": "multi", "default": ["b", "a"],
            "choices": {"a": "A;", "b": "B;"}}),
        )];
        assert_eq!(
            resolve(&json!("{s}"), &p),
            Resolved::Value(json!(["B;", "A;"]))
        );
    }

    #[test]
    fn site_search_filters_build_the_browser_formats() {
        let p = [param(
            json!({"id": "shortcuts", "type": "list", "default": [
            {"keyword": "@yt", "name": "YouTube", "url": "https://y/?q={searchTerms}"}]}),
        )];
        assert_eq!(
            resolve(&json!("{shortcuts|chromium_site_search}"), &p),
            Resolved::Value(
                json!([{"featured": true, "name": "YouTube", "shortcut": "@yt",
                "url": "https://y/?q={searchTerms}"}])
            )
        );
        assert_eq!(
            resolve(&json!("{shortcuts|firefox_engines}"), &p),
            Resolved::Value(
                json!([{"Name": "YouTube", "URLTemplate": "https://y/?q={searchTerms}",
                "Method": "GET", "Alias": "@yt"}])
            )
        );
    }
}
