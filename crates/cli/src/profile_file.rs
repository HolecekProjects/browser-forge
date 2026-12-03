//! `export` and `import`: a personal profile as a small YAML file (`browser-forge.yaml`).
//!
//! The file and its checks live in `engine::profile` (the GUI saves and loads the same file).
//! `import` turns each entry into the arguments of `plan --dry-run` (default) or `apply` (with
//! `--apply`), so there is no second code path that writes; the dangerous flags (`--yes`,
//! `--i-know-...`) can only be given on the command line.
//!
//! `export` reads `state.json` (what Browser Forge applied and has not reverted) and prints the
//! features per browser. The state does not keep the parameters you chose (the written values are
//! recorded, not the choices), so parameters are added by hand under `params:`.

use adapters::apply::{read_state, Backend};
pub(crate) use engine::profile::{read, Entry};
use std::io::Write;

/// `export`: prints the profile of what is applied now. Reads the state only.
pub(crate) fn export(
    backend: &mut dyn Backend,
    only: &[String],
    out: &mut dyn Write,
) -> Result<i32, String> {
    let (st, _) = read_state(backend).map_err(|e| e.to_string())?;
    let text = engine::profile::to_text(&engine::profile::from_state(&st, only))?;
    write!(out, "{text}").map_err(|e| e.to_string())?;
    Ok(0)
}

/// The command line for one browser of the profile. Every value is its own argument, joined to its
/// option with `=`, so a value can never be read as an option.
pub(crate) fn argv(command: &str, browser: &str, e: &Entry, extra: &[&str]) -> Vec<String> {
    let mut a = vec![
        "browser-forge".to_owned(),
        command.to_owned(),
        format!("--preset={}", e.preset),
        format!("--browser={browser}"),
    ];
    a.extend(e.addons.iter().map(|x| format!("--addon={x}")));
    a.extend(e.enable.iter().map(|x| format!("--enable={x}")));
    a.extend(e.disable.iter().map(|x| format!("--disable={x}")));
    a.extend(e.params.iter().map(|(k, v)| format!("--param={k}={v}")));
    a.extend(extra.iter().map(|x| (*x).to_owned()));
    a
}
