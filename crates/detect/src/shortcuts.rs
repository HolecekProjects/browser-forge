//! Finding the shortcuts (`.lnk`) of an installed browser, and preparing an icon for them.
//! Read only: files are read through [`System`], nothing is written.

use crate::browsers::InstalledBrowser;
use crate::system::{expand_env, Hive, RegValue, System};
use catalog::Browser;
use serde::Serialize;
use shortcut::{check_ico, png_to_ico, sha256_hex, Lnk};
use std::path::{Path, PathBuf};

/// Where a shortcut lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Desktop,
    StartMenu,
    /// `...\Quick Launch\User Pinned\TaskBar`: shortcuts pinned to the taskbar.
    Taskbar,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Desktop => "desktop",
            Place::StartMenu => "Start menu",
            Place::Taskbar => "taskbar pin",
        }
    }
}

/// One shortcut that starts the browser, as it is on disk now.
#[derive(Clone, Debug, Serialize)]
pub struct ShortcutFile {
    pub path: PathBuf,
    pub place: Place,
    /// In a folder shared by all users (`Public\Desktop`, `ProgramData`): changing it needs an
    /// administrator.
    pub machine_wide: bool,
    /// In a folder OneDrive synchronises: the icon file lives on this PC only.
    pub synced: bool,
    pub target: String,
    pub arguments: Option<String>,
    pub description: Option<String>,
    /// Icon location and index, `None` if the shortcut shows its target's own icon.
    pub icon: Option<(String, i32)>,
    pub aumid: Option<String>,
    /// SHA-256 of the file, so a later write can tell that it is still the one that was planned.
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ShortcutScan {
    pub files: Vec<ShortcutFile>,
    /// The `Browser Forge` folder of the user's Start menu, where launchers are created.
    pub launcher_dir: Option<PathBuf>,
}

/// Shortcut files are a kilobyte or two; anything bigger is not read.
const MAX_LNK_BYTES: usize = 64 * 1024;

fn lower(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn user_desktop(sys: &dyn System) -> Option<PathBuf> {
    let key = sys.registry_key(
        Hive::CurrentUser,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
    )?;
    match key.values.get("Desktop")? {
        RegValue::Str(s) => expand_env(sys, s),
        _ => None,
    }
}

/// Whether `path` lies in a OneDrive folder: below a folder named in `%OneDrive%`,
/// `%OneDriveConsumer%` or `%OneDriveCommercial%`, or below one whose name starts with `OneDrive`.
fn is_synced(sys: &dyn System, path: &Path) -> bool {
    let me = lower(path);
    let roots = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(|v| sys.env_var(v))
        .map(|v| lower(Path::new(&v)));
    for root in roots {
        let root = root.trim_end_matches('\\').to_owned();
        if me == root || me.starts_with(&format!("{root}\\")) {
            return true;
        }
    }
    me.split('\\').any(|c| c.starts_with("onedrive"))
}

fn same_file(a: &str, b: &Path) -> bool {
    a.replace('/', "\\").to_lowercase() == lower(b)
}

/// The shortcuts of `installed` in the usual places: the user's and the public desktop, the Start
/// menu (user and all users, one level of sub-folders named like the browser) and the taskbar
/// pins. Only a shortcut whose target is the browser's own executable counts, so the "Private
/// Browsing" launchers, uninstallers and Chrome apps (PWAs) are not found.
pub fn find_shortcuts(
    sys: &dyn System,
    def: &Browser,
    installed: &InstalledBrowser,
) -> ShortcutScan {
    let join = |env: &str, rest: &str| sys.env_var(env).map(|b| PathBuf::from(b).join(rest));
    let start_user = join("APPDATA", r"Microsoft\Windows\Start Menu\Programs");
    let start_common = join("ProgramData", r"Microsoft\Windows\Start Menu\Programs");
    // directory, place, machine-wide, look into sub-folders named like the browser
    let mut places: Vec<(PathBuf, Place, bool, bool)> = Vec::new();
    if let Some(d) = user_desktop(sys).or_else(|| join("USERPROFILE", "Desktop")) {
        places.push((d, Place::Desktop, false, false));
    }
    if let Some(p) = sys.env_var("PUBLIC") {
        places.push((
            PathBuf::from(p).join("Desktop"),
            Place::Desktop,
            true,
            false,
        ));
    }
    if let Some(d) = &start_user {
        places.push((d.clone(), Place::StartMenu, false, true));
        // Launchers made by Browser Forge.
        places.push((d.join("Browser Forge"), Place::StartMenu, false, false));
        // ... and the folder they went to before the rename (browserutil 1.0.0 and older).
        places.push((d.join("Browserutil"), Place::StartMenu, false, false));
    }
    if let Some(d) = &start_common {
        places.push((d.clone(), Place::StartMenu, true, true));
    }
    if let Some(d) = join(
        "APPDATA",
        r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar",
    ) {
        places.push((d, Place::Taskbar, false, false));
    }

    let name = def.name.to_lowercase();
    let mut files = Vec::new();
    for (dir, place, machine_wide, subfolders) in places {
        let Ok(entries) = sys.list_dir(&dir) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let path = dir.join(&entry);
            if entry.to_lowercase().ends_with(".lnk") {
                candidates.push(path);
            } else if subfolders && entry.to_lowercase().contains(&name) && sys.is_dir(&path) {
                if let Ok(inner) = sys.list_dir(&path) {
                    candidates.extend(
                        inner
                            .into_iter()
                            .filter(|n| n.to_lowercase().ends_with(".lnk"))
                            .map(|n| path.join(n)),
                    );
                }
            }
        }
        for path in candidates {
            let Ok(bytes) = sys.read_bytes(&path) else {
                continue;
            };
            if bytes.len() > MAX_LNK_BYTES {
                continue;
            }
            let Ok(lnk) = Lnk::parse(&bytes) else {
                continue;
            };
            let Some(target) = lnk.target() else {
                continue;
            };
            if !same_file(&target, &installed.exe) {
                continue;
            }
            if lnk.arguments().is_some_and(|a| a.contains("--app-id")) {
                continue;
            }
            files.push(ShortcutFile {
                synced: is_synced(sys, &path),
                machine_wide,
                place,
                target,
                arguments: lnk.arguments().map(str::to_owned),
                description: lnk.description().map(str::to_owned),
                icon: lnk.icon().map(|(p, i)| (p.to_owned(), i)),
                aumid: lnk.aumid(),
                sha256: sha256_hex(&bytes),
                path,
            });
        }
    }
    ShortcutScan {
        files,
        launcher_dir: start_user.map(|d| d.join("Browser Forge")),
    }
}

/// An icon file that was read, checked and is ready to be copied to where shortcuts will refer
/// to it.
#[derive(Clone, Debug, Serialize)]
pub struct PreparedIcon {
    pub source: PathBuf,
    /// The `.ico` bytes (a PNG is wrapped into one).
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub sha256: String,
    /// `%LOCALAPPDATA%\browser-forge\icons\<hash>.ico`: outside the browser's folders, stable.
    pub dest: PathBuf,
    pub sizes: Vec<(u32, u32)>,
    pub warnings: Vec<String>,
}

/// Reads and checks an icon given by the user (`.ico` or a square `.png`).
pub fn prepare_icon(sys: &dyn System, source: &str) -> Result<PreparedIcon, String> {
    let path = expand_env(sys, source).ok_or_else(|| format!("{source}: unknown variable"))?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext != "ico" && ext != "png" {
        return Err(format!(
            "{}: only .ico and .png files can be used as an icon",
            path.display()
        ));
    }
    let raw = sys
        .read_bytes(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let bytes = if ext == "png" {
        png_to_ico(&raw).map_err(|e| format!("{}: {e}", path.display()))?
    } else {
        raw
    };
    let info = check_ico(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let sha = sha256_hex(&bytes);
    let base = sys
        .env_var("LOCALAPPDATA")
        .ok_or("%LOCALAPPDATA% is not set")?;
    let dest = PathBuf::from(base)
        .join("browser-forge")
        .join("icons")
        .join(format!("{}.ico", &sha[..16]));
    let missing = info.missing_common_sizes();
    let warnings = if missing.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "the icon has no {} pixel image(s); Windows will scale another one",
            missing
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )]
    };
    Ok(PreparedIcon {
        source: path,
        bytes,
        sha256: sha,
        dest,
        sizes: info.sizes,
        warnings,
    })
}
