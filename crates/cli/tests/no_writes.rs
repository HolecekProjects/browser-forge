//! Guard: write-capable code may exist in exactly one place, the `apply` module of the adapters
//! crate (`crates/adapters/src/apply/`). Everywhere else in the workspace a call that writes to
//! the registry or to files, or that starts another process (which could do either), fails the
//! build.
//!
//! The scan reads `crates/*/src/**/*.rs` and `crates/*/build.rs` (comment lines are ignored) and is
//! deliberately blunt. The only other exception is the catalog `build.rs`, which writes the
//! embedded-catalog glue into cargo's `OUT_DIR` at compile time and never touches a browser, the
//! registry or the user's files. The launcher (`crates/launcher/src`) is the third: it replaces
//! the app's own files in its installation folder after a checked update and writes its log, and
//! [`the_launcher_never_touches_browsers`] holds it to that. Changing this list is a conscious act
//! that belongs in the commit introducing the new writer.

use std::path::{Path, PathBuf};

const FORBIDDEN: &[&str] = &[
    "fs::write",
    "fs::remove",
    "fs::rename",
    "fs::copy",
    "fs::create_dir",
    "fs::set_permissions",
    "File::create",
    "OpenOptions",
    "set_value",
    "set_raw_value",
    "create_subkey",
    "delete_value",
    "delete_subkey",
    "KEY_WRITE",
    "KEY_SET_VALUE",
    "KEY_ALL_ACCESS",
    "RegSetValue",
    "RegCreateKey",
    "RegDeleteKey",
    "process::Command",
    "Command::new(",
];

/// The one directory that may write (path components, `/`-separated, relative to the workspace).
const WRITER_DIR: &str = "crates/adapters/src/apply";
/// The one build script that writes (to `OUT_DIR` only).
const BUILD_SCRIPT: &str = "crates/catalog/build.rs";
/// The launcher: writes only its own installation folder and its log (see the module comment).
const LAUNCHER_DIR: &str = "crates/launcher/src";

fn violations(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for token in FORBIDDEN {
            if line.contains(token) {
                found.push((i + 1, *token));
            }
        }
    }
    found
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Path relative to the workspace root with `/` separators.
fn relative(path: &Path) -> String {
    let full = path.canonicalize().unwrap();
    let base = root().canonicalize().unwrap();
    full.strip_prefix(&base)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn sources() -> Vec<PathBuf> {
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root().join("crates")).unwrap().flatten() {
        rust_files(&krate.path().join("src"), &mut files);
        let build = krate.path().join("build.rs");
        if build.is_file() {
            files.push(build);
        }
    }
    files
}

#[test]
fn scanner_detects_writers() {
    assert_eq!(violations("std::fs::write(p, b)"), [(1, "fs::write")]);
    assert_eq!(
        violations("key.set_value(\"x\", &1u32)"),
        [(1, "set_value")]
    );
    assert!(violations("// std::fs::write is forbidden\nlet x = 1;").is_empty());
}

