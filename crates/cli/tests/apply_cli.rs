//! `apply`, `revert` and `history` end to end, with a mock registry. Nothing touches the real
//! machine.

use adapters::apply::{MockBackend, RawValue};
use browser_forge_cli::{run, run_with};
use detect::testing::FakeSystem;
use std::io::Cursor;

const KEY: &str = r"software\policies\chromium";

fn chromium_machine() -> FakeSystem {
    FakeSystem::windows().file(
        r"C:\Users\tester\AppData\Local\Chromium\Application\chrome.exe",
        "",
    )
}

fn cli(
    args: &[&str],
    sys: &FakeSystem,
    backend: &mut MockBackend,
    input: &str,
    interactive: bool,
) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut argv = vec!["browser-forge"];
    argv.extend_from_slice(args);
    let mut stdin = Cursor::new(input.as_bytes().to_vec());
    let code = run_with(
        argv,
        sys,
        backend,
        &mut stdin,
        interactive,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn backend() -> MockBackend {
    let mut b = MockBackend::new();
    b.registry.seed_value(
        r"SOFTWARE\Policies\Google\Chrome",
        "ShowHomeButton",
        RawValue::Dword(1),
    );
    b
}

const APPLY: [&str; 5] = ["apply", "--preset", "minimal", "--browser", "chromium"];

#[test]
fn only_the_listed_browsers_are_accepted() {
    for id in ["ungoogled-chromium", "firefox-nightly", "firefox-esr"] {
        let mut b = backend();
        let (code, out, err) = cli(
            &["apply", "--preset", "minimal", "--browser", id, "--yes"],
            &chromium_machine(),
            &mut b,
            "",
            false,
        );
        assert_eq!(code, 1, "{id}");
        assert!(
            err.contains(&format!("{id}: not supported yet (zatím nepodporováno)")),
            "{err}"
        );
        assert!(
            out.is_empty() && b.events().is_empty(),
            "{id}: no plan shown, nothing written"
        );
    }
    let mut b = backend();
    let (code, _, err) = cli(
        &[
            "apply",
            "--preset",
            "minimal",
            "--browser",
            "chromium,firefox-nightly",
            "--yes",
        ],
        &chromium_machine(),
        &mut b,
        "",
        false,
    );
    assert!(
        code == 1 && err.contains("firefox-nightly: not supported yet"),
        "a list containing another browser is refused as a whole"
    );
    let (code, _, err) = cli(
        &["apply", "--preset", "minimal", "--yes"],
        &chromium_machine(),
        &mut b,
        "",
        false,
    );
    assert!(code == 1 && err.contains("apply needs --browser"), "{err}");
    let (code, _, err) = cli(
        &[
            "apply",
            "--preset",
            "minimal",
            "--browser",
            "netscape",
            "--yes",
        ],
        &chromium_machine(),
        &mut b,
        "",
        false,
    );
    assert!(code == 1 && err.contains("unknown browser"), "{err}");
}

#[test]
fn administrator_rights_are_checked_first() {
    let mut b = backend();
    b.elevated = false;
    let (code, out, err) = cli(
        &[&APPLY[..], &["--yes"]].concat(),
        &chromium_machine(),
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1);
    assert!(
        err.contains("administrator rights are required") && err.contains("Run as administrator"),
        "{err}"
    );
    assert!(out.is_empty() && b.events().is_empty());
    let (code, _, err) = cli(
        &["revert", "--all", "--yes"],
        &chromium_machine(),
        &mut b,
        "",
        false,
    );
    assert!(code == 1 && err.contains("administrator"), "{err}");

    // The plain `run` entry point has a backend that can never write.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let argv = [&["browser-forge"][..], &APPLY[..], &["--yes"]].concat();
    assert_eq!(run(argv, &chromium_machine(), &mut out, &mut err), 1);
    assert!(String::from_utf8(err).unwrap().contains("administrator"));
}

#[test]
fn confirmation_is_required_after_the_plan_is_shown() {
    let mut b = backend();
    let (code, out, err) = cli(&APPLY, &chromium_machine(), &mut b, "", false);
    assert_eq!(code, 1);
    assert!(
        out.contains("Plan: preset 'minimal'")
            && out.contains("it is written only after you confirm"),
        "{out}"
    );
    assert!(!out.contains("DRY RUN"), "this is not a dry run");
    assert!(
        err.contains("pass --yes") && err.contains("not running in an interactive terminal"),
        "{err}"
    );
    assert!(b.events().is_empty());

    let (code, out, err) = cli(&APPLY, &chromium_machine(), &mut b, "no\n", true);
    assert_eq!(code, 1);
    assert!(out.contains("Type 'yes' to continue: "), "{out}");
    assert!(err.contains("aborted: nothing was changed"), "{err}");
    assert!(b.events().is_empty());
    let (code, _, _) = cli(&APPLY, &chromium_machine(), &mut b, "\n", true);
    assert_eq!(code, 1, "an empty answer is not a yes");
    assert!(b.events().is_empty());
}

#[test]
fn chromium_must_be_installed() {
    let mut b = backend();
    let (code, _, err) = cli(
        &[&APPLY[..], &["--yes"]].concat(),
        &FakeSystem::windows(),
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1);
    assert!(err.contains("not installed on this machine"), "{err}");
    assert!(b.events().is_empty());
}

#[test]
fn apply_history_revert_round_trip() {
    let sys = chromium_machine();
    let mut b = backend();
    let original = b.registry.snapshot();

    let (code, out, err) = cli(&APPLY, &sys, &mut b, "yes\n", true);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("target: HKLM\\SOFTWARE\\Policies\\Chromium, mandatory"),
        "{out}"
    );
    assert!(
        out.contains("This will write ") && out.contains("Managed by your organization"),
        "{out}"
    );
    assert!(out.contains("Type 'yes' to continue: "));
    assert!(
        out.contains("Wrote ")
            && out.contains("Backup: memory:backup-")
            && out.contains("State:  memory:state.json"),
        "{out}"
    );
    assert!(
        out.contains("Undo:   browser-forge revert --browser chromium"),
        "{out}"
    );
    let written = b.registry.snapshot();
    assert_ne!(written, original);
    assert!(written[KEY].contains_key("devtoolsgenaisettings"));
    assert_eq!(b.storage.backups.len(), 1);

    let (code, out, _) = cli(&["history"], &sys, &mut b, "", false);
    assert_eq!(code, 0);
    assert!(out.contains("applied") && out.contains(r"HKLM\SOFTWARE\Policies\Chromium\DevToolsGenAiSettings: (absent) -> dword 2  [ai.devtools]"), "{out}");
    let (_, json, _) = cli(&["history", "--json"], &sys, &mut b, "", false);
    assert!(
        serde_json::from_str::<serde_json::Value>(&json).unwrap()["records"]
            .as_array()
            .unwrap()
            .len()
            > 5
    );

    let (code, out, err) = cli(&["revert", "--all"], &sys, &mut b, "all\n", true);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("Will restore ") && out.contains("dword 2 -> (absent)"),
        "{out}"
    );
    assert!(
        out.contains("removed 1 key(s) created by Browser Forge"),
        "{out}"
    );
    assert_eq!(
        b.registry.snapshot(),
        original,
        "registry is back to what it was"
    );

    let (code, out, _) = cli(&["revert", "--all", "--yes"], &sys, &mut b, "", false);
    assert!(code == 0 && out.contains("Nothing to revert"), "{out}");
    let (_, out, _) = cli(&["history"], &sys, &mut b, "", false);
    assert!(
        out.contains("reverted") && !out.contains("applied"),
        "{out}"
    );
}

