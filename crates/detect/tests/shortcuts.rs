//! Finding shortcuts and preparing icons, against an in-memory machine.

use catalog::Catalog;
use detect::testing::FakeSystem;
use detect::{detect_browsers, find_shortcuts, prepare_icon, Hive, Place, RegValue};
use shortcut::testing::{sample_ico, sample_png, SampleLnk};

const EXE: &str = r"C:\Program Files\Ablaze Floorp\floorp.exe";
const START: &str = r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs";
const COMMON: &str = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs";
const PINNED: &str =
    r"C:\Users\tester\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";

fn machine() -> FakeSystem {
    let lnk = |args: Option<&str>| {
        let mut s = SampleLnk::new(EXE)
            .description("Fast and private web browsing")
            .aumid("22EB8429C9C8096C");
        if let Some(a) = args {
            s = s.arguments(a);
        }
        s.build()
    };
    FakeSystem::windows()
        .env("PUBLIC", r"C:\Users\Public")
        .env("ProgramData", r"C:\ProgramData")
        .file(r"C:\Program Files\Ablaze Floorp\floorp.exe", "")
        .file(
            r"C:\Program Files\Ablaze Floorp\application.ini",
            "[App]\nName=Floorp\nVersion=12.21.0\n",
        )
        // the user's desktop is in a folder the machine keeps in the profile
        .dir(r"C:\Users\tester\Desktop")
        .file_bytes(r"C:\Users\tester\Desktop\Floorp.lnk", &lnk(None))
        .file_bytes(r"C:\Users\Public\Desktop\Floorp.lnk", &lnk(None))
        .file_bytes(&format!(r"{START}\Floorp.lnk"), &lnk(None))
        .file_bytes(&format!(r"{COMMON}\Floorp.lnk"), &lnk(None))
        .file_bytes(&format!(r"{COMMON}\Floorp\Floorp.lnk"), &lnk(None))
        // not scanned: a sub-folder that is not named like the browser
        .file_bytes(&format!(r"{COMMON}\Tools\Floorp.lnk"), &lnk(None))
        .file_bytes(&format!(r"{PINNED}\Floorp.lnk"), &lnk(None))
        // not the browser itself
        .file_bytes(
            &format!(r"{COMMON}\Floorp Private Browsing.lnk"),
            &SampleLnk::new(r"C:\Program Files\Ablaze Floorp\private_browsing.exe").build(),
        )
        .file_bytes(
            &format!(r"{START}\Some App.lnk"),
            &lnk(Some("--profile-directory=Default --app-id=abcdef")),
        )
        .file_bytes(&format!(r"{START}\Broken.lnk"), b"not a shortcut")
}

fn scan(sys: &FakeSystem) -> detect::ShortcutScan {
    let cat = Catalog::embedded().unwrap();
    let found = detect_browsers(&cat, sys);
    let floorp = found.iter().find(|b| b.id == "floorp").unwrap();
    find_shortcuts(sys, cat.browser("floorp").unwrap(), floorp)
}

fn paths(scan: &detect::ShortcutScan) -> Vec<String> {
    let mut v: Vec<String> = scan
        .files
        .iter()
        .map(|f| f.path.to_string_lossy().replace('\\', "/").to_lowercase())
        .collect();
    v.sort();
    v
}

#[test]
fn only_shortcuts_to_the_browser_itself_are_found() {
    let s = scan(&machine());
    assert_eq!(s.files.len(), 6, "{:#?}", paths(&s));
    for f in &s.files {
        assert_eq!(f.target.to_lowercase(), EXE.to_lowercase());
        assert_eq!(f.aumid.as_deref(), Some("22EB8429C9C8096C"));
        assert_eq!(f.sha256.len(), 64);
    }
    // The private-browsing launcher, the Chrome-app style shortcut, the broken file and the
    // unrelated sub-folder are left out.
    let all = paths(&s).join(" ");
    assert!(!all.contains("private browsing") && !all.contains("some app"));
    assert!(!all.contains("/tools/") && !all.contains("broken"));
}

