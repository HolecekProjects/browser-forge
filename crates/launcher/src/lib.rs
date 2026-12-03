//! The update step of `browser-forge-launcher.exe`: asks GitHub for the latest release, and when it
//! is newer than the installed one, downloads it, checks its SHA-256 against the release's
//! `SHA256SUMS`, unpacks it into a new folder next to the installation and only then switches the
//! files over. The previous files stay as `<name>.old` (the same backup `install.ps1` keeps).
//!
//! Whatever fails (no internet, the API limit, a wrong checksum, a damaged zip, a file that cannot
//! be moved), the installed version stays as it was and is started. Nothing downloaded is ever run
//! before it has been checked and put in place.
//!
//! The network sits behind [`Source`], so the tests run without one.

use std::fmt;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// The GitHub API address of the latest release.
pub const LATEST_API: &str =
    "https://api.github.com/repos/HolecekProjects/browser-forge/releases/latest";
/// Every download address starts with this: nothing else is ever downloaded.
pub const DOWNLOAD_PREFIX: &str =
    "https://github.com/HolecekProjects/browser-forge/releases/download/";

/// The window: the only program the launcher starts.
pub const GUI_EXE: &str = "browser-forge-gui.exe";
/// Files a release zip must contain for the launcher to switch to it.
pub const REQUIRED: [&str; 3] = ["browser-forge.exe", GUI_EXE, "browser-forge-launcher.exe"];

/// The largest zip the launcher downloads (a release is about 10 MB).
const MAX_ZIP: u64 = 200 * 1024 * 1024;
/// The largest file it unpacks from the zip.
const MAX_ENTRY: u64 = 200 * 1024 * 1024;

/// A release version `major.minor.patch`. Pre-releases and build suffixes are not accepted, so the
/// launcher never moves to one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// `1.2.3` or `v1.2.3`; anything else is `None`.
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim();
        let t = t.strip_prefix('v').unwrap_or(t);
        let mut parts = t.split('.');
        let mut next = || -> Option<u64> {
            let p = parts.next()?;
            let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            if !digits || (p.len() > 1 && p.starts_with('0')) {
                return None;
            }
            p.parse().ok()
        };
        let v = Version(next()?, next()?, next()?);
        if parts.next().is_some() {
            return None;
        }
        Some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// True when `latest` is a newer release than `installed`.
pub fn is_newer(latest: Version, installed: Version) -> bool {
    latest > installed
}

/// The zip name and the addresses of the zip and `SHA256SUMS` of a release.
pub fn release_files(v: Version) -> (String, String, String) {
    let zip = format!("browser-forge-{v}-windows-x64.zip");
    let base = format!("{DOWNLOAD_PREFIX}v{v}/");
    let zip_url = format!("{base}{zip}");
    (zip, zip_url, format!("{base}SHA256SUMS"))
}

/// Lowercase hex SHA-256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The checksum `SHA256SUMS` lists for `file`: exactly one line `<64 hex>  <file>` must name it.
pub fn expected_sha256(sums: &str, file: &str) -> Result<String, String> {
    let mut found = Vec::new();
    for line in sums.lines() {
        let mut it = line.split_whitespace();
        let (Some(hash), Some(name), None) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let name = name.strip_prefix('*').unwrap_or(name);
        if name == file && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            found.push(hash.to_ascii_lowercase());
        }
    }
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("SHA256SUMS has no entry for {file}")),
        _ => Err(format!("SHA256SUMS has more than one entry for {file}")),
    }
}

/// Checks the zip against `SHA256SUMS`.
pub fn verify(zip: &[u8], sums: &str, file: &str) -> Result<(), String> {
    let expected = expected_sha256(sums, file)?;
    let actual = sha256_hex(zip);
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch for {file}: expected {expected}, found {actual}"
        ))
    }
}