#[test]
fn applying_twice_is_harmless() {
    let sys = chromium_machine();
    let mut b = backend();
    assert_eq!(
        cli(&[&APPLY[..], &["--yes"]].concat(), &sys, &mut b, "", false).0,
        0
    );
    let after_first = b.registry.snapshot();
    let events = b.events().len();
    let (code, out, _) = cli(&[&APPLY[..], &["--yes"]].concat(), &sys, &mut b, "", false);
    assert_eq!(code, 0);
    assert!(out.contains("Wrote 0 value(s)"), "{out}");
    assert_eq!(b.registry.snapshot(), after_first);
    assert_eq!(b.events().len(), events);
}

#[test]
fn revert_needs_a_selector_and_can_target_a_feature() {
    let sys = chromium_machine();
    let mut b = backend();
    cli(&[&APPLY[..], &["--yes"]].concat(), &sys, &mut b, "", false);
    let (code, _, err) = cli(&["revert", "--yes"], &sys, &mut b, "", false);
    assert!(code == 1 && err.contains("name what to revert"), "{err}");

    let (code, out, _) = cli(
        &["revert", "--feature", "ai.devtools", "--yes"],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0, "{out}");
    let snap = b.registry.snapshot();
    assert!(
        !snap[KEY].contains_key("devtoolsgenaisettings"),
        "the feature's policies are gone"
    );
    assert!(
        snap[KEY].contains_key("promotionsenabled"),
        "other features stay"
    );
}

