//! The read-only view of the machine that detection works on.
//!
//! [`System`] has **no write method**: nothing in this workspace can modify the registry or any
//! file through it (a source-scanning test in the `cli` crate guards this).

use serde::Serialize;
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

impl Hive {
    pub fn short(self) -> &'static str {
        match self {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegValue {
    Dword(u32),
    Str(String),
    /// Any other registry type (multi-string, binary, 64-bit ...). Its content is not read, but it
    /// is not "nothing" either: a key holding one is not empty.
    Other,
}

/// One registry key: its values and the names of its sub-keys.
#[derive(Clone, Debug, Default)]
pub struct RegKeyData {
    pub values: BTreeMap<String, RegValue>,
    pub subkeys: Vec<String>,
}

pub trait System {
    fn env_var(&self, name: &str) -> Option<String>;
    fn is_file(&self, path: &Path) -> bool;
    fn is_dir(&self, path: &Path) -> bool;
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
    /// The bytes of a file (a shortcut, an icon).
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Names (not paths) of the entries in a directory.
    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>>;
    /// `None` if the key does not exist (or cannot be opened for reading).
    fn registry_key(&self, hive: Hive, path: &str) -> Option<RegKeyData>;
    /// Whether a process with this executable name (`waterfox.exe`, compared case-insensitively)
    /// is running. A read of the process list; nothing is started or stopped.
    fn is_process_running(&self, exe_name: &str) -> bool;
    /// Whether a process runs from this executable (full path, compared case-insensitively), so
    /// Firefox and Firefox Developer Edition, which share `firefox.exe`, are told apart. Views that
    /// know no paths fall back to the file name.
    fn is_exe_running(&self, exe: &Path) -> bool {
        exe.file_name()
            .is_some_and(|n| self.is_process_running(&n.to_string_lossy()))
    }
}

/// The real machine. The registry part only exists on Windows; elsewhere every key is absent.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostSystem;

impl System for HostSystem {
    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    }

    #[cfg(windows)]
    fn registry_key(&self, hive: Hive, path: &str) -> Option<RegKeyData> {
        use winreg::{enums::*, types::FromRegValue, RegKey};
        let root = RegKey::predef(match hive {
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
            Hive::CurrentUser => HKEY_CURRENT_USER,
        });
        // `open_subkey` requests KEY_READ only.
        let key = root.open_subkey(path).ok()?;
        let mut data = RegKeyData::default();
        for (name, value) in key.enum_values().flatten() {
            match value.vtype {
                RegType::REG_DWORD => {
                    if let Ok(v) = u32::from_reg_value(&value) {
                        data.values.insert(name, RegValue::Dword(v));
                    }
                }
                RegType::REG_SZ | RegType::REG_EXPAND_SZ => {
                    if let Ok(v) = String::from_reg_value(&value) {
                        data.values.insert(name, RegValue::Str(v));
                    }
                }
                _ => {
                    data.values.insert(name, RegValue::Other);
                }
            }
        }
        data.subkeys = key.enum_keys().flatten().collect();
        Some(data)
    }

    #[cfg(not(windows))]
    fn registry_key(&self, _hive: Hive, _path: &str) -> Option<RegKeyData> {
        None
    }

    fn is_process_running(&self, exe_name: &str) -> bool {
        use sysinfo::{ProcessesToUpdate, System as Processes};
        let mut processes = Processes::new();
        processes.refresh_processes(ProcessesToUpdate::All, false);
        let wanted = exe_name.to_lowercase();
        processes
            .processes()
            .values()
            .any(|p| p.name().to_string_lossy().to_lowercase() == wanted)
    }

    fn is_exe_running(&self, exe: &Path) -> bool {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System as Processes, UpdateKind};
        let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
            return false;
        };
        let wanted = normalize_exe_path(exe);
        let mut processes = Processes::new();
        processes.refresh_processes_specifics(
            ProcessesToUpdate::All,
            false,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        // A process of that name whose path cannot be read counts as running: better a needless
        // "close it" than a write into a browser that runs.
        processes.processes().values().any(|p| {
            p.name().to_string_lossy().to_lowercase() == name
                && p.exe().is_none_or(|e| normalize_exe_path(e) == wanted)
        })
    }
}

/// An executable path in the one form that two names of the same file share on Windows: no
/// `\\?\` or `\??\` prefix (`\\?\UNC\server` becomes `\\server`), backslashes only, no trailing
/// separator, lower case (Windows paths are not case sensitive). A path that exists is made
/// canonical first, so 8.3 short names (`TESTER~1`) and `..` resolve to the long form.
pub fn normalize_exe_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut s = resolved.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\??\")) {
        s = rest.to_owned();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

/// Whether two paths name the same executable (see [`normalize_exe_path`]).
pub fn same_exe(a: &Path, b: &Path) -> bool {
    normalize_exe_path(a) == normalize_exe_path(b)
}

/// Joins a registry-style path (`a\b`) with a child name.
pub fn reg_join(parent: &str, child: &str) -> String {
    format!("{parent}\\{child}")
}

/// Expands `%NAME%` references; `None` if one of them is not defined.
pub fn expand_env(sys: &dyn System, text: &str) -> Option<PathBuf> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        out.push_str(&sys.env_var(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(PathBuf::from(out))
}
