//! `export` and `import` end to end, with a mock registry. Nothing touches the real machine.

use adapters::apply::MockBackend;
use browser_forge_cli::run_with;
use detect::testing::FakeSystem;
use std::io::Cursor;

const EXE: &str = r"C:\Users\tester\AppData\Local\Chromium\Application\chrome.exe";
const PROFILE: &str = r"C:\Users\tester\browser-forge.yaml";

fn machine() -> FakeSystem {
    FakeSystem::windows().file(EXE, "")
}

fn machine_with(profile: &str) -> FakeSystem {
    machine().file(PROFILE, profile)
}

fn cli(
    args: &[&str],
    sys: &FakeSystem,
    backend: &mut MockBackend,
    input: &str,
) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut argv = vec!["browser-forge"];
    argv.extend_from_slice(args);
    let mut stdin = Cursor::new(input.as_bytes().to_vec());
    let code = run_with(argv, sys, backend, &mut stdin, false, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// Chromium with the `minimal` preset applied, and what `export` prints for it.
fn applied_and_exported() -> (MockBackend, String) {
    let mut b = MockBackend::new();
    let (code, _, err) = cli(
        &[
            "apply",
            "--preset",
            "minimal",
            "--browser",
            "chromium",
            "--yes",
        ],
        &machine(),
        &mut b,
        "",
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = cli(&["export"], &machine(), &mut b, "");
    assert_eq!(code, 0, "{err}");
    (b, out)
}

#[test]
fn export_lists_the_applied_features_and_reads_only() {
    let (mut b, yaml) = applied_and_exported();
    assert!(yaml.starts_with("# browser-forge profile"), "{yaml}");
    assert!(yaml.contains("version: 1"), "{yaml}");
    assert!(yaml.contains("chromium:"), "{yaml}");
    assert!(yaml.contains("preset: none"), "{yaml}");
    assert!(yaml.contains("enable:"), "{yaml}");
    let before = b.events().len();
    let (code, again, _) = cli(&["export"], &machine(), &mut b, "");
    assert_eq!((code, again), (0, yaml.clone()));
    assert_eq!(b.events().len(), before, "export wrote nothing");
    // Only the browsers asked for.
    let (_, none, _) = cli(&["export", "--browser", "edge"], &machine(), &mut b, "");
    assert!(!none.contains("chromium:"), "{none}");
}

#[test]
fn an_exported_profile_applies_the_same_settings_again() {
    let (a, yaml) = applied_and_exported();
    let want = a.registry.snapshot();
    // A fresh machine: import shows the plan first and writes nothing.
    let mut b = MockBackend::new();
    let sys = machine_with(&yaml);
    let (code, out, err) = cli(&["import", PROFILE], &sys, &mut b, "");
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("=== import: chromium (plan only) ==="),
        "{out}"
    );
    assert!(out.contains("DRY RUN"), "{out}");
    assert!(b.events().is_empty(), "{:?}", b.events());
    // Without --yes it asks, like apply does, and a "no" writes nothing.
    let mut c = MockBackend::new();
    let (_, out, _) = cli(&["import", PROFILE, "--apply"], &sys, &mut c, "n\n");
    assert!(c.registry.snapshot() != want, "{out}");
    // With --apply --yes it writes what the first machine has.
    let (code, out, err) = cli(&["import", PROFILE, "--apply", "--yes"], &sys, &mut b, "");
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(b.registry.snapshot(), want);
}

#[test]
fn a_profile_cannot_carry_permissions_or_unknown_things() {
    let cases = [
        // Unknown keys (also: no way to put a confirmation or a flag in the file).
        ("version: 1\nbrowsers:\n  chromium:\n    yes: true\n", "yes"),
        ("version: 1\nyes: true\nbrowsers: {}\n", "yes"),
        // Unknown feature, browser, preset, parameter.
        (
            "version: 1\nbrowsers:\n  chromium:\n    enable: ['--yes']\n",
            "unknown feature '--yes'",
        ),
        ("version: 1\nbrowsers:\n  netscape: {}\n", "unknown browser"),
        (
            "version: 1\nbrowsers:\n  chromium:\n    preset: wild\n",
            "unknown preset",
        ),
        (
            "version: 1\nbrowsers:\n  chromium:\n    params: { nope.param: x }\n",
            "names no feature",
        ),
        // Wrong version.
        ("version: 2\nbrowsers: {}\n", "not understood"),
        ("just text", "not a browser-forge profile"),
    ];
    for (text, want) in cases {
        let mut b = MockBackend::new();
        let (code, out, err) = cli(
            &["import", PROFILE, "--apply", "--yes"],
            &machine_with(text),
            &mut b,
            "",
        );
        assert_eq!(code, 1, "{text}: {out}");
        assert!(err.contains(want), "{text}: {err}");
        assert!(b.events().is_empty(), "{text}: nothing was written");
    }
    // A missing file.
    let mut b = MockBackend::new();
    let (code, _, err) = cli(&["import", PROFILE], &machine(), &mut b, "");
    assert_eq!(code, 1);
    assert!(err.contains("browser-forge.yaml"), "{err}");
}

#[test]
fn a_parameter_value_that_looks_like_an_option_stays_a_value() {
    let mut b = MockBackend::new();
    let text = "version: 1\nbrowsers:\n  chromium:\n    enable: [app.custom-name]\n    params:\n      app.custom-name.name: '--yes'\n";
    let (code, out, err) = cli(&["import", PROFILE], &machine_with(text), &mut b, "");
    assert_eq!(code, 0, "{out}{err}");
    assert!(b.events().is_empty());
}

#[test]
fn the_dangerous_flags_come_from_the_command_line_only() {
    // Chrome in the profile, no flag on the command line: refused before anything is shown.
    let text = "version: 1\nbrowsers:\n  chrome:\n    enable: [look.dark-mode]\n";
    let sys = FakeSystem::windows()
        .file(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "")
        .file(PROFILE, text);
    let mut b = MockBackend::new();
    let (_, out, _) = cli(&["import", PROFILE, "--apply", "--yes"], &sys, &mut b, "");
    assert!(out.contains("i-know-chrome-is-my-daily-browser"), "{out}");
    assert!(b.events().is_empty());
}
