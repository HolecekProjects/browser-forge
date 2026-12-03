//! In-memory registry and storage for tests. Nothing here touches the machine.

use super::traits::{Backend, Files, KeyContents, RawValue, Registry, Storage};
use state::StoredValue;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    rc::Rc,
};

/// Ordered record of every mutating call, shared by the registry and the storage so tests can
/// check the order (backup before registry write, and so on).
pub type Log = Rc<RefCell<Vec<String>>>;

#[derive(Clone, Debug, Default)]
struct MemKey {
    /// Original spelling of the last path segment.
    name: String,
    /// Lower-cased value name -> (original name, value).
    values: BTreeMap<String, (String, RawValue)>,
}

pub struct MemRegistry {
    keys: BTreeMap<String, MemKey>,
    log: Log,
    sets: usize,
    fail_sets_after: Option<usize>,
}

/// Lower-cased key -> lower-cased value name -> value; equal snapshots mean equal registries.
pub type Snapshot = BTreeMap<String, BTreeMap<String, RawValue>>;

impl MemRegistry {
    pub fn new(log: Log) -> Self {
        Self {
            keys: BTreeMap::new(),
            log,
            sets: 0,
            fail_sets_after: None,
        }
    }

    fn ensure(&mut self, key: &str) {
        let mut prefix = String::new();
        for part in key.split('\\') {
            if !prefix.is_empty() {
                prefix.push('\\');
            }
            prefix.push_str(part);
            self.keys
                .entry(prefix.to_lowercase())
                .or_insert_with(|| MemKey {
                    name: part.to_owned(),
                    values: BTreeMap::new(),
                });
        }
    }

    pub fn seed_key(&mut self, key: &str) {
        self.ensure(key);
    }

    pub fn seed_value(&mut self, key: &str, name: &str, value: RawValue) {
        self.ensure(key);
        if let Some(k) = self.keys.get_mut(&key.to_lowercase()) {
            k.values
                .insert(name.to_lowercase(), (name.to_owned(), value));
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.keys
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.values
                        .iter()
                        .map(|(n, (_, val))| (n.clone(), val.clone()))
                        .collect(),
                )
            })
            .collect()
    }

    /// Makes the n-th `set_value` call from now on (0-based) fail, to simulate a half-done apply.
    pub fn fail_sets_after(&mut self, n: usize) {
        self.fail_sets_after = Some(self.sets + n);
    }

    fn log(&self, entry: String) {
        self.log.borrow_mut().push(entry);
    }
}

impl Registry for MemRegistry {
    fn read_key(&self, key: &str) -> io::Result<Option<KeyContents>> {
        let lc = key.to_lowercase();
        let Some(k) = self.keys.get(&lc) else {
            return Ok(None);
        };
        let prefix = format!("{lc}\\");
        let subkeys = self
            .keys
            .iter()
            .filter(|(path, _)| {
                path.strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.contains('\\'))
            })
            .map(|(_, v)| v.name.clone())
            .collect();
        Ok(Some(KeyContents {
            values: k.values.values().cloned().collect(),
            subkeys,
        }))
    }

    fn create_key(&mut self, key: &str) -> io::Result<()> {
        self.log(format!("create {key}"));
        self.ensure(key);
        Ok(())
    }

    fn set_value(&mut self, key: &str, name: &str, value: &StoredValue) -> io::Result<()> {
        if self.fail_sets_after.is_some_and(|limit| self.sets >= limit) {
            return Err(io::Error::other("injected failure"));
        }
        self.sets += 1;
        self.log(format!("set {key}\\{name}"));
        let raw = match value {
            StoredValue::Dword(v) => RawValue::Dword(*v),
            StoredValue::String(s) => RawValue::Str(s.clone()),
            StoredValue::Json(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a JSON value is not a registry value",
                ))
            }
        };
        self.seed_value(key, name, raw);
        Ok(())
    }

    fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()> {
        self.log(format!("delete value {key}\\{name}"));
        self.keys
            .get_mut(&key.to_lowercase())
            .and_then(|k| k.values.remove(&name.to_lowercase()))
            .map(|_| ())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such value"))
    }

    fn delete_key(&mut self, key: &str) -> io::Result<()> {
        self.log(format!("delete key {key}"));
        // Stricter than Windows on purpose: a key with values or sub-keys must never be deleted here.
        match self.read_key(key)? {
            None => Err(io::Error::new(io::ErrorKind::NotFound, "no such key")),
            Some(c) if !c.values.is_empty() || !c.subkeys.is_empty() => {
                Err(io::Error::other("key is not empty"))
            }
            Some(_) => {
                self.keys.remove(&key.to_lowercase());
                Ok(())
            }
        }
    }
}

