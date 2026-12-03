//! Finding installed browsers: known install paths, `App Paths` and `Uninstall` registry keys.
//!
//! A browser counts as installed only if its executable exists on disk, so stale `Uninstall`
//! entries never produce a result. Registry entries only add the version and the install scope.
//! The same browser can be reported twice (system-wide and per-user), e.g. Brave or Chromium
//! installed under `%LOCALAPPDATA%` next to a machine-wide copy.

use crate::profiles::{chromium_profiles, gecko_profiles};
use crate::system::{expand_env, reg_join, Hive, System};
use catalog::Catalog;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Installed for all users (Program Files, `HKLM` uninstall entry).
    Machine,
    /// Installed for the current user only (under the user profile, `HKCU` uninstall entry).
    User,
}

#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    /// Directory name (`Default`, `Profile 2`, `abcd.default-release`).
    pub dir: String,
    /// Name shown by the browser, when known.
    pub name: Option<String>,
    pub path: PathBuf,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct InstalledBrowser {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub scope: Scope,
    /// Directory that holds the executable (Chromium: `...\Application`).
    pub install_dir: PathBuf,
    pub exe: PathBuf,
    pub version: Option<String>,
    pub found_via: Vec<String>,
    /// Chromium `User Data` directory or Gecko profile root.
    pub user_data: Option<PathBuf>,
    pub profiles: Vec<Profile>,
}

struct Known {
    id: &'static str,
    exe: &'static str,
    /// `(environment variable, directory below it)`.
    dirs: &'static [(&'static str, &'static str)],
    names: &'static [&'static str],
    prefix: bool,
    /// `Some(true)` = ESR channel, `Some(false)` = the non-ESR browsers sharing its install dir.
    esr: Option<bool>,
}

const PF: &str = "ProgramFiles";
const PF86: &str = "ProgramFiles(x86)";
const LAD: &str = "LOCALAPPDATA";

macro_rules! all_roots {
    ($rel:expr) => {
        &[(PF, $rel), (PF86, $rel), (LAD, $rel)]
    };
}

const KNOWN: &[Known] = &[
    Known {
        id: "chrome",
        exe: "chrome.exe",
        dirs: all_roots!(r"Google\Chrome\Application"),
        names: &["Google Chrome"],
        prefix: false,
        esr: None,
    },
    Known {
        id: "edge",
        exe: "msedge.exe",
        dirs: &[
            (PF86, r"Microsoft\Edge\Application"),
            (PF, r"Microsoft\Edge\Application"),
            (LAD, r"Microsoft\Edge\Application"),
        ],
        names: &["Microsoft Edge"],
        prefix: false,
        esr: None,
    },
    Known {
        id: "brave",
        exe: "brave.exe",
        dirs: all_roots!(r"BraveSoftware\Brave-Browser\Application"),
        names: &["Brave"],
        prefix: false,
        esr: None,
    },
    Known {
        id: "vivaldi",
        exe: "vivaldi.exe",
        dirs: all_roots!(r"Vivaldi\Application"),
        names: &["Vivaldi"],
        prefix: false,
        esr: None,
    },
    Known {
        id: "chromium",
        exe: "chrome.exe",
        dirs: &[
            (LAD, r"Chromium\Application"),
            (PF, r"Chromium\Application"),
        ],
        names: &["Chromium"],
        prefix: false,
        esr: None,
    },
    Known {
        id: "firefox",
        exe: "firefox.exe",
        dirs: all_roots!("Mozilla Firefox"),
        names: &["Mozilla Firefox"],
        prefix: true,
        esr: Some(false),
    },
    Known {
        id: "firefox-esr",
        exe: "firefox.exe",
        dirs: all_roots!("Mozilla Firefox"),
        names: &["Mozilla Firefox"],
        prefix: true,
        esr: Some(true),
    },
    Known {
        id: "firefox-dev",
        exe: "firefox.exe",
        dirs: all_roots!("Firefox Developer Edition"),
        names: &["Firefox Developer Edition"],
        prefix: true,
        esr: None,
    },
    Known {
        id: "firefox-nightly",
        exe: "firefox.exe",
        dirs: all_roots!("Firefox Nightly"),
        names: &["Firefox Nightly"],
        prefix: true,
        esr: None,
    },
    Known {
        id: "librewolf",
        exe: "librewolf.exe",
        dirs: all_roots!("LibreWolf"),
        names: &["LibreWolf"],
        prefix: true,
        esr: None,
    },
    Known {
        id: "waterfox",
        exe: "waterfox.exe",
        dirs: all_roots!("Waterfox"),
        names: &["Waterfox"],
        prefix: true,
        esr: None,
    },
    Known {
        id: "floorp",
        exe: "floorp.exe",
        dirs: all_roots!("Ablaze Floorp"),
        names: &["Floorp"],
        prefix: true,
        esr: None,
    },
    Known {
        id: "zen",
        exe: "zen.exe",
        dirs: all_roots!("Zen Browser"),
        names: &["Zen Browser"],
        prefix: true,
        esr: None,
    },
];

struct Uninstall {
    hive: Hive,
    name: String,
    version: Option<String>,
    location: Option<String>,
}

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";

fn read_uninstall(sys: &dyn System) -> Vec<Uninstall> {
    let mut out = Vec::new();
    for (hive, root) in [
        (Hive::LocalMachine, UNINSTALL),
        (Hive::LocalMachine, UNINSTALL_32),
        (Hive::CurrentUser, UNINSTALL),
    ] {
        let Some(key) = sys.registry_key(hive, root) else {
            continue;
        };
        for sub in &key.subkeys {
            let Some(entry) = sys.registry_key(hive, &reg_join(root, sub)) else {
                continue;
            };
            let text = |n: &str| match entry.values.get(n) {
                Some(crate::system::RegValue::Str(s)) if !s.trim().is_empty() => {
                    Some(s.trim().to_owned())
                }
                _ => None,
            };
            if let Some(name) = text("DisplayName") {
                out.push(Uninstall {
                    hive,
                    name,
                    version: text("DisplayVersion"),
                    location: text("InstallLocation"),
                });
            }
        }
    }
    out
}

