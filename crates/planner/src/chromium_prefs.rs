//! Chromium `Preferences` keys: dotted paths into the profile's JSON, and the ones that must never
//! be written from outside.
//!
//! Chromium protects a list of prefs with an HMAC (`protection.macs`, mostly kept in `Secure
//! Preferences`) and resets, or refuses to start with, a value edited from outside. The list is
//! `kTrackedPrefs` in `chrome/browser/prefs/chrome_pref_service_factory.cc` (read from the
//! Chromium sources, 2026-11); [`mac_protected`] mirrors it. Edge and Brave add tracked prefs of
//! their own, so the writer also checks the real `Secure Preferences` of the profile.

use catalog::Json;

/// Keys (and everything below them) that are tracked or that decide who owns the profile. A key is
/// refused if it equals one of these, lies below one, or is a parent of one.
const PROTECTED: &[&str] = &[
    "browser.show_home_button",
    "homepage_is_newtabpage",
    "homepage",
    "session.restore_on_startup",
    "session.startup_urls",
    "extensions",
    "google.services",
    "search_provider_overrides",
    "pinned_tabs",
    "default_search_provider_data",
    "default_search_provider",
    "prefs.preference_reset_time",
    "safebrowsing.incidents_sent",
    "media.storage_id_salt",
    "media.cdm.origin_data",
    "enterprise_signin.policy_recovery_token",
    "schedule_to_flush_to_disk",
    "profile.content_settings.exceptions.file_system_access_extended_permission",
    "profile.content_settings.exceptions.file_system_access_chooser_data",
    "profile.content_settings.exceptions.file_system_read_guard",
    "profile.content_settings.exceptions.file_system_write_guard",
    "profile.default_content_setting_values.file_system_access_extended_permission",
    "profile.default_content_setting_values.file_system_read_guard",
    "profile.default_content_setting_values.file_system_write_guard",
    // The MACs and the account of the profile themselves.
    "protection",
    "account_info",
    "signin",
    "sync",
];

fn is_prefix(shorter: &str, longer: &str) -> bool {
    longer == shorter
        || longer
            .strip_prefix(shorter)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// True if `key` (a dotted path) is protected: equal to, below, or above a protected key.
pub fn mac_protected(key: &str) -> bool {
    PROTECTED
        .iter()
        .any(|p| is_prefix(p, key) || is_prefix(key, p))
}

/// A syntactically sane dotted path: non-empty segments of ASCII letters, digits, `_` and `-`.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.split('.').all(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// The value at a dotted path, if every parent is an object.
pub fn get_path<'a>(root: &'a Json, key: &str) -> Option<&'a Json> {
    key.split('.').try_fold(root, |v, seg| v.get(seg))
}

/// Sets the value at a dotted path, creating the missing parent objects. Returns the dotted paths
/// of the parents that were created, shallow to deep (empty if all existed). `None` if a parent
/// exists but is not an object; nothing is changed then.
pub fn set_path(root: &mut Json, key: &str, value: Json) -> Option<Vec<String>> {
    if parent_blocked(root, key) || !root.is_object() {
        return None;
    }
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last()?;
    let mut created = Vec::new();
    let mut cur = root;
    let mut prefix = String::new();
    for seg in parents {
        if !prefix.is_empty() {
            prefix.push('.');
        }
        prefix.push_str(seg);
        let map = cur.as_object_mut()?;
        if !map.contains_key(*seg) {
            created.push(prefix.clone());
        }
        cur = map
            .entry((*seg).to_owned())
            .or_insert_with(|| Json::Object(Default::default()));
    }
    cur.as_object_mut()?.insert((*last).to_owned(), value);
    Some(created)
}

