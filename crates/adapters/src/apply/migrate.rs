//! The state and backups from before the rename: browserutil (1.0.0 and older) kept them in
//! `%LOCALAPPDATA%\browserutil`, Browser Forge keeps them in `%LOCALAPPDATA%\browser-forge`.

use std::fs;
use std::io;
use std::path::Path;

/// The folder below `%LOCALAPPDATA%` that holds the state now.
pub const STATE_DIR: &str = "browser-forge";
/// The folder browserutil used before the rename.
pub const LEGACY_STATE_DIR: &str = "browserutil";

/// Copies (never moves) the old state folder below `base` to the new one, so every earlier apply
/// can still be checked and reverted. Only when the new folder has no `state.json` yet and the old
/// one has; the old folder is left as it is. `state.json` is copied last, so a copy that stopped
/// halfway is simply done again next time. Returns whether it copied.
pub fn migrate_legacy_state(base: &Path) -> io::Result<bool> {
    let old = base.join(LEGACY_STATE_DIR);
    let new = base.join(STATE_DIR);
    if new.join("state.json").exists() || !old.join("state.json").is_file() {
        return Ok(false);
    }
    copy_tree(&old, &new, true)?;
    fs::copy(old.join("state.json"), new.join("state.json"))?;
    Ok(true)
}

/// Copies the files of `from` into `to`, keeping any file `to` already has; `state.json` at the
/// top is left for the caller.
fn copy_tree(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        let dest = to.join(&name);
        if kind.is_dir() {
            copy_tree(&entry.path(), &dest, false)?;
        } else if kind.is_file() && !(top && name == "state.json") && !dest.exists() {
            fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}
