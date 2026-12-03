//! An in-memory [`System`] for tests (also used by the planner and CLI tests).

use crate::system::{Hive, RegKeyData, RegValue, System};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};

fn norm(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn parent_and_name(p: &str) -> Option<(String, String)> {
    let p = p.replace('\\', "/");
    let p = p.trim_end_matches('/');
    p.rsplit_once('/')
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
}

#[derive(Debug, Default, Clone)]
pub struct FakeSystem {
    env: BTreeMap<String, String>,
    files: BTreeMap<String, String>,
    /// Files with binary content (shortcuts, icons).
    blobs: BTreeMap<String, Vec<u8>>,
    dirs: BTreeMap<String, String>,
    registry: BTreeMap<(Hive, String), RegKeyData>,
    running: BTreeSet<String>,
}

impl FakeSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// A typical Windows 11 environment for a user called `tester`.
    pub fn windows() -> Self {
        Self::new()
            .env("ProgramFiles", r"C:\Program Files")
            .env("ProgramFiles(x86)", r"C:\Program Files (x86)")
            .env("LOCALAPPDATA", r"C:\Users\tester\AppData\Local")
            .env("APPDATA", r"C:\Users\tester\AppData\Roaming")
            .env("USERPROFILE", r"C:\Users\tester")
    }

    pub fn env(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.to_lowercase(), value.to_owned());
        self
    }

    pub fn dir(mut self, path: &str) -> Self {
        self.add_dir(path);
        self
    }

    /// A file with binary content.
    pub fn file_bytes(mut self, path: &str, content: &[u8]) -> Self {
        if let Some((parent, _)) = parent_and_name(path) {
            self.add_dir(&parent);
        }
        self.blobs.insert(norm(path), content.to_vec());
        self
    }

    pub fn file(mut self, path: &str, content: &str) -> Self {
        if let Some((parent, _)) = parent_and_name(path) {
            self.add_dir(&parent);
        }
        self.files.insert(norm(path), content.to_owned());
        self
    }

    /// A process with this executable name is running (`waterfox.exe`).
    pub fn running(mut self, exe_name: &str) -> Self {
        self.running.insert(exe_name.to_lowercase());
        self
    }

    pub fn reg_key(mut self, hive: Hive, path: &str) -> Self {
        self.ensure_key(hive, path);
        self
    }

    pub fn reg_value(mut self, hive: Hive, path: &str, name: &str, value: RegValue) -> Self {
        self.ensure_key(hive, path)
            .values
            .insert(name.to_owned(), value);
        self
    }

    pub fn reg_dword(self, hive: Hive, path: &str, name: &str, value: u32) -> Self {
        self.reg_value(hive, path, name, RegValue::Dword(value))
    }

    pub fn reg_str(self, hive: Hive, path: &str, name: &str, value: &str) -> Self {
        self.reg_value(hive, path, name, RegValue::Str(value.to_owned()))
    }

    fn add_dir(&mut self, path: &str) {
        let mut current = path.to_owned();
        loop {
            self.dirs.insert(norm(&current), current.clone());
            match parent_and_name(&current) {
                Some((parent, _)) if !parent.is_empty() && !parent.ends_with(':') => {
                    current = parent
                }
                _ => break,
            }
        }
    }

    fn ensure_key(&mut self, hive: Hive, path: &str) -> &mut RegKeyData {
        let mut parts: Vec<&str> = path.split('\\').collect();
        while parts.len() > 1 {
            let child = parts.pop().unwrap_or_default();
            let parent = parts.join("\\");
            let parent_key = self
                .registry
                .entry((hive, parent.to_lowercase()))
                .or_default();
            if !parent_key
                .subkeys
                .iter()
                .any(|s| s.eq_ignore_ascii_case(child))
            {
                parent_key.subkeys.push(child.to_owned());
            }
        }
        self.registry
            .entry((hive, path.to_lowercase()))
            .or_default()
    }
}

impl System for FakeSystem {
    fn is_process_running(&self, exe_name: &str) -> bool {
        self.running.contains(&exe_name.to_lowercase())
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.env.get(&name.to_lowercase()).cloned()
    }

    fn is_file(&self, path: &Path) -> bool {
        let key = norm(&path.to_string_lossy());
        self.files.contains_key(&key) || self.blobs.contains_key(&key)
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let key = norm(&path.to_string_lossy());
        self.blobs
            .get(&key)
            .cloned()
            .or_else(|| self.files.get(&key).map(|s| s.as_bytes().to_vec()))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{}: not found", path.display()),
                )
            })
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.contains_key(&norm(&path.to_string_lossy()))
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        self.files
            .get(&norm(&path.to_string_lossy()))
            .cloned()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{}: not found", path.display()),
                )
            })
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>> {
        let want = norm(&path.to_string_lossy());
        if !self.dirs.contains_key(&want) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such directory"));
        }
        let mut names = BTreeSet::new();
        for original in self.dirs.values() {
            if let Some((parent, name)) = parent_and_name(original) {
                if norm(&parent) == want {
                    names.insert(name);
                }
            }
        }
        for key in self.files.keys().chain(self.blobs.keys()) {
            if let Some((parent, name)) = parent_and_name(key) {
                if norm(&parent) == want {
                    names.insert(name);
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    fn registry_key(&self, hive: Hive, path: &str) -> Option<RegKeyData> {
        self.registry.get(&(hive, path.to_lowercase())).cloned()
    }
}