#[test]
fn places_scope_and_admin_need_are_told_apart() {
    let s = scan(&machine());
    let find = |needle: &str| {
        s.files
            .iter()
            .find(|f| {
                f.path
                    .to_string_lossy()
                    .to_lowercase()
                    .replace('\\', "/")
                    .contains(needle)
            })
            .unwrap_or_else(|| panic!("{needle}: {:#?}", paths(&s)))
    };
    let public = find("users/public/desktop");
    assert_eq!((public.place, public.machine_wide), (Place::Desktop, true));
    let desktop = find("users/tester/desktop");
    assert_eq!(
        (desktop.place, desktop.machine_wide),
        (Place::Desktop, false)
    );
    let common = find("programdata/microsoft/windows/start menu/programs/floorp.lnk");
    assert_eq!(
        (common.place, common.machine_wide),
        (Place::StartMenu, true)
    );
    let user = find("roaming/microsoft/windows/start menu/programs/floorp.lnk");
    assert_eq!((user.place, user.machine_wide), (Place::StartMenu, false));
    let pin = find("user pinned/taskbar");
    assert_eq!((pin.place, pin.machine_wide), (Place::Taskbar, false));
    assert!(s.launcher_dir.as_ref().is_some_and(|d| d
        .to_string_lossy()
        .replace('\\', "/")
        .ends_with("Programs/Browser Forge")));
}

#[test]
fn a_redirected_desktop_in_onedrive_is_marked_as_synced() {
    let sys = machine()
        .env("USERPROFILE", r"C:\Users\tester")
        .env("OneDrive", r"C:\Users\tester\OneDrive")
        .reg_value(
            Hive::CurrentUser,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
            "Desktop",
            RegValue::Str(r"%USERPROFILE%\OneDrive\Plocha".into()),
        )
        .file_bytes(
            r"C:\Users\tester\OneDrive\Plocha\Floorp.lnk",
            &SampleLnk::new(EXE).build(),
        );
    let s = scan(&sys);
    let synced: Vec<_> = s.files.iter().filter(|f| f.synced).collect();
    assert_eq!(synced.len(), 1, "{synced:#?}");
    assert_eq!(synced[0].place, Place::Desktop);
    assert!(
        s.files.iter().filter(|f| !f.synced).count() >= 5,
        "the others are not in OneDrive"
    );
    // The old, un-redirected Desktop is no longer looked at.
    assert!(!paths(&s)
        .iter()
        .any(|p| p.ends_with("users/tester/desktop/floorp.lnk")));
}

#[test]
fn no_shortcuts_is_an_empty_scan() {
    let sys = FakeSystem::windows()
        .file(r"C:\Program Files\Ablaze Floorp\floorp.exe", "")
        .file(
            r"C:\Program Files\Ablaze Floorp\application.ini",
            "[App]\nName=Floorp\n",
        );
    assert!(scan(&sys).files.is_empty());
}

// ---------------------------------------------------------------- icons

#[test]
fn an_ico_is_prepared_and_stored_under_its_hash() {
    let sys = FakeSystem::windows().file_bytes(r"C:\icons\work.ico", &sample_ico());
    let icon = prepare_icon(&sys, r"C:\icons\work.ico").unwrap();
    assert_eq!(icon.bytes, sample_ico());
    assert_eq!(icon.sizes.len(), 4);
    assert!(icon.warnings.is_empty());
    let dest = icon.dest.to_string_lossy().replace('\\', "/");
    assert!(
        dest.contains("AppData/Local/browser-forge/icons/") && dest.ends_with(".ico"),
        "{dest}"
    );
    assert!(dest.contains(&icon.sha256[..16]));
}

#[test]
fn a_png_is_wrapped_and_a_small_icon_gets_a_warning() {
    let sys = FakeSystem::windows().file_bytes(r"C:\icons\work.png", &sample_png(32));
    let icon = prepare_icon(&sys, r"C:\icons\work.png").unwrap();
    assert_eq!(icon.sizes, [(32, 32)]);
    assert!(icon.bytes.starts_with(&[0, 0, 1, 0, 1, 0]));
    assert!(
        icon.warnings[0].contains("16, 48, 256"),
        "{:?}",
        icon.warnings
    );
}

#[test]
fn bad_icons_are_refused_with_the_reason() {
    let sys = FakeSystem::windows()
        .file_bytes(r"C:\icons\a.exe", b"MZ")
        .file_bytes(r"C:\icons\renamed.ico", b"MZ\x90\x00\x03\x00\x00\x00")
        .file_bytes(r"C:\icons\wide.png", &{
            let mut p = sample_png(32);
            p[20..24].copy_from_slice(&64u32.to_be_bytes());
            p
        });
    let err = |p: &str| prepare_icon(&sys, p).unwrap_err();
    assert!(err(r"C:\icons\a.exe").contains("only .ico and .png"));
    assert!(err(r"C:\icons\renamed.ico").contains("not an .ico"));
    assert!(err(r"C:\icons\wide.png").contains("square"));
    assert!(err(r"C:\icons\missing.ico").contains("not found"));
    assert!(err(r"%NOPE%\x.ico").contains("unknown variable"));
}