#[test]
fn revert_asks_before_restoring_and_reports_foreign_changes() {
    let sys = chromium_machine();
    let mut b = backend();
    cli(&[&APPLY[..], &["--yes"]].concat(), &sys, &mut b, "", false);
    let (code, _, err) = cli(&["revert", "--all"], &sys, &mut b, "", false);
    assert!(
        code == 1 && err.contains("needs --i-know-this-reverts-everything"),
        "{err}"
    );
    let (code, _, err) = cli(&["revert", "--all"], &sys, &mut b, "nope\n", true);
    assert!(code == 1 && err.contains("aborted"), "{err}");
    assert!(
        b.registry.snapshot()[KEY].contains_key("devtoolsgenaisettings"),
        "still applied after refusals"
    );

    b.registry.seed_value(
        r"SOFTWARE\Policies\Chromium",
        "DevToolsGenAiSettings",
        RawValue::Dword(42),
    );
    let (code, out, _) = cli(
        &[
            "revert",
            "--all",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(
        code, 1,
        "a left-over value is reported through the exit code"
    );
    assert!(
        out.contains(
            r"WARNING: HKLM\SOFTWARE\Policies\Chromium\DevToolsGenAiSettings was changed after the apply"
        ),
        "{out}"
    );
    assert_eq!(
        b.registry.snapshot()[KEY]["devtoolsgenaisettings"],
        RawValue::Dword(42)
    );
}

/// Every browser that may be written: id, where its executable is, its policy key (lower-case).
const BROWSERS: [(&str, &str, &str); 4] = [
    (
        "chromium",
        r"C:\Users\tester\AppData\Local\Chromium\Application\chrome.exe",
        r"software\policies\chromium",
    ),
    (
        "edge",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"software\policies\microsoft\edge",
    ),
    (
        "brave",
        r"C:\Users\tester\AppData\Local\BraveSoftware\Brave-Browser\Application\brave.exe",
        r"software\policies\bravesoftware\brave",
    ),
    (
        "chrome",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"software\policies\google\chrome",
    ),
];

#[test]
fn every_writable_browser_goes_through_the_whole_cli() {
    for (id, exe, key) in BROWSERS {
        let sys = FakeSystem::windows().file(exe, "");
        let mut b = backend();
        b.registry.seed_value(
            r"SOFTWARE\Policies\Microsoft",
            "SomethingElse",
            RawValue::Dword(3),
        );
        let original = b.registry.snapshot();

        let flag: &[&str] = if id == "chrome" {
            &[adapters::apply::CHROME_FLAG]
        } else {
            &[]
        };
        let (code, out, err) = cli(
            &[&["apply", "--preset", "minimal", "--browser", id][..], flag].concat(),
            &sys,
            &mut b,
            "yes\n",
            true,
        );
        assert_eq!(code, 0, "{id}: {err}\n{out}");
        assert!(
            out.contains("Type 'yes' to continue: ") && out.contains("Wrote "),
            "{id}: {out}"
        );
        assert!(
            out.contains(&format!("Undo:   browser-forge revert --browser {id}")),
            "{id}: {out}"
        );
        assert!(
            b.registry.snapshot().contains_key(key),
            "{id}: values are written below {key}"
        );
        assert_eq!(b.storage.backups.len(), 1, "{id}");
        assert!(
            b.storage.backups[0].0.ends_with(&format!("-{id}.reg")),
            "{id}"
        );

        let (_, out, _) = cli(&["history"], &sys, &mut b, "", false);
        assert!(
            out.contains(&format!(" applied  {id} HKLM\\")),
            "{id}: {out}"
        );

        let (code, out, err) = cli(
            &[
                "revert",
                "--browser",
                id,
                "--yes",
                "--i-know-this-reverts-everything",
            ],
            &sys,
            &mut b,
            "",
            false,
        );
        assert_eq!(code, 0, "{id}: {err}\n{out}");
        assert_eq!(
            b.registry.snapshot(),
            original,
            "{id}: registry identical after revert"
        );
    }
}

#[test]
fn apply_refuses_a_browser_that_is_not_installed_and_non_elevated_runs_for_each() {
    for (id, _, _) in BROWSERS {
        let mut b = backend();
        let (code, _, err) = cli(
            &[
                "apply",
                "--preset",
                "minimal",
                "--browser",
                id,
                "--yes",
                adapters::apply::CHROME_FLAG,
            ],
            &FakeSystem::windows(),
            &mut b,
            "",
            false,
        );
        assert!(
            code == 1 && err.contains("not installed on this machine"),
            "{id}: {err}"
        );
        b.elevated = false;
        let (code, out, err) = cli(
            &[
                "apply",
                "--preset",
                "minimal",
                "--browser",
                id,
                "--yes",
                adapters::apply::CHROME_FLAG,
            ],
            &FakeSystem::windows(),
            &mut b,
            "",
            false,
        );
        assert!(
            code == 1 && err.contains("administrator") && out.is_empty(),
            "{id}: {err}"
        );
        assert!(b.events().is_empty(), "{id}");
    }
}

#[test]
fn several_browsers_can_be_applied_and_reverted_together() {
    let sys = FakeSystem::windows()
        .file(BROWSERS[1].1, "")
        .file(BROWSERS[2].1, "");
    let mut b = backend();
    let original = b.registry.snapshot();
    let (code, out, err) = cli(
        &[
            "apply",
            "--preset",
            "minimal",
            "--browser",
            "edge,brave",
            "--yes",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(out.contains("for Microsoft Edge, Brave."), "{out}");
    assert!(
        b.registry.snapshot().contains_key(BROWSERS[1].2)
            && b.registry.snapshot().contains_key(BROWSERS[2].2)
    );
    assert_eq!(
        cli(
            &[
                "revert",
                "--all",
                "--yes",
                "--i-know-this-reverts-everything"
            ],
            &sys,
            &mut b,
            "",
            false
        )
        .0,
        0
    );
    assert_eq!(b.registry.snapshot(), original);
}

#[test]
fn chrome_is_refused_without_its_flag_before_anything_is_shown() {
    let sys = FakeSystem::windows().file(BROWSERS[3].1, "");
    let mut b = backend();
    let args = [
        "apply",
        "--preset",
        "minimal",
        "--browser",
        "chrome",
        "--yes",
    ];
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 1);
    assert!(
        err.contains("--i-know-chrome-is-my-daily-browser") && out.is_empty(),
        "{err}"
    );
    assert!(b.events().is_empty());
    let both = [
        "apply",
        "--preset",
        "minimal",
        "--browser",
        "edge,chrome",
        "--yes",
    ];
    let (code, _, err) = cli(&both, &sys, &mut b, "", false);
    assert!(
        code == 1 && err.contains("--i-know-chrome-is-my-daily-browser"),
        "{err}"
    );
    assert!(
        b.events().is_empty(),
        "a list containing chrome is refused as a whole"
    );
}

#[test]
fn the_chrome_flag_does_not_replace_the_confirmation() {
    let sys = FakeSystem::windows().file(BROWSERS[3].1, "");
    let mut b = backend();
    let args = [
        "apply",
        "--preset",
        "minimal",
        "--browser",
        "chrome",
        "--i-know-chrome-is-my-daily-browser",
    ];
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert!(
        code == 1 && out.contains("Plan: preset") && err.contains("pass --yes"),
        "{err}"
    );
    assert!(b.events().is_empty());
    let (code, _, _) = cli(&args, &sys, &mut b, "no\n", true);
    assert_eq!(code, 1);
    assert!(b.events().is_empty());
}

#[test]
fn chrome_can_be_reverted_without_the_flag_on_the_command_line() {
    let sys = FakeSystem::windows().file(BROWSERS[3].1, "");
    let mut b = backend();
    let original = b.registry.snapshot();
    let args = [
        "apply",
        "--preset",
        "minimal",
        "--browser",
        "chrome",
        "--i-know-chrome-is-my-daily-browser",
        "--yes",
    ];
    assert_eq!(cli(&args, &sys, &mut b, "", false).0, 0);
    assert_eq!(
        cli(
            &[
                "revert",
                "--browser",
                "chrome",
                "--yes",
                "--i-know-this-reverts-everything"
            ],
            &sys,
            &mut b,
            "",
            false
        )
        .0,
        0
    );
    assert_eq!(b.registry.snapshot(), original);
}

// ---------------------------------------------------------------- Gecko: Waterfox

fn waterfox_machine() -> FakeSystem {
    let app = r"C:\Program Files\Waterfox";
    let root = r"C:\Users\tester\AppData\Roaming\Waterfox";
    FakeSystem::windows()
        .file(&format!(r"{app}\waterfox.exe"), "")
        .file(
            &format!(r"{app}\application.ini"),
            "[App]\nVendor=BrowserWorks\nName=Waterfox\nVersion=153.7.0\n",
        )
        .file(
            &format!(r"{root}\profiles.ini"),
            "[Install1234]\nDefault=Profiles/abc.default-release\nLocked=1\n\n\
             [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n",
        )
        .dir(&format!(r"{root}\Profiles\abc.default-release"))
}

fn waterfox_backend() -> MockBackend {
    let mut b = MockBackend::new();
    b.files
        .seed_dir(std::path::Path::new(r"C:\Program Files\Waterfox"));
    b.files.seed_dir(std::path::Path::new(
        r"C:\Users\tester\AppData\Roaming\Waterfox\Profiles\abc.default-release",
    ));
    b
}

const WATERFOX: [&str; 6] = [
    "apply",
    "--preset",
    "minimal",
    "--browser",
    "waterfox",
    "--yes",
];

#[test]
fn waterfox_apply_history_revert_round_trip() {
    let sys = waterfox_machine();
    let mut b = waterfox_backend();
    let original = b.files.snapshot();

    let (code, out, err) = cli(&WATERFOX, &sys, &mut b, "", false);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("This will merge ")
            && out.contains("policies.json")
            && out.contains("// BEGIN browser-forge")
            && out.contains("must be closed while user.js is changed"),
        "{out}"
    );
    assert!(
        out.contains("Wrote ") && out.contains("for Waterfox"),
        "{out}"
    );
    assert!(
        out.contains("Undo:   browser-forge revert --browser waterfox"),
        "{out}"
    );
    assert_ne!(b.files.snapshot(), original);
    assert!(b.registry.snapshot().is_empty(), "no registry write");

    let (code, out, _) = cli(&["history"], &sys, &mut b, "", false);
    assert_eq!(code, 0);
    assert!(
        out.contains("policies.json: ") && out.contains("user.js: user.js block"),
        "{out}"
    );

    // A running browser stops the revert of user.js; nothing changes.
    let running = waterfox_machine().running("waterfox.exe");
    let applied = b.files.snapshot();
    let (code, _, err) = cli(
        &[
            "revert",
            "--browser",
            "waterfox",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &running,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1);
    assert!(err.contains("is running"), "{err}");
    assert_eq!(b.files.snapshot(), applied);

    let (code, out, err) = cli(
        &[
            "revert",
            "--browser",
            "waterfox",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(out.contains("file(s) created by Browser Forge"), "{out}");
    assert_eq!(b.files.snapshot(), original);
}

#[test]
fn waterfox_apply_is_refused_while_it_runs_and_nothing_is_changed() {
    let sys = waterfox_machine().running("waterfox.exe");
    let mut b = waterfox_backend();
    let original = b.files.snapshot();
    let (code, _, err) = cli(&WATERFOX, &sys, &mut b, "", false);
    assert_eq!(code, 1);
    assert!(
        err.contains("is running") && err.contains("Nothing was changed"),
        "{err}"
    );
    assert_eq!(b.files.snapshot(), original);
    assert!(b.events().is_empty() && b.storage.state.is_none());
}

#[test]
fn a_gecko_dry_run_never_writes() {
    let sys = waterfox_machine();
    let mut b = waterfox_backend();
    let original = b.files.snapshot();
    let (code, out, _) = cli(
        &[
            "plan",
            "--preset",
            "minimal",
            "--browser",
            "waterfox",
            "--dry-run",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0);
    assert!(out.contains("DRY RUN"), "{out}");
    assert_eq!(b.files.snapshot(), original);
    assert!(b.events().is_empty());
}

#[test]
fn firefox_is_refused_without_its_flag_before_anything_is_shown() {
    let sys = FakeSystem::windows().file(r"C:\Program Files\Mozilla Firefox\firefox.exe", "");
    for id in ["firefox", "firefox-dev", "waterfox,firefox"] {
        let mut b = waterfox_backend();
        let (code, out, err) = cli(
            &["apply", "--preset", "minimal", "--browser", id, "--yes"],
            &sys,
            &mut b,
            "",
            false,
        );
        assert_eq!(code, 1, "{id}");
        assert!(
            err.contains("--i-know-firefox-is-my-daily-browser") && out.is_empty(),
            "{id}: {err}"
        );
        assert!(b.events().is_empty() && b.storage.state.is_none(), "{id}");
    }
}

// ---------------------------------------------------------------- shortcuts

const WF_EXE: &str = r"C:\Program Files\Waterfox\waterfox.exe";
const WF_PUBLIC: &str = r"C:\Users\Public\Desktop\Waterfox.lnk";
const WF_START: &str =
    r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Waterfox.lnk";
const ICON_ARG: &str = r"app.custom-icon.icon=C:\icons\work.ico";

fn shortcut_machine() -> (FakeSystem, MockBackend) {
    use shortcut::testing::{sample_ico, SampleLnk};
    let lnk = SampleLnk::new(WF_EXE)
        .description("Fast and private web browsing")
        .aumid("6F940AC27A98DD61")
        .build();
    let sys = waterfox_machine()
        .env("PUBLIC", r"C:\Users\Public")
        .file_bytes(WF_PUBLIC, &lnk)
        .file_bytes(WF_START, &lnk)
        .file_bytes(r"C:\icons\work.ico", &sample_ico());
    let mut b = waterfox_backend();
    for p in [WF_PUBLIC, WF_START] {
        b.files.seed_bytes(std::path::Path::new(p), &lnk);
    }
    b.files.seed_dir(std::path::Path::new(
        r"C:\Users\tester\AppData\Local\browser-forge",
    ));
    (sys, b)
}

fn shortcut_args<'a>(command: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec![
        command,
        "--preset",
        "minimal",
        "--browser",
        "waterfox",
        "--enable",
        "app.custom-icon",
        "--shortcuts-only",
    ];
    v.extend_from_slice(extra);
    v
}

#[test]
fn a_shortcut_plan_names_the_exact_files_and_writes_nothing() {
    let (sys, mut b) = shortcut_machine();
    let before = b.files.snapshot();
    let args = shortcut_args("plan", &["--param", ICON_ARG, "--dry-run"]);
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("shortcut features only") && out.contains("DRY RUN"),
        "{out}"
    );
    assert!(
        out.to_lowercase().matches("waterfox.lnk").count() == 2,
        "{out}"
    );
    assert!(out.contains("all users, needs administrator"), "{out}");
    assert!(out.contains("icon: (the program's own icon) ->"), "{out}");
    assert!(
        out.contains("AppUserModelID 6F940AC27A98DD61 stays as it is"),
        "{out}"
    );
    assert!(out.contains("summary: 0 to create, 2 to change"), "{out}");
    assert!(
        !out.contains("policies:"),
        "policies are not part of a shortcuts-only plan"
    );
    assert_eq!(b.files.snapshot(), before);
    assert!(b.events().is_empty());
}

#[test]
fn apply_changes_only_the_shortcuts_and_revert_restores_them() {
    let (sys, mut b) = shortcut_machine();
    let original = b.files.snapshot();
    let args = shortcut_args("apply", &["--param", ICON_ARG, "--yes"]);
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("This will change or create 2 shortcut(s) for Waterfox")
            && out.contains("Changed 2 shortcut(s) for Waterfox")
            && out.contains("Undo:   browser-forge revert --browser waterfox"),
        "{out}"
    );
    let changed = b.files.snapshot();
    assert_ne!(changed, original);
    // No policy and no pref was written: only the two shortcuts and the icon.
    assert!(b
        .files
        .text(std::path::Path::new(
            r"C:\Program Files\Waterfox\distribution\policies.json"
        ))
        .is_none());
    assert!(b.registry.snapshot().is_empty());
    assert_eq!(b.storage.binary_backups.len(), 2);

    let (code, out, _) = cli(&["history"], &sys, &mut b, "", false);
    assert_eq!(code, 0);
    assert!(
        out.to_lowercase().contains("waterfox.lnk: shortcut:")
            && out.contains("the original shortcut"),
        "{out}"
    );

    let (code, out, err) = cli(
        &[
            "revert",
            "--browser",
            "waterfox",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(out.contains("Restored 2 value(s)"), "{out}");
    assert_eq!(
        b.files.snapshot(),
        original,
        "shortcuts and icon are as before"
    );
}

#[test]
fn a_machine_wide_shortcut_needs_an_administrator_before_anything_is_asked() {
    let (sys, mut b) = shortcut_machine();
    b.elevated = false;
    let before = b.files.snapshot();
    let args = shortcut_args("apply", &["--param", ICON_ARG, "--yes"]);
    let (code, _, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 1);
    assert!(err.contains("administrator"), "{err}");
    assert_eq!(b.files.snapshot(), before);
    assert!(b.storage.state.is_none());
}

#[test]
fn a_parameter_of_a_feature_that_is_not_selected_is_an_error() {
    let (sys, mut b) = shortcut_machine();
    let (code, _, err) = cli(
        &[
            "plan",
            "--preset",
            "minimal",
            "--browser",
            "waterfox",
            "--param",
            ICON_ARG,
            "--dry-run",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1);
    assert!(err.contains("--enable app.custom-icon"), "{err}");
    let (code, _, err) = cli(
        &[
            "plan",
            "--preset",
            "minimal",
            "--enable",
            "app.custom-icon",
            "--param",
            "nonsense",
            "--dry-run",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1);
    assert!(err.contains("FEATURE.PARAM=VALUE"), "{err}");
}

#[test]
fn without_an_icon_file_the_built_in_default_is_reported_not_used() {
    let (sys, mut b) = shortcut_machine();
    let args = shortcut_args("plan", &["--dry-run"]);
    let (code, out, _) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 0);
    assert!(
        out.contains("built-in icons are not available yet"),
        "{out}"
    );
    assert!(out.contains("summary: 0 to create, 0 to change"), "{out}");
}

fn apply_one(sys: &FakeSystem, b: &mut MockBackend, feature: &str) -> String {
    let args = [
        "apply",
        "--preset",
        "none",
        "--browser",
        "chromium",
        "--enable",
        feature,
        "--yes",
    ];
    let (code, out, err) = cli(&args, sys, b, "", false);
    assert_eq!(
        code, 0,
        "{err}
{out}"
    );
    out
}

#[test]
fn the_undo_line_reverts_only_what_this_apply_wrote() {
    let sys = chromium_machine();
    let mut b = backend();
    let first = apply_one(&sys, &mut b, "ai.devtools");
    assert!(
        first
            .lines()
            .any(|l| l == "Undo:   browser-forge revert --browser chromium --feature ai.devtools"),
        "{first}"
    );
    let second = apply_one(&sys, &mut b, "look.newtab-background");
    let undo = second
        .lines()
        .find_map(|l| l.strip_prefix("Undo:   browser-forge "))
        .expect("an undo line");
    assert_eq!(
        undo,
        "revert --browser chromium --feature look.newtab-background"
    );

    // Run the suggested command as printed.
    let mut args: Vec<&str> = undo.split(' ').collect();
    args.push("--yes");
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(
        code, 0,
        "{err}
{out}"
    );
    let snap = b.registry.snapshot();
    assert!(
        !snap[KEY].contains_key("ntpcustombackgroundenabled"),
        "the second apply is undone"
    );
    assert!(
        snap[KEY].contains_key("devtoolsgenaisettings"),
        "the first apply is left alone"
    );
}

#[test]
fn reverting_a_whole_browser_needs_more_than_yes() {
    let sys = chromium_machine();
    let mut b = backend();
    let original = b.registry.snapshot();
    apply_one(&sys, &mut b, "ai.devtools");
    apply_one(&sys, &mut b, "look.newtab-background");
    let applied = b.registry.snapshot();
    let events = b.events().len();

    let (code, out, err) = cli(
        &["revert", "--browser", "chromium", "--yes"],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 1, "{out}");
    assert!(
        err.contains("needs --i-know-this-reverts-everything")
            && err.contains("nothing was changed"),
        "{err}"
    );
    assert!(
        out.contains("from 2 apply run(s)")
            && out.contains("ai.devtools")
            && out.contains("look.newtab-background")
            && out.contains("browser-forge revert --browser chromium --feature <id>"),
        "the refusal says what would be undone and how to undo less: {out}"
    );
    assert_eq!(b.registry.snapshot(), applied);
    assert_eq!(b.events().len(), events, "nothing was written");

    // Interactively, 'yes' is not enough either: the browser id has to be typed.
    let (code, _, err) = cli(
        &["revert", "--browser", "chromium"],
        &sys,
        &mut b,
        "yes
",
        true,
    );
    assert!(code == 1 && err.contains("aborted"), "{err}");
    assert_eq!(b.registry.snapshot(), applied);
    let (code, out, err) = cli(
        &["revert", "--browser", "chromium"],
        &sys,
        &mut b,
        "chromium
",
        true,
    );
    assert_eq!(
        code, 0,
        "{err}
{out}"
    );
    assert!(
        out.contains("Type 'chromium' to restore all of them: "),
        "{out}"
    );
    assert_eq!(b.registry.snapshot(), original, "both applies are undone");
}

#[test]
fn a_whole_browser_revert_goes_through_with_the_flag() {
    let sys = chromium_machine();
    let mut b = backend();
    let original = b.registry.snapshot();
    apply_one(&sys, &mut b, "ai.devtools");
    apply_one(&sys, &mut b, "look.newtab-background");
    let (code, out, err) = cli(
        &[
            "revert",
            "--browser",
            "chromium",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(
        code, 0,
        "{err}
{out}"
    );
    assert_eq!(b.registry.snapshot(), original);
}

#[test]
fn profile_dir_writes_user_js_to_that_directory_only() {
    let sys = waterfox_machine().dir(r"C:\Temp\bu-test\wf");
    let mut b = waterfox_backend();
    b.files
        .seed_dir(std::path::Path::new(r"C:\Temp\bu-test\wf"));
    let original = b.files.snapshot();
    let mut args = WATERFOX.to_vec();
    args.extend_from_slice(&["--profile-dir", r"C:\Temp\bu-test\wf"]);
    let (code, out, err) = cli(&args, &sys, &mut b, "", false);
    assert_eq!(code, 0, "{err}\n{out}");
    let files = format!("{:?}", b.files.snapshot()).to_lowercase();
    assert!(
        files.contains("c:/temp/bu-test/wf/user.js"),
        "user.js goes to the given directory: {files}"
    );
    assert!(
        !files.contains("abc.default-release/user.js"),
        "the default profile is left alone: {files}"
    );
    let (code, out, err) = cli(
        &[
            "revert",
            "--browser",
            "waterfox",
            "--yes",
            "--i-know-this-reverts-everything",
        ],
        &sys,
        &mut b,
        "",
        false,
    );
    assert_eq!(code, 0, "{err}\n{out}");
    assert_eq!(b.files.snapshot(), original);
}

#[test]
fn parameters_reach_policies_as_values_not_keys() {
    let sys = chromium_machine();
    let mut b = backend();
    let plan = |extra: &[&str], b: &mut MockBackend| {
        let mut args = vec![
            "plan",
            "--dry-run",
            "--json",
            "--preset",
            "none",
            "--browser",
            "chromium",
            "--enable",
            "security.dns-over-https,perf.cache-size",
        ];
        args.extend_from_slice(extra);
        cli(&args, &sys, b, "", false)
    };
    // The default choice is written as its value (a URL), arithmetic is computed.
    let (code, out, err) = plan(&[], &mut b);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("https://dns.quad9.net/dns-query"), "{out}");
    assert!(!out.contains("\"quad9\""), "the key is not written: {out}");
    assert!(out.contains("536870912"), "512 MB in bytes: {out}");
    assert!(!out.contains("megabytes *"), "{out}");
    // A chosen parameter reaches the policy, not only shortcuts.
    let (code, out, err) = plan(
        &[
            "--param",
            "security.dns-over-https.provider=cloudflare",
            "--param",
            "perf.cache-size.megabytes=256",
        ],
        &mut b,
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("https://cloudflare-dns.com/dns-query"),
        "{out}"
    );
    assert!(out.contains("268435456"), "{out}");
    // A value that is not a choice is refused.
    let (code, _, err) = plan(
        &["--param", "security.dns-over-https.provider=nope"],
        &mut b,
    );
    assert_ne!(code, 0);
    assert!(err.contains("is not one of"), "{err}");
}
