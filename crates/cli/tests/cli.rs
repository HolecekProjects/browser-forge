//! End-to-end CLI behaviour on an in-memory machine.

use browser_forge_cli::run;
use detect::testing::FakeSystem;
use detect::Hive;
use serde_json::Value;

const PF: &str = r"C:\Program Files";
const CHROME_KEY: &str = r"SOFTWARE\Policies\Google\Chrome";

fn cli(args: &[&str], sys: &FakeSystem) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut argv = vec!["browser-forge"];
    argv.extend_from_slice(args);
    let code = run(argv, sys, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn machine_with_chrome() -> FakeSystem {
    let app = format!(r"{PF}\Google\Chrome\Application");
    let data = r"C:\Users\tester\AppData\Local\Google\Chrome\User Data";
    FakeSystem::windows()
        .file(&format!(r"{app}\chrome.exe"), "")
        .dir(&format!(r"{app}\130.0.6723.92"))
        .file(&format!(r"{data}\Local State"), r#"{"profile":{"last_used":"Default","info_cache":{"Default":{"name":"Me"},"Profile 1":{"name":"Work"}}}}"#)
        .dir(&format!(r"{data}\Default"))
        .dir(&format!(r"{data}\Profile 1"))
}

fn machine_with_firefox() -> FakeSystem {
    let ff = format!(r"{PF}\Mozilla Firefox");
    let root = r"C:\Users\tester\AppData\Roaming\Mozilla\Firefox";
    let profile = format!(r"{root}\Profiles\abc.default-release");
    FakeSystem::windows()
        .file(&format!(r"{ff}\firefox.exe"), "")
        .file(&format!(r"{ff}\application.ini"), "[App]\nVersion=131.0\n")
        .file(&format!(r"{root}\profiles.ini"), "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n")
        .file(&format!(r"{profile}\user.js"), "user_pref(\"browser.ml.chat.enabled\", true);\n")
}

#[test]
fn validate_the_real_catalog() {
    let (code, out, _) = cli(&["validate"], &FakeSystem::new());
    assert_eq!(code, 0);
    assert!(out.starts_with("OK: "), "{out}");
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog");
    assert_eq!(
        cli(&["--catalog", dir, "validate"], &FakeSystem::new()).0,
        0,
        "the catalog on disk validates too"
    );
}

#[test]
fn a_missing_catalog_directory_is_an_error() {
    let (code, _, err) = cli(
        &["--catalog", r"Z:\definitely\missing", "validate"],
        &FakeSystem::new(),
    );
    assert_eq!(code, 1);
    assert!(err.starts_with("error: "), "{err}");
}

#[test]
fn list_shows_installed_browsers_and_profiles() {
    let (code, out, _) = cli(&["list"], &machine_with_chrome());
    assert_eq!(code, 0);
    assert!(
        out.contains("Google Chrome")
            && out.contains("130.0.6723.92")
            && out.contains("machine-wide"),
        "{out}"
    );
    assert!(
        out.contains("Default (Me)*") && out.contains("Profile 1 (Work)"),
        "{out}"
    );
    assert!(out.contains("Presets: minimal, balanced"), "{out}");
    assert!(out.contains("Supported, not detected:") && out.contains("edge"));
    assert!(
        cli(&["detect"], &machine_with_chrome()).1 == out,
        "detect is an alias of list"
    );
}

#[test]
fn list_json_is_valid() {
    let (_, out, _) = cli(&["list", "--json"], &machine_with_chrome());
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["installed"][0]["id"], "chrome");
    assert_eq!(v["installed"][0]["scope"], "machine");
    assert!(v["catalog"]["features"].as_u64().unwrap() >= 197);
}

#[test]
fn plan_requires_dry_run() {
    let (code, out, err) = cli(
        &["plan", "--preset", "balanced", "--browser", "chrome"],
        &machine_with_chrome(),
    );
    assert_eq!(code, 1);
    assert!(out.is_empty(), "no plan is printed, nothing is done");
    assert!(
        err.contains("not implemented") && err.contains("--dry-run"),
        "{err}"
    );
}

#[test]
fn plan_balanced_for_chrome_dry_run() {
    let (code, out, err) = cli(
        &[
            "plan",
            "--preset",
            "balanced",
            "--browser",
            "chrome",
            "--dry-run",
        ],
        &machine_with_chrome(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("DRY RUN: nothing is written"), "{out}");
    assert!(
        out.contains(
            r"target: HKLM\SOFTWARE\Policies\Google\Chrome, mandatory  (needs administrator)"
        ),
        "{out}"
    );
    assert!(out.contains("+ GeminiSettings = 1"), "{out}");
    assert!(out.contains("summary: ") && out.contains("to add"), "{out}");
    // The only warning: Windows honours MetricsReportingEnabled on managed computers only.
    let warnings: Vec<&str> = out.lines().filter(|l| l.contains("WARNING")).collect();
    assert!(
        warnings
            .iter()
            .all(|l| l.contains("MetricsReportingEnabled") && l.contains("domain")),
        "{out}"
    );
}

#[test]
fn user_scope_targets_hkcu_without_admin() {
    let (_, out, _) = cli(
        &[
            "plan",
            "--preset",
            "balanced",
            "--browser",
            "chrome",
            "--scope",
            "user",
            "--dry-run",
        ],
        &machine_with_chrome(),
    );
    assert!(
        out.contains(r"target: HKCU\SOFTWARE\Policies\Google\Chrome, mandatory")
            && !out.contains("needs administrator"),
        "{out}"
    );
}

#[test]
fn existing_policies_are_merged_not_overwritten() {
    let sys = machine_with_chrome()
        .reg_dword(Hive::LocalMachine, CHROME_KEY, "GeminiSettings", 0)
        .reg_dword(Hive::CurrentUser, CHROME_KEY, "GeminiActOnWebSettings", 0);
    let (_, out, _) = cli(
        &[
            "plan",
            "--preset",
            "balanced",
            "--browser",
            "chrome",
            "--dry-run",
        ],
        &sys,
    );
    assert!(
        out.contains("! GeminiSettings = 1") && out.contains("[existing: 0]"),
        "{out}"
    );
    assert!(
        out.contains("WARNING: existing value won: HKLM mandatory GeminiSettings = 0"),
        "{out}"
    );
    assert!(
        out.contains("GeminiActOnWebSettings is also set in HKCU mandatory = 0"),
        "{out}"
    );
    assert!(
        !out.contains("WARNING: existing value won: HKLM mandatory GeminiActOnWebSettings"),
        "different hive is information only"
    );
}

#[test]
fn plan_json_and_reg_output() {
    let args = [
        "plan",
        "--preset",
        "balanced",
        "--browser",
        "chrome",
        "--dry-run",
    ];
    let (_, out, _) = cli(&[&args[..], &["--json"]].concat(), &machine_with_chrome());
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["plan"]["browsers"][0]["browser"], "chrome");
    assert!(v["registry"]["chrome"]
        .as_array()
        .is_some_and(|a| a.len() > 20));

    let (_, reg, _) = cli(&[&args[..], &["--reg"]].concat(), &machine_with_chrome());
    assert!(reg.starts_with("; Google Chrome ("), "{reg}");
    assert!(
        reg.contains("Windows Registry Editor Version 5.00\r\n")
            && reg.contains(r"[HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Google\Chrome]")
    );
}

#[test]
fn plan_defaults_to_every_detected_browser() {
    let sys = machine_with_chrome().file(
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "",
    );
    let (code, out, _) = cli(&["plan", "--preset", "minimal", "--dry-run"], &sys);
    assert_eq!(code, 0);
    assert!(
        out.contains("== Google Chrome") && out.contains("== Microsoft Edge"),
        "{out}"
    );
}

#[test]
fn firefox_plans_policies_json_and_user_js() {
    let (code, out, err) = cli(
        &[
            "plan",
            "--preset",
            "balanced",
            "--browser",
            "firefox",
            "--dry-run",
        ],
        &machine_with_firefox(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(r"policies.json  (needs administrator)"),
        "{out}"
    );
    assert!(
        out.contains("user.js, profile abc.default-release (default-release)"),
        "{out}"
    );
    assert!(
        out.contains("! browser.ml.chat.enabled = false") && out.contains("[existing: true]"),
        "the user's own value is kept"
    );
    assert!(
        out.contains("existing value won: user.js (outside the managed block)"),
        "{out}"
    );
}

#[test]
fn a_browser_that_is_not_installed_still_plans_with_a_warning() {
    let (code, out, _) = cli(
        &[
            "plan",
            "--preset",
            "minimal",
            "--browser",
            "edge",
            "--dry-run",
        ],
        &FakeSystem::windows(),
    );
    assert_eq!(code, 0);
    assert!(out.contains("WARNING: browser not detected"), "{out}");
}

#[test]
fn argument_errors() {
    let sys = machine_with_chrome();
    let (code, _, err) = cli(
        &[
            "plan",
            "--preset",
            "balanced",
            "--browser",
            "netscape",
            "--dry-run",
        ],
        &sys,
    );
    assert_eq!(
        (code, err.contains("unknown browser 'netscape'")),
        (1, true),
        "{err}"
    );
    let (code, _, err) = cli(
        &[
            "plan",
            "--preset",
            "nope",
            "--browser",
            "chrome",
            "--dry-run",
        ],
        &sys,
    );
    assert_eq!((code, err.contains("unknown preset")), (1, true), "{err}");
    let (code, _, err) = cli(
        &["plan", "--preset", "balanced", "--dry-run"],
        &FakeSystem::windows(),
    );
    assert_eq!(
        (code, err.contains("no browsers detected")),
        (1, true),
        "{err}"
    );
    assert_eq!(
        cli(&["plan", "--dry-run"], &sys).0,
        2,
        "--preset is required"
    );
    assert_eq!(cli(&["--help"], &sys).0, 0);
    assert_eq!(cli(&["bogus"], &sys).0, 2);
}

#[test]
fn enable_and_disable_adjust_the_selection() {
    let base = [
        "plan",
        "--preset",
        "minimal",
        "--browser",
        "chrome",
        "--dry-run",
    ];
    let (_, with_ai, _) = cli(&base, &machine_with_chrome());
    assert!(with_ai.contains("GeminiSettings"));
    let (_, without, _) = cli(
        &[&base[..], &["--disable", "ai.assistant"]].concat(),
        &machine_with_chrome(),
    );
    assert!(!without.contains("GeminiSettings ="), "{without}");
    let (code, _, err) = cli(
        &[&base[..], &["--enable", "no.such"]].concat(),
        &machine_with_chrome(),
    );
    assert_eq!((code, err.contains("unknown feature")), (1, true));
}
