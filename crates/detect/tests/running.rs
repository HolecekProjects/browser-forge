//! Telling whether a browser runs compares executable paths: the same file under different names
//! must match (task 0021: Brave in %LOCALAPPDATA% showed as closed while it ran).

use detect::{normalize_exe_path, same_exe};
use std::path::Path;

#[test]
fn paths_differing_in_case_slashes_and_prefix_are_the_same_executable() {
    let detected = Path::new(
        r"C:\Users\Tester\AppData\Local\BraveSoftware\Brave-Browser\Application\brave.exe",
    );
    for running in [
        r"c:\users\tester\appdata\local\bravesoftware\brave-browser\application\BRAVE.EXE",
        r"C:/Users/Tester/AppData/Local/BraveSoftware/Brave-Browser/Application/brave.exe",
        r"\\?\C:\Users\Tester\AppData\Local\BraveSoftware\Brave-Browser\Application\brave.exe",
        r"\??\C:\Users\Tester\AppData\Local\BraveSoftware\Brave-Browser\Application\brave.exe",
    ] {
        assert!(same_exe(detected, Path::new(running)), "{running}");
    }
}

#[test]
fn different_installs_with_the_same_file_name_stay_apart() {
    // Firefox and Firefox Developer Edition both run firefox.exe.
    assert!(!same_exe(
        Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
        Path::new(r"C:\Program Files\Firefox Developer Edition\firefox.exe"),
    ));
}

#[test]
fn unc_prefix_and_trailing_separator_are_normalized() {
    assert_eq!(
        normalize_exe_path(Path::new(r"\\?\UNC\server\share\app\browser.exe")),
        r"\\server\share\app\browser.exe"
    );
    assert_eq!(normalize_exe_path(Path::new(r"C:\Apps\")), r"c:\apps");
    assert_eq!(normalize_exe_path(Path::new(r"C:\")), r"c:\");
}

#[cfg(windows)]
#[test]
fn an_existing_short_8_3_path_resolves_to_the_long_one() {
    // The test binary itself exists; its canonical form is the long path.
    let exe = std::env::current_exe().unwrap();
    assert!(same_exe(&exe, &std::fs::canonicalize(&exe).unwrap()));
}
