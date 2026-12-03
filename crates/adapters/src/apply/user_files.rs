//! The two files the GUI writes that are not a browser's: the profile the person saves
//! (`browser-forge.yaml`) and the GUI log next to the state file. They live here so that every
//! write of the workspace stays in this module (see the no-writes guard).

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Saves a profile the person chose to save. Only a `.yaml` / `.yml` file, in a directory that
/// exists: this is not a general file writer.
pub fn save_profile(path: &Path, text: &str) -> io::Result<()> {
    let yaml = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
    if !yaml {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a profile is saved as a .yaml file",
        ));
    }
    if !path.parent().is_some_and(Path::is_dir) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the folder of the profile file does not exist",
        ));
    }
    std::fs::write(path, text)
}

/// `%LOCALAPPDATA%\browser-forge\gui.log`.
pub fn log_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("browser-forge").join("gui.log"))
}

/// Appends one line, with the time, to the GUI log. A log that cannot be written is not an error
/// for the caller: it returns the reason, and the GUI goes on.
pub fn append_log(line: &str) -> io::Result<()> {
    let path = log_path().ok_or_else(|| io::Error::other("%LOCALAPPDATA% is not set"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let one_line: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{} {one_line}", super::utc_iso(now))
}
