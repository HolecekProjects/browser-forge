//! The launcher's update step against a fake GitHub: versions, checksums, and that a failed
//! download or a damaged zip leaves the installation exactly as it was.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use launcher::*;

/// A fake release source: a tag, and the files it serves by address.
struct Fake {
    tag: Result<String, String>,
    files: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Fake {
    fn release(v: Version, zip: Vec<u8>, sums: String) -> Fake {
        let (_, zip_url, sums_url) = release_files(v);
        let mut files = HashMap::new();
        files.insert(zip_url, zip);
        files.insert(sums_url, sums.into_bytes());
        Fake {
            tag: Ok(format!("v{v}")),
            files,
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Source for Fake {
    fn latest_tag(&self) -> Result<String, String> {
        self.tag.clone()
    }
    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        assert!(url.starts_with(DOWNLOAD_PREFIX), "{url}");
        self.asked.borrow_mut().push(url.to_string());
        self.files
            .get(url)
            .cloned()
            .ok_or_else(|| "connection reset".to_string())
    }
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in files {
        w.start_file(*name, opts).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn release_zip(tag: &str) -> Vec<u8> {
    zip_of(&[
        ("browser-forge.exe", format!("cli {tag}").as_bytes()),
        ("browser-forge-gui.exe", format!("gui {tag}").as_bytes()),
        (
            "browser-forge-launcher.exe",
            format!("launcher {tag}").as_bytes(),
        ),
        ("README.md", b"readme"),
    ])
}

fn sums_for(v: Version, zip: &[u8]) -> String {
    let (name, ..) = release_files(v);
    format!("{}  {name}\n", sha256_hex(zip))
}

/// An installation of 1.0.0 in `<tmp>/browser-forge`.
fn installed(tmp: &Path) -> PathBuf {
    let dir = tmp.join("browser-forge");
    fs::create_dir_all(&dir).unwrap();
    for n in REQUIRED {
        fs::write(dir.join(n), format!("{n} 1.0.0")).unwrap();
    }
    dir
}

/// Every file of the folder with its content, to compare before and after.
fn snapshot(dir: &Path) -> Vec<(String, String)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                fs::read_to_string(e.path()).unwrap_or_default(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Nothing but the installation folder is left next to it (no staging folder).
fn only_install_dir(tmp: &Path) {
    let names: Vec<_> = fs::read_dir(tmp)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["browser-forge".to_string()]);
}

const V100: Version = Version(1, 0, 0);
const V110: Version = Version(1, 1, 0);

#[test]
fn versions_parse_and_compare() {
    assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
    assert_eq!(Version::parse("1.10.0"), Some(Version(1, 10, 0)));
    for bad in [
        "",
        "v1.2",
        "1.2.3.4",
        "1.2.x",
        "1.2.3-beta",
        "01.2.3",
        "v",
        "1..3",
    ] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
    assert!(is_newer(V110, V100));
    assert!(is_newer(Version(1, 10, 0), Version(1, 9, 9)));
    assert!(is_newer(Version(2, 0, 0), Version(1, 99, 99)));
    assert!(!is_newer(V100, V100));
    assert!(!is_newer(V100, V110));
}

#[test]
fn sha256_of_known_input() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn checksum_must_match_exactly_one_entry() {
    let zip = b"zip bytes";
    let h = sha256_hex(zip);
    let ok = format!("{h}  a.zip\n");
    assert!(verify(zip, &ok, "a.zip").is_ok());
    // `sha256sum` binary-mode marker and upper-case hex are accepted.
    assert!(verify(zip, &format!("{}  *a.zip", h.to_uppercase()), "a.zip").is_ok());
    let wrong = format!("{}  a.zip\n", "0".repeat(64));
    assert!(verify(zip, &wrong, "a.zip")
        .unwrap_err()
        .contains("mismatch"));
    assert!(verify(zip, &ok, "b.zip").unwrap_err().contains("no entry"));
    let twice = format!("{h}  a.zip\n{h}  a.zip\n");
    assert!(verify(zip, &twice, "a.zip")
        .unwrap_err()
        .contains("more than one"));
}

#[test]
fn newer_release_is_installed_and_old_files_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let zip = release_zip("1.1.0");
    let src = Fake::release(V110, zip.clone(), sums_for(V110, &zip));
    assert_eq!(update(&src, &dir, V100), Outcome::Updated(V110));
    assert_eq!(
        fs::read_to_string(dir.join("browser-forge-gui.exe")).unwrap(),
        "gui 1.1.0"
    );
    assert_eq!(
        fs::read_to_string(dir.join("browser-forge-gui.exe.old")).unwrap(),
        "browser-forge-gui.exe 1.0.0"
    );
    assert!(dir.join("README.md").is_file());
    only_install_dir(tmp.path());
}

#[test]
fn same_version_downloads_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let src = Fake::release(V100, Vec::new(), String::new());
    assert_eq!(update(&src, &dir, V100), Outcome::UpToDate(V100));
    assert!(src.asked.borrow().is_empty());
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn offline_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let mut src = Fake::release(V110, Vec::new(), String::new());
    src.tag = Err("dns error: no such host".into());
    assert!(matches!(update(&src, &dir, V100), Outcome::NoCheck(_)));
    src.tag = Ok("nightly".into());
    assert!(matches!(update(&src, &dir, V100), Outcome::NoCheck(_)));
    assert!(src.asked.borrow().is_empty());
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn failed_download_keeps_the_old_version() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let zip = release_zip("1.1.0");
    let mut src = Fake::release(V110, zip.clone(), sums_for(V110, &zip));
    let (_, zip_url, _) = release_files(V110);
    src.files.remove(&zip_url);
    let out = update(&src, &dir, V100);
    assert!(
        matches!(out, Outcome::Failed(V110, ref e) if e.contains("connection reset")),
        "{out:?}"
    );
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

#[test]
fn wrong_checksum_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let zip = release_zip("1.1.0");
    let other = release_zip("tampered");
    let src = Fake::release(V110, zip, sums_for(V110, &other));
    let out = update(&src, &dir, V100);
    assert!(
        matches!(out, Outcome::Failed(_, ref e) if e.contains("mismatch")),
        "{out:?}"
    );
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

#[test]
fn damaged_zip_switches_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    // The checksum matches (the release itself is broken), but the zip is cut in half.
    let mut zip = release_zip("1.1.0");
    zip.truncate(zip.len() / 2);
    let src = Fake::release(V110, zip.clone(), sums_for(V110, &zip));
    let out = update(&src, &dir, V100);
    assert!(
        matches!(out, Outcome::Failed(_, ref e) if e.contains("damaged zip")),
        "{out:?}"
    );
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

#[test]
fn zip_without_the_window_switches_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let zip = zip_of(&[
        ("browser-forge.exe", b"cli"),
        ("browser-forge-launcher.exe", b"l"),
    ]);
    let src = Fake::release(V110, zip.clone(), sums_for(V110, &zip));
    let out = update(&src, &dir, V100);
    assert!(
        matches!(out, Outcome::Failed(_, ref e) if e.contains(GUI_EXE)),
        "{out:?}"
    );
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

#[test]
fn zip_with_paths_outside_is_refused() {
    for evil in ["../evil.exe", "sub/browser-forge-gui.exe", "C:/evil.exe"] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = installed(tmp.path());
        let before = snapshot(&dir);
        let files: Vec<(&str, &[u8])> = vec![
            ("browser-forge.exe", b"cli"),
            ("browser-forge-gui.exe", b"gui"),
            ("browser-forge-launcher.exe", b"l"),
            (evil, b"evil"),
        ];
        let zip = zip_of(&files);
        let src = Fake::release(V110, zip.clone(), sums_for(V110, &zip));
        let out = update(&src, &dir, V100);
        assert!(matches!(out, Outcome::Failed(..)), "{evil}: {out:?}");
        assert_eq!(snapshot(&dir), before, "{evil}");
        only_install_dir(tmp.path());
    }
}

#[test]
fn switch_undoes_everything_when_a_step_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let stage = tmp.path().join("stage");
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join("browser-forge.exe"), "new").unwrap();
    fs::write(stage.join("browser-forge-gui.exe"), "new").unwrap();
    // The third file is not in the stage: its move fails after two files were switched.
    let names: Vec<String> = ["browser-forge.exe", "browser-forge-gui.exe", "missing.exe"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert!(switch(&dir, &stage, &names).is_err());
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn staging_folder_is_next_to_the_installation() {
    let dir = Path::new("C:/Users/u/AppData/Local/Programs/browser-forge");
    assert_eq!(
        staging_dir(dir, V110).unwrap(),
        Path::new("C:/Users/u/AppData/Local/Programs/browser-forge.update-1.1.0")
    );
}

#[test]
fn download_addresses_are_this_repository_over_https() {
    let (zip, zip_url, sums_url) = release_files(V110);
    assert_eq!(zip, "browser-forge-1.1.0-windows-x64.zip");
    assert_eq!(
        zip_url,
        "https://github.com/HolecekProjects/browser-forge/releases/download/v1.1.0/browser-forge-1.1.0-windows-x64.zip"
    );
    assert_eq!(
        sums_url,
        "https://github.com/HolecekProjects/browser-forge/releases/download/v1.1.0/SHA256SUMS"
    );
    // Any other address is refused before a connection is made.
    assert!(GitHub::new()
        .download("https://example.com/browser-forge.zip")
        .unwrap_err()
        .contains("refusing"));
}

#[test]
fn log_time_stamp() {
    assert_eq!(timestamp(0), "1970-01-01 00:00:00");
    assert_eq!(timestamp(1_796_312_400), "2026-12-03 15:40:00");
    assert_eq!(timestamp(951_782_400), "2000-02-29 00:00:00");
}

/// Against the real GitHub (run by hand: `cargo test -p browser-forge-launcher -- --ignored`):
/// downloads release 1.0.0, checks its SHA-256 and unpacks it. 1.0.0 predates the launcher, so
/// the switch is refused and nothing changes; everything up to that point ran for real.
#[test]
#[ignore = "needs the internet"]
fn real_release_is_downloaded_and_checked() {
    struct Pinned(GitHub);
    impl Source for Pinned {
        fn latest_tag(&self) -> Result<String, String> {
            Ok("v1.0.0".into())
        }
        fn download(&self, url: &str) -> Result<Vec<u8>, String> {
            self.0.download(url)
        }
    }
    assert!(GitHub::new().latest_tag().unwrap().starts_with('v'));
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let out = update(&Pinned(GitHub::new()), &dir, Version(0, 9, 0));
    assert!(
        matches!(out, Outcome::Failed(V100, ref e) if e.contains("no browser-forge-launcher.exe")),
        "{out:?}"
    );
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

/// A source whose first `fail_first` downloads of every address break off, like a connection that
/// the server resets.
struct Flaky {
    inner: Fake,
    fail_first: u32,
    calls: RefCell<HashMap<String, u32>>,
}

impl Source for Flaky {
    fn latest_tag(&self) -> Result<String, String> {
        self.inner.latest_tag()
    }
    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        let n = {
            let mut c = self.calls.borrow_mut();
            let n = c.entry(url.to_string()).or_insert(0);
            *n += 1;
            *n
        };
        if n <= self.fail_first {
            return Err("os error 10054".to_string());
        }
        self.inner.download(url)
    }
}

fn flaky(zip: &[u8], sums: String, fail_first: u32) -> Flaky {
    Flaky {
        inner: Fake::release(V110, zip.to_vec(), sums),
        fail_first,
        calls: RefCell::new(HashMap::new()),
    }
}

const QUICK: Retry = Retry {
    extra_attempts: 2,
    pause: std::time::Duration::ZERO,
};

#[test]
fn default_retry_is_two_more_tries() {
    assert_eq!(Retry::default().extra_attempts, 2);
    assert!(!Retry::default().pause.is_zero());
    assert_eq!(Retry::NONE.extra_attempts, 0);
}

#[test]
fn failed_download_is_tried_again_and_the_checksum_is_logged() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let zip = release_zip("1.1.0");
    let src = flaky(&zip, sums_for(V110, &zip), 2);
    let mut lines: Vec<String> = Vec::new();
    let out = update_logged(&src, &dir, V100, QUICK, &mut |l| lines.push(l.to_string()));
    assert_eq!(out, Outcome::Updated(V110), "{lines:?}");
    // SHA256SUMS and the zip each failed twice and worked on the third try.
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(
        lines[0].contains("SHA256SUMS") && lines[0].contains("try 1 of 3"),
        "{lines:?}"
    );
    assert!(lines[1].contains("try 2 of 3"), "{lines:?}");
    assert!(
        lines[2].contains(".zip") && lines[2].contains("try 1 of 3"),
        "{lines:?}"
    );
    assert_eq!(
        lines[4],
        format!("SHA-256 verified {}", sha256_hex(&zip)),
        "{lines:?}"
    );
    assert_eq!(
        fs::read_to_string(dir.join("browser-forge-gui.exe")).unwrap(),
        "gui 1.1.0"
    );
    only_install_dir(tmp.path());
}

#[test]
fn download_that_keeps_failing_stops_after_three_tries_and_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let zip = release_zip("1.1.0");
    let src = flaky(&zip, sums_for(V110, &zip), 99);
    let mut lines: Vec<String> = Vec::new();
    let out = update_logged(&src, &dir, V100, QUICK, &mut |l| lines.push(l.to_string()));
    assert!(
        matches!(out, Outcome::Failed(V110, ref e) if e.contains("10054")),
        "{out:?}"
    );
    let (_, _, sums_url) = release_files(V110);
    assert_eq!(src.calls.borrow()[&sums_url], 3);
    assert_eq!(src.calls.borrow().len(), 1, "the zip is not asked for");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("SHA-256 verified")));
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}

#[test]
fn single_try_without_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let zip = release_zip("1.1.0");
    let src = flaky(&zip, sums_for(V110, &zip), 1);
    assert!(matches!(update(&src, &dir, V100), Outcome::Failed(..)));
    let (_, _, sums_url) = release_files(V110);
    assert_eq!(src.calls.borrow()[&sums_url], 1);
}

#[test]
fn wrong_checksum_is_not_retried_and_not_logged_as_verified() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = installed(tmp.path());
    let before = snapshot(&dir);
    let zip = release_zip("1.1.0");
    let other = release_zip("tampered");
    let src = flaky(&zip, sums_for(V110, &other), 0);
    let mut lines: Vec<String> = Vec::new();
    let out = update_logged(&src, &dir, V100, QUICK, &mut |l| lines.push(l.to_string()));
    assert!(
        matches!(out, Outcome::Failed(_, ref e) if e.contains("mismatch")),
        "{out:?}"
    );
    assert!(lines.is_empty(), "{lines:?}");
    assert!(src.calls.borrow().values().all(|n| *n == 1));
    assert_eq!(snapshot(&dir), before);
    only_install_dir(tmp.path());
}