fn norm(p: &Path) -> String {
    p.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn is_user_path(sys: &dyn System, p: &Path) -> bool {
    let n = norm(p);
    ["USERPROFILE", LAD, "APPDATA"]
        .iter()
        .filter_map(|v| sys.env_var(v))
        .any(|root| n.starts_with(&format!("{}/", norm(Path::new(&root)))))
}

/// Detects every installed browser that the catalog knows about (Windows).
pub fn detect_browsers(cat: &Catalog, sys: &dyn System) -> Vec<InstalledBrowser> {
    let uninstall = read_uninstall(sys);
    let mut out = Vec::new();
    for known in KNOWN {
        let Some(def) = cat.browser(known.id) else {
            continue;
        };
        let entries: Vec<&Uninstall> = uninstall
            .iter()
            .filter(|u| {
                known.names.iter().any(|n| {
                    if known.prefix {
                        u.name.starts_with(n)
                    } else {
                        u.name == *n
                    }
                })
            })
            .collect();
        // ESR shares its install directory with Firefox; the registry display name tells them apart.
        let esr_in = |hive: Hive| {
            let of_hive: Vec<_> = entries.iter().filter(|u| u.hive == hive).collect();
            !of_hive.is_empty() && of_hive.iter().all(|u| u.name.contains("ESR"))
        };

        let mut dirs: Vec<(PathBuf, Vec<String>)> = Vec::new();
        let mut add = |dir: PathBuf, via: String| {
            if !sys.is_file(&dir.join(known.exe)) {
                return;
            }
            match dirs.iter_mut().find(|(d, _)| norm(d) == norm(&dir)) {
                Some((_, v)) => v.push(via),
                None => dirs.push((dir, vec![via])),
            }
        };
        for (env, rel) in known.dirs {
            if let Some(root) = sys.env_var(env) {
                add(Path::new(&root).join(rel), "known path".into());
            }
        }
        for hive in [Hive::LocalMachine, Hive::CurrentUser] {
            let key = sys.registry_key(hive, &reg_join(APP_PATHS, known.exe));
            if let Some(crate::system::RegValue::Str(exe)) =
                key.as_ref().and_then(|k| k.values.get(""))
            {
                let exe = PathBuf::from(exe.trim_matches('"'));
                let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
                // chrome.exe is shared by Chrome and Chromium: accept only a path that fits this browser.
                let fits = known
                    .dirs
                    .iter()
                    .any(|(_, rel)| norm(&dir).ends_with(&rel.replace('\\', "/").to_lowercase()));
                if fits {
                    add(dir, format!("App Paths ({})", hive.short()));
                }
            }
        }
        for u in &entries {
            if let Some(loc) = &u.location {
                for dir in [PathBuf::from(loc), Path::new(loc).join("Application")] {
                    add(dir, format!("Uninstall ({})", u.hive.short()));
                }
            }
        }

        for (dir, found_via) in dirs {
            let scope = if is_user_path(sys, &dir) {
                Scope::User
            } else {
                Scope::Machine
            };
            let hive = if scope == Scope::User {
                Hive::CurrentUser
            } else {
                Hive::LocalMachine
            };
            if known
                .esr
                .is_some_and(|want_esr| want_esr != esr_in(Hive::LocalMachine))
                && scope == Scope::Machine
            {
                continue;
            }
            let version = file_version(sys, &dir, &def.engine).or_else(|| {
                entries
                    .iter()
                    .find(|u| u.hive == hive)
                    .and_then(|u| u.version.clone())
            });
            let root_key = if def.engine == "gecko" {
                &def.profiles
            } else {
                &def.user_data
            };
            let user_data = root_key
                .get("windows")
                .and_then(|p| expand_env(sys, p))
                .filter(|p| sys.is_dir(p));
            let profiles = match (&user_data, def.engine.as_str()) {
                (Some(root), "gecko") => gecko_profiles(sys, root, known.id),
                (Some(root), _) => chromium_profiles(sys, root),
                _ => Vec::new(),
            };
            out.push(InstalledBrowser {
                id: known.id.into(),
                name: def.name.clone(),
                engine: def.engine.clone(),
                scope,
                exe: dir.join(known.exe),
                install_dir: dir,
                version,
                found_via,
                user_data,
                profiles,
            });
        }
    }
    out
}

/// Chromium: the highest `a.b.c.d` directory next to the executable. Gecko: `Version=` in
/// `application.ini`.
fn file_version(sys: &dyn System, dir: &Path, engine: &str) -> Option<String> {
    if engine == "gecko" {
        let ini = sys.read_to_string(&dir.join("application.ini")).ok()?;
        return ini.lines().find_map(|l| {
            l.trim()
                .strip_prefix("Version=")
                .map(|v| v.trim().to_owned())
        });
    }
    let parse = |n: &str| -> Option<Vec<u32>> {
        let parts: Vec<u32> = n
            .split('.')
            .map(|p| p.parse().ok())
            .collect::<Option<_>>()?;
        (parts.len() == 4).then_some(parts)
    };
    sys.list_dir(dir)
        .ok()?
        .into_iter()
        .filter_map(|n| parse(&n).map(|v| (v, n)))
        .max()
        .map(|(_, n)| n)
}