/// Removes the value at a dotted path, then the parents listed in `created` (deepest first) that
/// are empty again. Returns the removed value.
pub fn remove_path(root: &mut Json, key: &str, created: &[String]) -> Option<Json> {
    let (parent, last) = match key.rsplit_once('.') {
        Some((p, l)) => (Some(p), l),
        None => (None, key),
    };
    let holder = match parent {
        Some(p) => p.split('.').try_fold(&mut *root, |v, seg| v.get_mut(seg))?,
        None => &mut *root,
    };
    let removed = holder.as_object_mut()?.remove(last)?;
    let mut order: Vec<&String> = created.iter().collect();
    order.sort_by_key(|p| std::cmp::Reverse(p.matches('.').count()));
    for path in order {
        let (up, name) = match path.rsplit_once('.') {
            Some((u, n)) => (Some(u), n),
            None => (None, path.as_str()),
        };
        let holder = match up {
            Some(u) => u.split('.').try_fold(&mut *root, |v, seg| v.get_mut(seg)),
            None => Some(&mut *root),
        };
        if let Some(map) = holder.and_then(Json::as_object_mut) {
            if map
                .get(name)
                .and_then(Json::as_object)
                .is_some_and(|m| m.is_empty())
            {
                map.remove(name);
            }
        }
    }
    Some(removed)
}

/// True if some parent of `key` exists but is not an object (the key cannot be created there).
pub fn parent_blocked(root: &Json, key: &str) -> bool {
    let mut cur = root;
    let mut parts = key.split('.').peekable();
    while let Some(seg) = parts.next() {
        if parts.peek().is_none() {
            return false;
        }
        match cur.get(seg) {
            None => return false,
            Some(v @ Json::Object(_)) => cur = v,
            Some(_) => return true,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keys_are_not_protected() {
        for k in [
            "vertical_tabs.enabled",
            "edge.vertical_tabs.opened",
            "brave.tabs.vertical_tabs_enabled",
            "browser.theme.color_scheme2",
            "browser.hovercard.image_previews_enabled",
            "intl.accept_languages",
            "brave.brave_ads.sponsored.enabled",
        ] {
            assert!(!mac_protected(k), "{k}");
        }
    }

    #[test]
    fn tracked_keys_and_their_relatives_are_protected() {
        for k in [
            "homepage",
            "session.restore_on_startup",
            "session.startup_urls",
            "extensions.settings.abc",
            "extensions",
            "pinned_tabs",
            "default_search_provider_data.template_url_data",
            "protection.macs.homepage",
            "google.services.account_id",
            "browser.show_home_button",
        ] {
            assert!(mac_protected(k), "{k}");
        }
        // `session` as a whole is a parent of a protected key.
        assert!(mac_protected("session"));
        // A name that only starts with the same letters is not related.
        assert!(!mac_protected("homepage_locations"));
    }

    #[test]
    fn set_and_remove_keep_everything_else() {
        let mut v = serde_json::json!({"a": {"keep": 1}, "z": [1, 2]});
        let before = v.clone();
        let created = set_path(&mut v, "a.b.c", serde_json::json!(true)).unwrap();
        assert_eq!(created, ["a.b"]);
        assert_eq!(get_path(&v, "a.b.c"), Some(&serde_json::json!(true)));
        let removed = remove_path(&mut v, "a.b.c", &created).unwrap();
        assert_eq!(removed, serde_json::json!(true));
        assert_eq!(
            v, before,
            "created parents are pruned, the rest is untouched"
        );
        // A parent somebody filled meanwhile is not pruned.
        let created = set_path(&mut v, "n.m", serde_json::json!(1)).unwrap();
        assert_eq!(created, ["n"]);
        set_path(&mut v, "n.other", serde_json::json!(2)).unwrap();
        remove_path(&mut v, "n.m", &created).unwrap();
        assert_eq!(get_path(&v, "n.other"), Some(&serde_json::json!(2)));
        // A scalar in the way blocks the write and changes nothing.
        let mut w = serde_json::json!({"a": 5});
        assert!(set_path(&mut w, "a.b", serde_json::json!(1)).is_none());
        assert_eq!(w, serde_json::json!({"a": 5}));
        // Removing something that is not there.
        assert!(remove_path(&mut w, "q.r", &[]).is_none());
    }

    #[test]
    fn dotted_paths() {
        let v = serde_json::json!({"a": {"b": {"c": 1}}, "x": 2});
        assert_eq!(get_path(&v, "a.b.c"), Some(&serde_json::json!(1)));
        assert_eq!(get_path(&v, "a.b.d"), None);
        assert_eq!(get_path(&v, "x.y"), None);
        assert!(valid_key("a.b-c.d_1"));
        assert!(!valid_key("a..b") && !valid_key("") && !valid_key("a b"));
    }
}
