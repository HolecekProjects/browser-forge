//! Golden (snapshot) tests: the exact output of
//! `plan --preset balanced --browser chrome --dry-run` on a fake, fixed machine.
//!
//! The expected text lives in `tests/golden/` and is only *read* here. When the output changes on
//! purpose, a failing test prints the new text between `BEGIN ACTUAL` / `END ACTUAL`; review it and
//! replace the golden file by hand.

use browser_forge_cli::run;
use detect::testing::FakeSystem;
use std::path::Path;

fn machine() -> FakeSystem {
    let app = r"C:\Program Files\Google\Chrome\Application";
    let data = r"C:\Users\tester\AppData\Local\Google\Chrome\User Data";
    FakeSystem::windows()
        .file(&format!(r"{app}\chrome.exe"), "")
        .dir(&format!(r"{app}\130.0.6723.92"))
        .file(
            &format!(r"{data}\Local State"),
            r#"{"profile":{"last_used":"Default","info_cache":{"Default":{"name":"Me"}}}}"#,
        )
        .dir(&format!(r"{data}\Default"))
}

fn output(extra: &[&str]) -> String {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut argv = vec![
        "browser-forge",
        "plan",
        "--preset",
        "balanced",
        "--browser",
        "chrome",
        "--dry-run",
    ];
    argv.extend_from_slice(extra);
    assert_eq!(
        run(argv, &machine(), &mut out, &mut err),
        0,
        "{}",
        String::from_utf8_lossy(&err)
    );
    String::from_utf8(out).unwrap().replace("\r\n", "\n")
}

#[track_caller]
fn assert_golden(file: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(file);
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        expected == actual,
        "{file} differs from the golden file {}\n----BEGIN ACTUAL----\n{actual}----END ACTUAL----",
        path.display()
    );
}

#[test]
fn plan_balanced_chrome_dry_run() {
    assert_golden("plan_balanced_chrome.txt", &output(&[]));
}

#[test]
fn plan_balanced_chrome_as_reg_file() {
    assert_golden("plan_balanced_chrome.reg", &output(&["--reg"]));
}

fn edge_machine() -> FakeSystem {
    let app = r"C:\Program Files (x86)\Microsoft\Edge\Application";
    FakeSystem::windows()
        .file(&format!(r"{app}\msedge.exe"), "")
        .dir(&format!(r"{app}\158.0.4370.33"))
}

fn edge_output() -> String {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let argv = [
        "browser-forge",
        "plan",
        "--preset",
        "minimal",
        "--browser",
        "edge",
        "--dry-run",
    ];
    assert_eq!(
        run(argv, &edge_machine(), &mut out, &mut err),
        0,
        "{}",
        String::from_utf8_lossy(&err)
    );
    String::from_utf8(out).unwrap().replace("\r\n", "\n")
}

#[test]
fn plan_minimal_edge_dry_run() {
    assert_golden("plan_minimal_edge.txt", &edge_output());
}

#[test]
fn the_edge_plan_has_none_of_the_policies_edge_does_not_know() {
    let text = edge_output();
    for name in [
        "BrowserLabsEnabled",
        "HideWebStoreIcon",
        "HistoryClustersVisible",
        "PromotionsEnabled",
        "ShowAppsShortcutInBookmarkBar",
        // Not defined for Windows in the Edge ADMX (found via edge://policy).
        "EdgeCopilotEnabled",
        "NTPContentSuggestionsEnabled",
    ] {
        assert!(
            !text.contains(&format!(" {name} =")),
            "{name} is in the Edge plan:\n{text}"
        );
    }
    assert!(
        text.contains("CopilotPageContext = false"),
        "Edge's own policies are still planned"
    );
    assert!(
        text.contains("ShowRecommendationsEnabled = false"),
        "and so are the Edge replacements of PromotionsEnabled"
    );
    assert!(
        text.contains("not available in this browser"),
        "the gap is reported"
    );
}
