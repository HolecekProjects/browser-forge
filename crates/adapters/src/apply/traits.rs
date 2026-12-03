//! The seams of the write path. Real implementations live in `windows.rs`; tests use `mock.rs`.

use state::StoredValue;
use std::io;
use std::path::Path;

/// A registry value as found on the machine. Types Browser Forge never writes are `Other`; seeing one
/// where a write is planned aborts the apply instead of overwriting something unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawValue {
    Dword(u32),
    Str(String),
    /// Any other registry type (binary, multi-string, ...), described for error messages.
    Other(String),
}

impl RawValue {
    /// The value as the state file stores it, or `None` for a type we do not handle.
    pub fn stored(&self) -> Option<StoredValue> {
        match self {
            RawValue::Dword(v) => Some(StoredValue::Dword(*v)),
            RawValue::Str(s) => Some(StoredValue::String(s.clone())),
            RawValue::Other(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct KeyContents {
    pub values: Vec<(String, RawValue)>,
    pub subkeys: Vec<String>,
}

/// `HKEY_LOCAL_MACHINE` only: the only hive written in this phase. Paths are relative to it.
pub trait Registry {
    /// `None` if the key does not exist.
    fn read_key(&self, key: &str) -> io::Result<Option<KeyContents>>;
    /// Creates the key and any missing parents.
    fn create_key(&mut self, key: &str) -> io::Result<()>;
    fn set_value(&mut self, key: &str, name: &str, value: &StoredValue) -> io::Result<()>;
    fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()>;
    /// Deletes a key. Callers only do this for keys they verified to be empty.
    fn delete_key(&mut self, key: &str) -> io::Result<()>;

    fn read_value(&self, key: &str, name: &str) -> io::Result<Option<RawValue>> {
        Ok(self.read_key(key)?.and_then(|k| {
            k.values
                .into_iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v)
        }))
    }

    fn key_exists(&self, key: &str) -> io::Result<bool> {
        Ok(self.read_key(key)?.is_some())
    }
}

/// Where `state.json` and the backups live (`%LOCALAPPDATA%\browser-forge`).
pub trait Storage {
    fn read_state(&self) -> io::Result<Option<String>>;
    fn write_state(&mut self, text: &str) -> io::Result<()>;
    /// Stores a registry backup (`.reg` text) next to the state file and returns where it went.
    fn write_backup(&mut self, file_name: &str, text: &str) -> io::Result<String>;
    /// Stores a verbatim copy of a file (UTF-8, byte for byte) next to the state file and returns
    /// where it went. Never overwrites an existing backup.
    fn write_file_backup(&mut self, file_name: &str, text: &str) -> io::Result<String>;
    /// Stores a verbatim copy of a binary file (a shortcut) next to the state file. Never
    /// overwrites an existing backup.
    fn write_binary_backup(&mut self, file_name: &str, bytes: &[u8]) -> io::Result<String>;
    /// Whether a backup with this file name exists (a verbatim file copy or a `.reg` export).
    fn has_backup(&self, file_name: &str) -> bool;
    /// The text of a verbatim file copy made by [`Storage::write_file_backup`], if it exists.
    fn read_file_backup(&self, _file_name: &str) -> io::Result<Option<String>> {
        Ok(None)
    }
    fn describe(&self) -> String;
}

/// Plain files and directories, for the Gecko adapter (`policies.json`, `user.js`). Paths are used
/// as given; the apply module checks that they are the ones the plan allows.
pub trait Files {
    /// The file's text, or `None` if it does not exist.
    fn read(&self, path: &Path) -> io::Result<Option<String>>;
    /// The file's bytes, or `None` if it does not exist.
    fn read_bytes(&self, path: &Path) -> io::Result<Option<Vec<u8>>>;
    /// Creates or replaces the file in one step (the parent directory must exist).
    fn write(&mut self, path: &Path, text: &str) -> io::Result<()>;
    /// Creates or replaces a binary file in one step (the parent directory must exist).
    fn write_bytes(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn remove_file(&mut self, path: &Path) -> io::Result<()>;
    fn dir_exists(&self, path: &Path) -> bool;
    /// Creates one directory (not its parents).
    fn create_dir(&mut self, path: &Path) -> io::Result<()>;
    /// Removes a directory only if it is empty.
    fn remove_dir(&mut self, path: &Path) -> io::Result<()>;
}

/// Everything a write needs from the outside world.
pub trait Backend {
    fn parts(&mut self) -> (&mut dyn Registry, &mut dyn Storage, &mut dyn Files);
    /// Whether the process may write to `HKLM` policies (an elevated administrator).
    fn is_elevated(&self) -> bool;
    /// Current UTC time as `2026-11-24T16:05:57Z`.
    fn now(&self) -> String;
}

/// A backend that cannot write and is never elevated: used by commands that must stay read-only
/// and by non-Windows builds.
#[derive(Default)]
pub struct ReadOnlyBackend {
    registry: Nothing,
    storage: Nothing,
    files: Nothing,
}

impl ReadOnlyBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Default)]
struct Nothing;

fn refused<T>() -> io::Result<T> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "writing is not available in this context",
    ))
}

impl Registry for Nothing {
    fn read_key(&self, _: &str) -> io::Result<Option<KeyContents>> {
        Ok(None)
    }
    fn create_key(&mut self, _: &str) -> io::Result<()> {
        refused()
    }
    fn set_value(&mut self, _: &str, _: &str, _: &StoredValue) -> io::Result<()> {
        refused()
    }
    fn delete_value(&mut self, _: &str, _: &str) -> io::Result<()> {
        refused()
    }
    fn delete_key(&mut self, _: &str) -> io::Result<()> {
        refused()
    }
}

impl Storage for Nothing {
    fn read_state(&self) -> io::Result<Option<String>> {
        Ok(None)
    }
    fn write_state(&mut self, _: &str) -> io::Result<()> {
        refused()
    }
    fn write_backup(&mut self, _: &str, _: &str) -> io::Result<String> {
        refused()
    }
    fn write_file_backup(&mut self, _: &str, _: &str) -> io::Result<String> {
        refused()
    }
    fn write_binary_backup(&mut self, _: &str, _: &[u8]) -> io::Result<String> {
        refused()
    }
    fn has_backup(&self, _: &str) -> bool {
        false
    }
    fn describe(&self) -> String {
        "(none)".into()
    }
}

impl Files for Nothing {
    fn read(&self, _: &Path) -> io::Result<Option<String>> {
        Ok(None)
    }
    fn read_bytes(&self, _: &Path) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn write(&mut self, _: &Path, _: &str) -> io::Result<()> {
        refused()
    }
    fn write_bytes(&mut self, _: &Path, _: &[u8]) -> io::Result<()> {
        refused()
    }
    fn remove_file(&mut self, _: &Path) -> io::Result<()> {
        refused()
    }
    fn dir_exists(&self, _: &Path) -> bool {
        false
    }
    fn create_dir(&mut self, _: &Path) -> io::Result<()> {
        refused()
    }
    fn remove_dir(&mut self, _: &Path) -> io::Result<()> {
        refused()
    }
}

impl Backend for ReadOnlyBackend {
    fn parts(&mut self) -> (&mut dyn Registry, &mut dyn Storage, &mut dyn Files) {
        (&mut self.registry, &mut self.storage, &mut self.files)
    }
    fn is_elevated(&self) -> bool {
        false
    }
    fn now(&self) -> String {
        "1970-01-01T00:00:00Z".into()
    }
}