#[test]
fn only_the_apply_module_may_write() {
    let files = sources();
    assert!(
        files.len() >= 25,
        "scan looks broken: only {} source files found",
        files.len()
    );
    let mut problems = Vec::new();
    for file in &files {
        let rel = relative(file);
        if rel.starts_with(&format!("{WRITER_DIR}/"))
            || rel.starts_with(&format!("{LAUNCHER_DIR}/"))
            || rel == BUILD_SCRIPT
        {
            continue;
        }
        let text = std::fs::read_to_string(file).unwrap();
        for (line, token) in violations(&text) {
            problems.push(format!("{rel}:{line}: {token}"));
        }
    }
    assert!(
        problems.is_empty(),
        "write-capable code outside {WRITER_DIR}:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_writer_directory_is_where_the_writes_are() {
    // If this fails the allow-list above points at nothing and the guard would be meaningless.
    let mut found = Vec::new();
    rust_files(&root().join(WRITER_DIR), &mut found);
    assert!(
        found.len() >= 5,
        "{WRITER_DIR} should hold the apply module"
    );
    let all: String = found
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect();
    assert!(
        !violations(&all).is_empty(),
        "no writes found where they are allowed"
    );
}

/// The one line that defines which browsers the apply module may write.
const WRITABLE_LINE: &str = r#"pub const WRITABLE_BROWSERS: [&str; 11] = ["chromium", "edge", "brave", "vivaldi", "chrome", "waterfox", "floorp", "zen", "librewolf", "firefox", "firefox-dev"];"#;
/// The list of browsers that need the Firefox confirmation flag.
const FIREFOX_LIST_LINE: &str =
    r#"pub const FIREFOX_DAILY: [&str; 2] = ["firefox", "firefox-dev"];"#;
/// The only other line that may name a browser: the Chrome confirmation gate.
const CHROME_GATE_LINE: &str = r#"if browser.id == "chrome" && !opts.chrome_confirmed {"#;

#[test]
fn the_writer_only_knows_the_allowed_browsers() {
    // The apply module must not grow a second list of browsers: the allowed ids appear in one
    // line (plus the Chrome gate), and every other browser id appears nowhere (comments aside).
    let mut found = Vec::new();
    rust_files(&root().join(WRITER_DIR), &mut found);
    for file in found {
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            for id in ["firefox-nightly", "firefox-esr", "ungoogled-chromium"] {
                assert!(
                    !line.contains(&format!("\"{id}\"")),
                    "{}: mentions browser '{id}': {line}",
                    file.display()
                );
            }
            for id in [
                "chromium",
                "edge",
                "brave",
                "vivaldi",
                "chrome",
                "waterfox",
                "floorp",
                "zen",
                "librewolf",
                "firefox",
                "firefox-dev",
            ] {
                if line.contains(&format!("\"{id}\"")) {
                    let ok = line.trim() == WRITABLE_LINE
                        || line.trim() == FIREFOX_LIST_LINE
                        || (id == "chrome" && line.trim() == CHROME_GATE_LINE);
                    assert!(
                        ok,
                        "{}: browser '{id}' outside the allow-list: {line}",
                        file.display()
                    );
                }
            }
        }
    }
    let module = std::fs::read_to_string(root().join(WRITER_DIR).join("mod.rs")).unwrap();
    assert!(module.contains(WRITABLE_LINE));
    assert!(
        module.contains(CHROME_GATE_LINE),
        "Chrome must stay behind its confirmation"
    );
    assert!(module.contains("return Err(ApplyError::ChromeNotConfirmed);"));
    assert!(module.contains(FIREFOX_LIST_LINE));
    assert!(
        module.contains("FIREFOX_DAILY.contains(&browser.id.as_str()) && !opts.firefox_confirmed")
            && module
                .contains("return Err(ApplyError::FirefoxNotConfirmed(browser.name.clone()));"),
        "Firefox must stay behind its confirmation"
    );
    assert!(module.contains("check_browser(&browser.id)?;"));
    assert!(module.contains("check_browser(&r.browser)?;"));
}

#[test]
fn the_shortcut_crate_is_pure_data() {
    // It parses and edits bytes; reading or writing files is the job of `detect` and `apply`.
    let mut found = Vec::new();
    rust_files(&root().join("crates/shortcut/src"), &mut found);
    assert!(
        found.len() >= 3,
        "the shortcut crate should have its sources"
    );
    for file in found {
        let text = std::fs::read_to_string(&file).unwrap();
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for token in ["std::fs", "std::process", "std::net", "unsafe", "std::env"] {
                assert!(
                    !line.contains(token),
                    "{}:{}: {token} in the pure shortcut crate",
                    file.display(),
                    i + 1
                );
            }
        }
    }
}

/// The launcher may write, but only the app's own files: it knows nothing of browsers, their
/// profiles, policies or the registry, and uses none of the crates that do.
#[test]
fn the_launcher_never_touches_browsers() {
    let mut found = Vec::new();
    rust_files(&root().join(LAUNCHER_DIR), &mut found);
    assert!(!found.is_empty(), "no launcher sources found");
    for file in found {
        let text = std::fs::read_to_string(&file).unwrap();
        for token in [
            "winreg",
            "adapters::",
            "engine::",
            "state::",
            "prefs.js",
            "user.js",
            "policies",
            "Preferences",
            "HKEY",
            "Registry",
        ] {
            assert!(
                !text.contains(token),
                "{} mentions {token}",
                relative(&file)
            );
        }
    }
}
