//! `browser-forge-launcher.exe`: what the Start menu and desktop shortcuts start.
//!
//! 1. Asks GitHub for the latest release (3 s). If it is newer than this launcher's own version
//!    (the launcher is updated together with the app, so that is the installed version), it
//!    downloads, checks and installs it next to itself: see the `launcher` library.
//! 2. Starts `browser-forge-gui.exe` from its own folder as administrator (the UAC prompt) and ends.
//!
//! It never starts anything else. Without internet, or if the update fails, it starts what is
//! installed. What happened is written to `%LOCALAPPDATA%\browser-forge\launcher.log`.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use launcher::{update_logged, GitHub, Retry, Version, GUI_EXE};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Appends to `launcher.log`; silent if the file cannot be written.
struct Log(Option<File>);

impl Log {
    fn open() -> Log {
        let file = std::env::var_os("LOCALAPPDATA").and_then(|base| {
            let dir = PathBuf::from(base).join("browser-forge");
            fs::create_dir_all(&dir).ok()?;
            let path = dir.join("launcher.log");
            // Keep the log small: start over past 1 MB.
            if fs::metadata(&path)
                .map(|m| m.len() > 1024 * 1024)
                .unwrap_or(false)
            {
                let _ = fs::remove_file(&path);
            }
            OpenOptions::new().create(true).append(true).open(path).ok()
        });
        Log(file)
    }

    fn line(&mut self, text: &str) {
        if let Some(f) = &mut self.0 {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "{} UTC  {text}", launcher::timestamp(now));
        }
    }
}

/// Process ids of running `browser-forge-gui.exe` windows.
fn gui_pids() -> Vec<sysinfo::Pid> {
    use sysinfo::{ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, false);
    sys.processes()
        .iter()
        .filter(|(_, p)| p.name().to_string_lossy().eq_ignore_ascii_case(GUI_EXE))
        .map(|(pid, _)| *pid)
        .collect()
}

/// Starts the window as administrator and returns once it runs, the UAC prompt was declined,
/// or after 10 minutes. The elevation call waits for the program to end, so it runs on its own
/// thread, which ends with the launcher.
#[cfg(windows)]
fn start_elevated(gui: &Path, log: &mut Log) {
    use std::time::{Duration, Instant};
    let before = gui_pids();
    let (tx, rx) = std::sync::mpsc::channel();
    let path = gui.to_path_buf();
    std::thread::spawn(move || {
        let status = runas::Command::new(&path).gui(true).show(true).status();
        let _ = tx.send(status);
    });
    let deadline = Instant::now() + Duration::from_secs(600);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(Ok(status)) if status.code() == Some(-1) => {
                log.line("the window was not started (UAC prompt declined or failed)");
                return;
            }
            Ok(Ok(status)) => {
                log.line(&format!("the window ended ({status})"));
                return;
            }
            Ok(Err(e)) => {
                log.line(&format!("the window was not started: {e}"));
                return;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if gui_pids().iter().any(|p| !before.contains(p)) {
            log.line(&format!("started {} as administrator", gui.display()));
            return;
        }
    }
    log.line("gave up waiting for the window");
}

#[cfg(not(windows))]
fn start_elevated(_gui: &Path, log: &mut Log) {
    log.line("starting as administrator is only possible on Windows");
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("browser-forge-launcher {VERSION}");
            return;
        }
        Some("--help" | "-h") => {
            println!(
                "browser-forge-launcher {VERSION}: updates Browser Forge from GitHub Releases when a \
                 newer verified release exists, then starts browser-forge-gui.exe as administrator.\n\
                 Log: %LOCALAPPDATA%\\browser-forge\\launcher.log"
            );
            return;
        }
        _ => {}
    }
    let mut log = Log::open();
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        log.line("cannot find the launcher's own folder");
        return;
    };
    log.line(&format!(
        "browser-forge-launcher {VERSION} in {}",
        dir.display()
    ));

    if gui_pids().is_empty() {
        match Version::parse(VERSION) {
            Some(installed) => {
                let outcome = update_logged(
                    &GitHub::new(),
                    &dir,
                    installed,
                    Retry::default(),
                    &mut |line| log.line(line),
                );
                log.line(&outcome.to_string());
            }
            None => log.line("own version is not a release version: no update"),
        }
    } else {
        log.line("the window is open: update check skipped");
    }

    let gui = dir.join(GUI_EXE);
    if !gui.is_file() {
        log.line(&format!("{} is not installed", gui.display()));
        return;
    }
    start_elevated(&gui, &mut log);
}
