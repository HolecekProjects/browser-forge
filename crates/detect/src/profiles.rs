//! Browser profiles: Chromium `Local State` and Gecko `profiles.ini`.

use crate::browsers::Profile;
use crate::system::System;
use std::path::Path;

/// Chromium profiles under a `User Data` directory.
///
/// `Local State` → `profile.info_cache` is the authority for display names; directories named
/// `Default` / `Profile N` that hold a `Preferences` file are added even if the cache misses them.
/// Cache entries whose directory no longer exists are dropped.
pub fn chromium_profiles(sys: &dyn System, user_data: &Path) -> Vec<Profile> {
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let mut last_used: Option<String> = None;
    if let Ok(text) = sys.read_to_string(&user_data.join("Local State")) {
        if let Ok(state) = serde_json::from_str::<serde_json::Value>(&text) {
            let profile = &state["profile"];
            last_used = profile["last_used"].as_str().map(str::to_owned);
            if let Some(cache) = profile["info_cache"].as_object() {
                for (dir, info) in cache {
                    found.push((dir.clone(), info["name"].as_str().map(str::to_owned)));
                }
            }
        }
    }
    if let Ok(names) = sys.list_dir(user_data) {
        for name in names {
            let looks_like_profile = name == "Default" || name.starts_with("Profile ");
            let known = found.iter().any(|(d, _)| d.eq_ignore_ascii_case(&name));
            if looks_like_profile
                && !known
                && sys.is_file(&user_data.join(&name).join("Preferences"))
            {
                found.push((name, None));
            }
        }
    }
    found.retain(|(dir, _)| sys.is_dir(&user_data.join(dir)));
    found.sort_by_key(|(dir, _)| profile_order(dir));
    let default_dir = last_used.unwrap_or_else(|| "Default".to_owned());
    found
        .into_iter()
        .map(|(dir, name)| Profile {
            is_default: dir.eq_ignore_ascii_case(&default_dir),
            path: user_data.join(&dir),
            dir,
            name,
        })
        .collect()
}

/// `Default` first, then `Profile 1`, `Profile 2`, … numerically, then anything else.
fn profile_order(dir: &str) -> (u8, u32, String) {
    if dir == "Default" {
        return (0, 0, String::new());
    }
    match dir
        .strip_prefix("Profile ")
        .and_then(|n| n.parse::<u32>().ok())
    {
        Some(n) => (1, n, String::new()),
        None => (2, 0, dir.to_owned()),
    }
}

/// Gecko profiles listed in `<root>/profiles.ini`.
///
/// Firefox channels share the profile root and are told apart by their conventional default
/// profile name; the order of rules is described in the function body.
pub fn gecko_profiles(sys: &dyn System, root: &Path, browser_id: &str) -> Vec<Profile> {
    let Ok(text) = sys.read_to_string(&root.join("profiles.ini")) else {
        return Vec::new();
    };
    let sections = parse_ini(&text);
    // Modern Firefox stores the default profile per installation in `[Install<hash>] Default=`.
    // The hash is derived from the install path and cannot be recomputed here, and all channels
    // share one profiles.ini, so the channels are told apart by their conventional profile name.
    let preferred = match browser_id {
        "firefox" => Some("default-release"),
        "firefox-dev" => Some("dev-edition-default"),
        "firefox-nightly" => Some("default-nightly"),
        "firefox-esr" => Some("default-esr"),
        _ => None,
    };
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let install_defaults: Vec<String> = sections
        .iter()
        .filter(|(name, _)| name.starts_with("Install"))
        .filter_map(|(_, keys)| {
            keys.iter()
                .find(|(k, _)| k == "Default")
                .map(|(_, v)| norm(v))
        })
        .collect();

    // (profile, legacy `Default=1` flag, normalised `Path=` value)
    let mut profiles: Vec<(Profile, bool, String)> = Vec::new();
    for (section, keys) in &sections {
        if !section.starts_with("Profile") {
            continue;
        }
        let get = |k: &str| {
            keys.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        let Some(path) = get("Path") else { continue };
        let full = if get("IsRelative") == Some("0") {
            Path::new(path).to_path_buf()
        } else {
            root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR))
        };
        if !sys.is_dir(&full) {
            continue;
        }
        profiles.push((
            Profile {
                dir: full
                    .file_name()
                    .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned()),
                name: get("Name").map(str::to_owned),
                path: full,
                is_default: false,
            },
            get("Default") == Some("1"),
            norm(path),
        ));
    }
    // 1. the channel's conventional profile name, 2. the only `[Install…]` default (a fork with
    // its own profiles.ini), 3. the legacy `Default=1` flag.
    let chosen = preferred
        .and_then(|want| {
            profiles
                .iter()
                .position(|(p, _, _)| p.name.as_deref() == Some(want))
        })
        .or_else(|| {
            // Firefox channels share this file, so a lone Install section may belong to another
            // channel; it is only trustworthy for forks that have a profiles.ini of their own.
            let [only] = install_defaults.as_slice() else {
                return None;
            };
            if browser_id.starts_with("firefox") {
                return None;
            }
            profiles.iter().position(|(_, _, raw)| raw == only)
        })
        .or_else(|| profiles.iter().position(|(_, flagged, _)| *flagged));
    profiles
        .into_iter()
        .enumerate()
        .map(|(i, (mut p, _, _))| {
            p.is_default = Some(i) == chosen;
            p
        })
        .collect()
}

/// Minimal INI parser: `[Section]` headers and `key=value` lines; `;` and `#` start comments.
pub fn parse_ini(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push((name.to_owned(), Vec::new()));
        } else if let (Some((k, v)), Some(last)) = (line.split_once('='), sections.last_mut()) {
            last.1.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    sections
}