/// Where the launcher gets releases from.
pub trait Source {
    /// The tag of the latest release, like `v1.1.0`.
    fn latest_tag(&self) -> Result<String, String>;
    /// The bytes at `url` (always one of the addresses from [`release_files`]).
    fn download(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// GitHub over HTTPS only, without a token.
pub struct GitHub {
    api: ureq::Agent,
    files: ureq::Agent,
}

impl GitHub {
    /// The API answer must come within 3 s; a download within 2 minutes.
    pub fn new() -> GitHub {
        let agent = |secs: u64| -> ureq::Agent {
            ureq::Agent::config_builder()
                .https_only(true)
                .user_agent("browser-forge-launcher")
                .timeout_global(Some(Duration::from_secs(secs)))
                .build()
                .into()
        };
        GitHub {
            api: agent(3),
            files: agent(120),
        }
    }
}

impl Default for GitHub {
    fn default() -> Self {
        GitHub::new()
    }
}

impl Source for GitHub {
    fn latest_tag(&self) -> Result<String, String> {
        let mut resp = self
            .api
            .get(LATEST_API)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| e.to_string())?;
        let text = resp
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        json.get("tag_name")
            .and_then(|t| t.as_str())
            .map(str::to_string)
            .ok_or_else(|| "the answer has no tag_name".to_string())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        // Only release files of this repository. GitHub redirects them to its download host; the
        // agent follows HTTPS only, and the SHA-256 check decides whether the bytes are used.
        if !url.starts_with(DOWNLOAD_PREFIX) {
            return Err(format!("refusing to download {url}"));
        }
        let mut resp = self.files.get(url).call().map_err(|e| e.to_string())?;
        resp.body_mut()
            .with_config()
            .limit(MAX_ZIP)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }
}

/// What the update step did. In every case the launcher then starts what is installed.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The installed version is the latest.
    UpToDate(Version),
    /// GitHub could not be asked (offline, API limit, error): nothing was changed.
    NoCheck(String),
    /// A newer release exists but could not be installed: nothing was changed.
    Failed(Version, String),
    /// The newer release is installed.
    Updated(Version),
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::UpToDate(v) => write!(f, "{v} is the latest release"),
            Outcome::NoCheck(e) => write!(f, "update check skipped: {e}"),
            Outcome::Failed(v, e) => write!(f, "update to {v} failed, nothing changed: {e}"),
            Outcome::Updated(v) => write!(f, "updated to {v}"),
        }
    }
}

/// How often a failed download is tried again, and how long to wait before each new try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// Tries after the first one.
    pub extra_attempts: u32,
    pub pause: Duration,
}

impl Retry {
    /// One try, no repeating.
    pub const NONE: Retry = Retry {
        extra_attempts: 0,
        pause: Duration::ZERO,
    };
}

impl Default for Retry {
    /// Two more tries, 2 s apart (3 tries in all) before the installed version is started.
    fn default() -> Self {
        Retry {
            extra_attempts: 2,
            pause: Duration::from_secs(2),
        }
    }
}

/// Updates the installation in `dir` (the launcher's own folder) when GitHub has a newer release
/// than `installed`. Never leaves `dir` half switched: see [`switch`]. One try per download and
/// nothing is reported along the way; the launcher itself uses [`update_logged`].
pub fn update(src: &dyn Source, dir: &Path, installed: Version) -> Outcome {
    update_logged(src, dir, installed, Retry::NONE, &mut |_| {})
}

/// Like [`update`], but a failed download is tried again as `retry` says, and `log` gets a line for
/// every repeated try and one (`SHA-256 verified <hash>`) once the checksum matched, before
/// anything is switched.
pub fn update_logged(
    src: &dyn Source,
    dir: &Path,
    installed: Version,
    retry: Retry,
    log: &mut dyn FnMut(&str),
) -> Outcome {
    let tag = match src.latest_tag() {
        Ok(t) => t,
        Err(e) => return Outcome::NoCheck(e),
    };
    let Some(latest) = Version::parse(&tag) else {
        return Outcome::NoCheck(format!("the latest release has an unexpected tag {tag:?}"));
    };
    if !is_newer(latest, installed) {
        return Outcome::UpToDate(installed);
    }
    match install(src, dir, latest, retry, log) {
        Ok(()) => Outcome::Updated(latest),
        Err(e) => Outcome::Failed(latest, e),
    }
}

