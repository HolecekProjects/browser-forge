//! `browser-forge-gui --version` and `--help` answer without opening the window (task 0024).

use std::process::Command;

fn run(arg: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_browser-forge-gui"))
        .arg(arg)
        .output()
        .expect("the window binary runs");
    assert!(out.status.success(), "{arg}: {:?}", out.status);
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn version_prints_the_workspace_version() {
    for arg in ["--version", "-V"] {
        assert_eq!(
            run(arg).trim(),
            format!("browser-forge-gui {}", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn help_names_the_options() {
    let text = run("--help");
    assert!(
        text.contains("--version") && text.contains("browser-forge.exe"),
        "{text}"
    );
}
