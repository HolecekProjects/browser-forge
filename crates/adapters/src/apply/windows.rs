//! The real backend: `HKEY_LOCAL_MACHINE` through `winreg`, and files in
//! `%LOCALAPPDATA%\browser-forge`. Built only on Windows; never constructed by tests.

use super::time::utc_iso;
use super::traits::{Backend, Files, KeyContents, RawValue, Registry, Storage};
use state::StoredValue;
use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use winreg::{enums::*, types::FromRegValue, RegKey};

struct WinRegistry;

fn hklm() -> RegKey {
    RegKey::predef(HKEY_LOCAL_MACHINE)
}

impl Registry for WinRegistry {
    fn read_key(&self, key: &str) -> io::Result<Option<KeyContents>> {
        let k = match hklm().open_subkey_with_flags(key, KEY_READ) {
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut values = Vec::new();
        for item in k.enum_values() {
            let (name, v) = item?;
            let raw = match v.vtype {
                RegType::REG_DWORD => RawValue::Dword(u32::from_reg_value(&v)?),
                RegType::REG_SZ | RegType::REG_EXPAND_SZ => {
                    RawValue::Str(String::from_reg_value(&v)?)
                }
                other => RawValue::Other(format!("{other:?}")),
            };
            values.push((name, raw));
        }
        let subkeys = k.enum_keys().collect::<io::Result<Vec<_>>>()?;
        Ok(Some(KeyContents { values, subkeys }))
    }

    fn create_key(&mut self, key: &str) -> io::Result<()> {
        hklm()
            .create_subkey_with_flags(key, KEY_READ | KEY_WRITE)
            .map(|_| ())
    }

    fn set_value(&mut self, key: &str, name: &str, value: &StoredValue) -> io::Result<()> {
        let (k, _) = hklm().create_subkey_with_flags(key, KEY_READ | KEY_SET_VALUE)?;
        match value {
            StoredValue::Dword(v) => k.set_value(name, v),
            StoredValue::String(s) => k.set_value(name, s),
            StoredValue::Json(_) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a JSON value is not a registry value",
            )),
        }
    }

    fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()> {
        hklm()
            .open_subkey_with_flags(key, KEY_SET_VALUE)?
            .delete_value(name)
    }

    fn delete_key(&mut self, key: &str) -> io::Result<()> {
        hklm().delete_subkey(key)
    }
}

struct FileStorage {
    dir: PathBuf,
}

impl FileStorage {
    fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }
}

impl Storage for FileStorage {
    fn read_state(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(self.state_path()) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Write to a temporary file, then rename over `state.json`, so a crash never leaves half a file.
    fn write_state(&mut self, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("state.json.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, self.state_path())
    }

    /// UTF-16 LE with a byte order mark, the encoding `regedit` expects for `.reg` files. Never
    /// overwrites an existing backup.
    fn write_backup(&mut self, file_name: &str, text: &str) -> io::Result<String> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(file_name);
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(&bytes)?;
        Ok(path.display().to_string())
    }

    fn write_file_backup(&mut self, file_name: &str, text: &str) -> io::Result<String> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(file_name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(text.as_bytes())?;
        Ok(path.display().to_string())
    }

    fn write_binary_backup(&mut self, file_name: &str, bytes: &[u8]) -> io::Result<String> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(file_name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(bytes)?;
        Ok(path.display().to_string())
    }

    fn has_backup(&self, file_name: &str) -> bool {
        self.dir.join(file_name).is_file()
    }

    fn read_file_backup(&self, file_name: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.dir.join(file_name)) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn describe(&self) -> String {
        self.state_path().display().to_string()
    }
}

/// Plain files with the standard library. A file is replaced by writing a sibling temporary file
/// and renaming it over the target, so a crash never leaves half a file.
struct StdFiles;

impl Files for StdFiles {
    fn read(&self, path: &Path) -> io::Result<Option<String>> {
        match fs::read(path) {
            // Text that is not UTF-8 is refused rather than altered.
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write(&mut self, path: &Path, text: &str) -> io::Result<()> {
        self.write_bytes(path, text.as_bytes())
    }

    fn write_bytes(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".browser-forge.tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn dir_exists(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }

    fn remove_dir(&mut self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }
}

pub struct WindowsBackend {
    registry: WinRegistry,
    storage: FileStorage,
    files: StdFiles,
}

impl WindowsBackend {
    pub fn new() -> io::Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "%LOCALAPPDATA% is not set"))?;
        let base = PathBuf::from(base);
        // The state of browserutil (before the rename) is copied over once; see `migrate`.
        super::migrate_legacy_state(&base)?;
        Ok(Self {
            registry: WinRegistry,
            storage: FileStorage {
                dir: base.join(super::STATE_DIR),
            },
            files: StdFiles,
        })
    }
}

impl Backend for WindowsBackend {
    fn parts(&mut self) -> (&mut dyn Registry, &mut dyn Storage, &mut dyn Files) {
        (&mut self.registry, &mut self.storage, &mut self.files)
    }

    /// Opening the policies key for writing succeeds only for an elevated administrator. The
    /// probe changes nothing.
    fn is_elevated(&self) -> bool {
        hklm()
            .open_subkey_with_flags(r"SOFTWARE\Policies", KEY_SET_VALUE)
            .is_ok()
    }

    fn now(&self) -> String {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        utc_iso(secs)
    }
}