/// One download, tried again after a failure as `retry` says. The last error is returned.
fn download_retrying(
    src: &dyn Source,
    url: &str,
    retry: Retry,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<u8>, String> {
    let tries = retry.extra_attempts + 1;
    let name = url.rsplit('/').next().unwrap_or(url);
    let mut attempt = 1;
    loop {
        match src.download(url) {
            Ok(bytes) => return Ok(bytes),
            Err(e) if attempt < tries => {
                log(&format!(
                    "download of {name} failed (try {attempt} of {tries}): {e}; trying again in {} s",
                    retry.pause.as_secs()
                ));
                if !retry.pause.is_zero() {
                    std::thread::sleep(retry.pause);
                }
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn install(
    src: &dyn Source,
    dir: &Path,
    v: Version,
    retry: Retry,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let (zip_name, zip_url, sums_url) = release_files(v);
    let sums = download_retrying(src, &sums_url, retry, log)?;
    let sums = String::from_utf8(sums).map_err(|_| "SHA256SUMS is not text".to_string())?;
    let zip = download_retrying(src, &zip_url, retry, log)?;
    verify(&zip, &sums, &zip_name)?;
    log(&format!("SHA-256 verified {}", sha256_hex(&zip)));

    let stage = staging_dir(dir, v)?;
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(|e| format!("cannot clear {}: {e}", stage.display()))?;
    }
    let result = unpack(&zip, &stage).and_then(|names| {
        if let Some(missing) = REQUIRED.iter().find(|r| !names.iter().any(|n| n == *r)) {
            return Err(format!("the release has no {missing}"));
        }
        switch(dir, &stage, &names)
    });
    let _ = fs::remove_dir_all(&stage);
    result
}

/// The new folder next to the installation: `<dir>.update-<version>`.
pub fn staging_dir(dir: &Path, v: Version) -> Result<PathBuf, String> {
    let name = dir
        .file_name()
        .ok_or_else(|| format!("{} has no folder name", dir.display()))?
        .to_string_lossy()
        .into_owned();
    Ok(dir.with_file_name(format!("{name}.update-{v}")))
}

/// Unpacks the zip into `dest` (created). Only plain files at the top of the zip are accepted:
/// a folder, `..` or a drive in a path refuses the whole zip. Returns the file names.
pub fn unpack(zip: &[u8], dest: &Path) -> Result<Vec<String>, String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| format!("damaged zip: {e}"))?;
    fs::create_dir_all(dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    let mut names: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("damaged zip: {e}"))?;
        if entry.is_dir() {
            return Err(format!("unexpected folder {} in the zip", entry.name()));
        }
        let path = entry
            .enclosed_name()
            .ok_or_else(|| format!("unsafe path {} in the zip", entry.name()))?;
        let mut comps = path.components();
        let (Some(Component::Normal(name)), None) = (comps.next(), comps.next()) else {
            return Err(format!("unexpected path {} in the zip", entry.name()));
        };
        let name = name.to_string_lossy().into_owned();
        if names.contains(&name) {
            return Err(format!("{name} is twice in the zip"));
        }
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("damaged zip ({name}): {e}"))?;
        if bytes.len() as u64 > MAX_ENTRY {
            return Err(format!("{name} in the zip is too large"));
        }
        fs::write(dest.join(&name), &bytes).map_err(|e| format!("cannot write {name}: {e}"))?;
        names.push(name);
    }
    Ok(names)
}

/// Moves the checked files from `stage` into `dir`. Each file that is replaced is first renamed
/// to `<name>.old` (an older `.old` is dropped). If a step fails, everything done so far is
/// undone, so `dir` holds either all the new files or all the old ones.
///
/// Windows lets a running program be renamed, so the launcher can replace itself.
pub fn switch(dir: &Path, stage: &Path, names: &[String]) -> Result<(), String> {
    // (target, its backup if there was a file before)
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for name in names {
        if let Err(e) = switch_one(dir, stage, name, &mut done) {
            for (target, backup) in done.iter().rev() {
                let _ = fs::remove_file(target);
                if let Some(b) = backup {
                    let _ = fs::rename(b, target);
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

fn switch_one(
    dir: &Path,
    stage: &Path,
    name: &str,
    done: &mut Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), String> {
    let target = dir.join(name);
    let backup = dir.join(format!("{name}.old"));
    let mut kept = None;
    if target.exists() {
        if backup.exists() {
            fs::remove_file(&backup)
                .map_err(|e| format!("cannot remove {}: {e}", backup.display()))?;
        }
        fs::rename(&target, &backup)
            .map_err(|e| format!("cannot move {} aside: {e}", target.display()))?;
        kept = Some(backup);
    }
    if let Err(e) = fs::rename(stage.join(name), &target) {
        if let Some(b) = &kept {
            let _ = fs::rename(b, &target);
        }
        return Err(format!("cannot put {} in place: {e}", target.display()));
    }
    done.push((target, kept));
    Ok(())
}

/// A UTC time stamp `YYYY-MM-DD HH:MM:SS` for the log.
pub fn timestamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