pub struct MemStorage {
    pub state: Option<String>,
    pub backups: Vec<(String, String)>,
    /// Verbatim file copies (`write_file_backup`).
    pub file_backups: Vec<(String, String)>,
    /// Verbatim copies of binary files (`write_binary_backup`).
    pub binary_backups: Vec<(String, Vec<u8>)>,
    log: Log,
    pub fail_state_writes: bool,
}

impl MemStorage {
    pub fn new(log: Log) -> Self {
        Self {
            state: None,
            backups: Vec::new(),
            file_backups: Vec::new(),
            binary_backups: Vec::new(),
            log,
            fail_state_writes: false,
        }
    }
}

impl Storage for MemStorage {
    fn read_state(&self) -> io::Result<Option<String>> {
        Ok(self.state.clone())
    }

    fn write_state(&mut self, text: &str) -> io::Result<()> {
        if self.fail_state_writes {
            return Err(io::Error::other("injected state failure"));
        }
        self.log.borrow_mut().push("write state".into());
        self.state = Some(text.to_owned());
        Ok(())
    }

    fn write_backup(&mut self, file_name: &str, text: &str) -> io::Result<String> {
        self.log
            .borrow_mut()
            .push(format!("write backup {file_name}"));
        self.backups.push((file_name.to_owned(), text.to_owned()));
        Ok(format!("memory:{file_name}"))
    }

    fn write_file_backup(&mut self, file_name: &str, text: &str) -> io::Result<String> {
        self.log
            .borrow_mut()
            .push(format!("write file backup {file_name}"));
        self.file_backups
            .push((file_name.to_owned(), text.to_owned()));
        Ok(format!("memory:{file_name}"))
    }

    fn write_binary_backup(&mut self, file_name: &str, bytes: &[u8]) -> io::Result<String> {
        self.log
            .borrow_mut()
            .push(format!("write binary backup {file_name}"));
        self.binary_backups
            .push((file_name.to_owned(), bytes.to_vec()));
        Ok(format!("memory:{file_name}"))
    }

    fn has_backup(&self, file_name: &str) -> bool {
        self.backups.iter().any(|(n, _)| n == file_name)
            || self.file_backups.iter().any(|(n, _)| n == file_name)
            || self.binary_backups.iter().any(|(n, _)| n == file_name)
    }

    fn read_file_backup(&self, file_name: &str) -> io::Result<Option<String>> {
        Ok(self
            .file_backups
            .iter()
            .find(|(n, _)| n == file_name)
            .map(|(_, t)| t.clone()))
    }

    fn describe(&self) -> String {
        "memory:state.json".into()
    }
}

/// Lower-cased path with `/` separators and no trailing slash, so a path built with `join` on any
/// platform and one typed with backslashes are the same key.
fn path_key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn parent_key(key: &str) -> Option<&str> {
    key.rsplit_once('/').map(|(parent, _)| parent)
}

/// Equal snapshots mean equal file systems: file path -> text, and the directories that exist.
pub type FilesSnapshot = (BTreeMap<String, String>, BTreeSet<String>);

pub struct MemFiles {
    files: BTreeMap<String, String>,
    /// Binary files (shortcuts, icons).
    blobs: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    log: Log,
    writes: usize,
    fail_writes_after: Option<usize>,
    /// Files whose writes report success but change nothing (see [`MemFiles::ignore_writes_to`]).
    ignored: BTreeSet<String>,
}

impl MemFiles {
    pub fn new(log: Log) -> Self {
        Self {
            files: BTreeMap::new(),
            blobs: BTreeMap::new(),
            dirs: BTreeSet::new(),
            log,
            writes: 0,
            fail_writes_after: None,
            ignored: BTreeSet::new(),
        }
    }

    /// Writes to this file report success but leave it as it is: something else (an updater, a
    /// sync tool) keeps putting its content back.
    pub fn ignore_writes_to(&mut self, path: &Path) {
        self.ignored.insert(path_key(path));
    }

    /// A directory and all its parents exist.
    pub fn seed_dir(&mut self, path: &Path) {
        let mut key = path_key(path);
        loop {
            self.dirs.insert(key.clone());
            match parent_key(&key) {
                Some(parent) if !parent.is_empty() && !parent.ends_with(':') => {
                    key = parent.to_owned()
                }
                _ => break,
            }
        }
    }

    /// A file exists (its directory is created too).
    pub fn seed_file(&mut self, path: &Path, text: &str) {
        if let Some(parent) = parent_key(&path_key(path)) {
            self.seed_dir(Path::new(parent));
        }
        self.blobs.remove(&path_key(path));
        self.files.insert(path_key(path), text.to_owned());
    }

    /// A binary file exists (its directory is created too).
    pub fn seed_bytes(&mut self, path: &Path, bytes: &[u8]) {
        if let Some(parent) = parent_key(&path_key(path)) {
            self.seed_dir(Path::new(parent));
        }
        self.files.remove(&path_key(path));
        self.blobs.insert(path_key(path), bytes.to_vec());
    }

    pub fn bytes(&self, path: &Path) -> Option<Vec<u8>> {
        self.blobs.get(&path_key(path)).cloned()
    }

    pub fn text(&self, path: &Path) -> Option<String> {
        self.files.get(&path_key(path)).cloned()
    }

    pub fn snapshot(&self) -> FilesSnapshot {
        let mut files = self.files.clone();
        for (k, v) in &self.blobs {
            files.insert(k.clone(), format!("bytes:{}", shortcut::to_hex(v)));
        }
        (files, self.dirs.clone())
    }

    /// Makes the n-th `write` call from now on (0-based) fail, to simulate a half-done apply.
    pub fn fail_writes_after(&mut self, n: usize) {
        self.fail_writes_after = Some(self.writes + n);
    }

    fn log(&self, entry: String) {
        self.log.borrow_mut().push(entry);
    }
}

impl Files for MemFiles {
    fn read(&self, path: &Path) -> io::Result<Option<String>> {
        let key = path_key(path);
        if let Some(text) = self.files.get(&key) {
            return Ok(Some(text.clone()));
        }
        match self.blobs.get(&key) {
            Some(bytes) => String::from_utf8(bytes.clone())
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            None => Ok(None),
        }
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        let key = path_key(path);
        Ok(self
            .blobs
            .get(&key)
            .cloned()
            .or_else(|| self.files.get(&key).map(|t| t.as_bytes().to_vec())))
    }

    fn write(&mut self, path: &Path, text: &str) -> io::Result<()> {
        if self
            .fail_writes_after
            .is_some_and(|limit| self.writes >= limit)
        {
            return Err(io::Error::other("injected failure"));
        }
        self.writes += 1;
        let key = path_key(path);
        if !parent_key(&key).is_some_and(|p| self.dirs.contains(p)) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the directory does not exist",
            ));
        }
        self.log(format!("write file {}", path.display()));
        if self.ignored.contains(&key) {
            return Ok(());
        }
        self.blobs.remove(&key);
        self.files.insert(key, text.to_owned());
        Ok(())
    }

    fn write_bytes(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if self
            .fail_writes_after
            .is_some_and(|limit| self.writes >= limit)
        {
            return Err(io::Error::other("injected failure"));
        }
        self.writes += 1;
        let key = path_key(path);
        if !parent_key(&key).is_some_and(|p| self.dirs.contains(p)) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the directory does not exist",
            ));
        }
        self.log(format!("write file {}", path.display()));
        self.files.remove(&key);
        self.blobs.insert(key, bytes.to_vec());
        Ok(())
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        self.log(format!("remove file {}", path.display()));
        let key = path_key(path);
        let removed = self.files.remove(&key).is_some() | self.blobs.remove(&key).is_some();
        if removed {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
        }
    }

    fn dir_exists(&self, path: &Path) -> bool {
        self.dirs.contains(&path_key(path))
    }

    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        let key = path_key(path);
        if !parent_key(&key).is_some_and(|p| self.dirs.contains(p)) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the parent directory does not exist",
            ));
        }
        if self.dirs.contains(&key) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the directory exists",
            ));
        }
        self.log(format!("create dir {}", path.display()));
        self.dirs.insert(key);
        Ok(())
    }

    fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
        let key = path_key(path);
        self.log(format!("remove dir {}", path.display()));
        let prefix = format!("{key}/");
        let occupied = self.files.keys().any(|f| f.starts_with(&prefix))
            || self.blobs.keys().any(|f| f.starts_with(&prefix))
            || self.dirs.iter().any(|d| d.starts_with(&prefix));
        if occupied {
            return Err(io::Error::other("directory is not empty"));
        }
        if self.dirs.remove(&key) {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "no such directory"))
        }
    }
}

pub struct MockBackend {
    pub registry: MemRegistry,
    pub storage: MemStorage,
    pub files: MemFiles,
    pub elevated: bool,
    pub log: Log,
    clock: Cell<u32>,
}

impl MockBackend {
    pub fn new() -> Self {
        let log: Log = Rc::default();
        Self {
            registry: MemRegistry::new(log.clone()),
            storage: MemStorage::new(log.clone()),
            files: MemFiles::new(log.clone()),
            elevated: true,
            log,
            clock: Cell::new(0),
        }
    }

    /// The mutating calls so far, in order.
    pub fn events(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for MockBackend {
    fn parts(&mut self) -> (&mut dyn Registry, &mut dyn Storage, &mut dyn Files) {
        (&mut self.registry, &mut self.storage, &mut self.files)
    }

    fn is_elevated(&self) -> bool {
        self.elevated
    }

    /// A clock that advances one second per call, so records and backups get distinct times.
    fn now(&self) -> String {
        let n = self.clock.get();
        self.clock.set(n + 1);
        format!("2026-11-24T10:00:{:02}Z", n % 60)
    }
}
