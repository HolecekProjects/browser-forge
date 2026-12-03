//! The shortcut writer against the in-memory backend, fed by the real detection and planner:
//! shortcuts are found on a fake machine, planned, applied and reverted.

use adapters::apply::{
    apply_shortcuts, read_state, revert_with, ApplyError, ApplyOptions, Files, FilesSnapshot,
    MockBackend,
};
use catalog::Catalog;
use detect::testing::FakeSystem;
use detect::{detect_browsers, find_shortcuts, prepare_icon, Profile};
use planner::{plan_shortcuts, ParamOverride, ShortcutInput, ShortcutPlan};
use shortcut::testing::{sample_ico, SampleLnk};
use shortcut::{sha256_hex, Lnk};
use state::{Selector, Status};
use std::path::{Path, PathBuf};

const FLOORP: &str = r"C:\Program Files\Ablaze Floorp\floorp.exe";
const ZEN: &str = r"C:\Program Files\Zen Browser\zen.exe";
const START: &str = r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs";
const COMMON: &str = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs";
const PINNED: &str =
    r"C:\Users\tester\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";
const PUBLIC_DESKTOP: &str = r"C:\Users\Public\Desktop";
const ICON_SOURCE: &str = r"C:\icons\work.ico";
const AUMID: &str = "22EB8429C9C8096C";

struct Machine {
    sys: FakeSystem,
    backend: MockBackend,
    /// (path, original bytes) of every shortcut on the machine.
    shortcuts: Vec<(String, Vec<u8>)>,
}

fn floorp_lnk() -> Vec<u8> {
    SampleLnk::new(FLOORP)
        .description("Fast and private web browsing")
        .aumid(AUMID)
        .build()
}

fn machine() -> Machine {
    let shortcuts: Vec<(String, Vec<u8>)> = vec![
        (format!(r"{PUBLIC_DESKTOP}\Floorp.lnk"), floorp_lnk()),
        (format!(r"{START}\Floorp.lnk"), floorp_lnk()),
        (format!(r"{COMMON}\Floorp.lnk"), floorp_lnk()),
        (format!(r"{PINNED}\Floorp.lnk"), floorp_lnk()),
        // not the browser itself: must never be touched
        (
            format!(r"{COMMON}\Floorp Private Browsing.lnk"),
            SampleLnk::new(r"C:\Program Files\Ablaze Floorp\private_browsing.exe").build(),
        ),
    ];
    let mut sys = FakeSystem::windows()
        .env("PUBLIC", r"C:\Users\Public")
        .env("ProgramData", r"C:\ProgramData")
        .dir(r"C:\Users\tester\Desktop")
        .file(FLOORP, "")
        .file(
            r"C:\Program Files\Ablaze Floorp\application.ini",
            "[App]\nName=Floorp\n",
        )
        .file_bytes(ICON_SOURCE, &sample_ico());
    let mut backend = MockBackend::new();
    // the folders that exist on a real machine
    for dir in [
        r"C:\Users\tester\AppData\Local\browser-forge",
        r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
    ] {
        backend.files.seed_dir(Path::new(dir));
    }
    for (path, bytes) in &shortcuts {
        sys = sys.file_bytes(path, bytes);
        backend.files.seed_bytes(Path::new(path), bytes);
    }
    Machine {
        sys,
        backend,
        shortcuts,
    }
}

fn profiles() -> Vec<Profile> {
    vec![
        Profile {
            dir: "abc.default-release".into(),
            name: Some("default-release".into()),
            path: PathBuf::from(r"C:\profiles\abc"),
            is_default: true,
        },
        Profile {
            dir: "xyz.Work".into(),
            name: Some("Work (private)".into()),
            path: PathBuf::from(r"C:\profiles\xyz"),
            is_default: false,
        },
    ]
}

/// Plans `features` for a browser on the machine as it is now.
fn plan(
    m: &Machine,
    id: &str,
    features: &[&str],
    overrides: &[&str],
    allow_synced: bool,
) -> (ShortcutPlan, Option<detect::PreparedIcon>) {
    let cat = Catalog::embedded().unwrap();
    let found = detect_browsers(&cat, &m.sys);
    let installed = found.iter().find(|b| b.id == id).unwrap();
    let def = cat.browser(id).unwrap();
    let scan = find_shortcuts(&m.sys, def, installed);
    let icon = prepare_icon(&m.sys, ICON_SOURCE);
    let overrides: Vec<ParamOverride> = overrides
        .iter()
        .map(|o| ParamOverride::parse(o).unwrap())
        .collect();
    let ids: Vec<String> = features.iter().map(|s| (*s).to_owned()).collect();
    let profiles = profiles();
    let plan = plan_shortcuts(
        &cat,
        &ids,
        &ShortcutInput {
            browser: def,
            installed: Some(installed),
            scan: &scan,
            icon: Some(&icon),
            profiles: &profiles,
            allow_synced,
            overrides: &overrides,
        },
    );
    (plan, icon.ok())
}

const ICON_PARAM: &str = r"app.custom-icon.icon=C:\icons\work.ico";

fn apply(
    m: &mut Machine,
    id: &str,
    plan: &ShortcutPlan,
    icon: Option<&detect::PreparedIcon>,
) -> Result<adapters::apply::ApplyOutcome, ApplyError> {
    let def = Catalog::embedded().unwrap().browser(id).unwrap().clone();
    apply_shortcuts(&mut m.backend, &def, plan, icon, "0.1.0-test", opts())
}

fn opts() -> ApplyOptions<'static> {
    ApplyOptions::default()
}

fn revert(m: &mut Machine, browser: &str) -> Result<adapters::apply::RevertOutcome, ApplyError> {
    revert_with(
        &mut m.backend,
        &Selector {
            browser: Some(browser.into()),
            ..Selector::default()
        },
        opts(),
    )
}

fn files(m: &Machine) -> FilesSnapshot {
    m.backend.files.snapshot()
}

/// Compares two file systems and, if they differ, says where (not the whole content).
#[track_caller]
fn assert_same(now: &FilesSnapshot, before: &FilesSnapshot, why: &str) {
    let mut problems = Vec::new();
    for (k, v) in &now.0 {
        match before.0.get(k) {
            None => problems.push(format!("new file {k}")),
            Some(b) if b != v => problems.push(format!("changed file {k}")),
            _ => {}
        }
    }
    for k in before.0.keys().filter(|k| !now.0.contains_key(*k)) {
        problems.push(format!("missing file {k}"));
    }
    for d in now.1.difference(&before.1) {
        problems.push(format!("new directory {d}"));
    }
    for d in before.1.difference(&now.1) {
        problems.push(format!("missing directory {d}"));
    }
    assert!(problems.is_empty(), "{why}: {problems:#?}");
}

fn bytes(m: &Machine, path: &str) -> Vec<u8> {
    m.backend.files.bytes(Path::new(path)).unwrap()
}

// ---------------------------------------------------------------- icon and description

#[test]
fn a_new_icon_is_set_on_every_shortcut_and_reverted_byte_for_byte() {
    let mut m = machine();
    let original = files(&m);
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    assert_eq!(plan.to_write().count(), 4);
    let out = apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    assert_eq!(out.written, 4);
    assert_eq!(out.backups.len(), 4);

    let dest = icon.as_ref().unwrap().dest.clone();
    assert_eq!(m.backend.files.bytes(&dest).unwrap(), sample_ico());
    for (path, before) in &m.shortcuts[..4] {
        let now = Lnk::parse(&bytes(&m, path)).unwrap();
        let old = Lnk::parse(before).unwrap();
        assert_eq!(now.icon(), Some((dest.to_str().unwrap(), 0)), "{path}");
        // Nothing that identifies the shortcut changed.
        assert_eq!(now.aumid().as_deref(), Some(AUMID));
        assert_eq!(now.target(), old.target());
        assert_eq!(now.arguments(), old.arguments());
        assert_eq!(now.description(), old.description());
    }
    // The private-browsing shortcut is not touched at all.
    let (private_path, private_bytes) = &m.shortcuts[4];
    assert_eq!(&bytes(&m, private_path), private_bytes);
    // Every original was copied verbatim, and the state holds it too.
    for (_, before) in &m.shortcuts[..4] {
        assert!(m
            .backend
            .storage
            .binary_backups
            .iter()
            .any(|(_, b)| b == before));
    }
    let (st, _) = read_state(&mut m.backend).unwrap();
    assert_eq!(st.version, 2);
    assert!(st
        .records
        .iter()
        .all(|r| r.status == Status::Applied && r.name == "shortcut"));

    let r = revert(&mut m, "floorp").unwrap();
    assert_eq!(r.restored, 4);
    assert!(r.changed_files.is_empty());
    assert_same(
        &files(&m),
        &original,
        "shortcuts and icon file are as before",
    );
    let (st, _) = read_state(&mut m.backend).unwrap();
    assert!(st.records.iter().all(|r| r.status == Status::Reverted));
}

#[test]
fn the_name_sets_the_description_and_never_the_file_name() {
    let mut m = machine();
    let original = files(&m);
    let (plan, icon) = plan(
        &m,
        "floorp",
        &["app.custom-name"],
        &["app.custom-name.name=Work"],
        false,
    );
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    let desktop = format!(r"{PUBLIC_DESKTOP}\Floorp.lnk");
    assert_eq!(
        Lnk::parse(&bytes(&m, &desktop)).unwrap().description(),
        Some("Work")
    );
    // The pinned shortcut keeps everything, name included.
    let pinned = format!(r"{PINNED}\Floorp.lnk");
    assert_eq!(bytes(&m, &pinned), m.shortcuts[3].1);
    assert!(m.backend.files.bytes(Path::new(&desktop)).is_some());
    revert(&mut m, "floorp").unwrap();
    assert_same(&files(&m), &original, "files");
}

#[test]
fn the_pinned_shortcut_gets_only_the_icon() {
    let mut m = machine();
    let (plan, icon) = plan(
        &m,
        "floorp",
        &["app.custom-icon", "app.custom-name"],
        &[ICON_PARAM, "app.custom-name.name=Work"],
        false,
    );
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    let pinned = Lnk::parse(&bytes(&m, &format!(r"{PINNED}\Floorp.lnk"))).unwrap();
    let old = Lnk::parse(&m.shortcuts[3].1).unwrap();
    assert!(pinned.icon().is_some());
    assert_eq!(pinned.description(), old.description());
    assert_eq!(pinned.arguments(), old.arguments());
    assert_eq!(pinned.aumid().as_deref(), Some(AUMID));
}

#[test]
fn an_unchanged_plan_writes_nothing() {
    let mut m = machine();
    let (first, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    apply(&mut m, "floorp", &first, icon.as_ref()).unwrap();
    let after_first = files(&m);
    let events = m.backend.events().len();
    // The machine as it is now: the detection sees the shortcuts with the new icon.
    let paths: Vec<String> = m.shortcuts.iter().map(|(p, _)| p.clone()).collect();
    for p in &paths {
        let b = bytes(&m, p);
        m.sys = m.sys.clone().file_bytes(p, &b);
    }
    let (again, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    assert_eq!(again.to_write().count(), 0);
    let out = apply(&mut m, "floorp", &again, icon.as_ref()).unwrap();
    assert_eq!(out.written, 0);
    assert_eq!(files(&m), after_first);
    assert_eq!(m.backend.events().len(), events, "no write at all");
}

// ---------------------------------------------------------------- launchers

#[test]
fn launchers_are_created_in_the_browser_forge_folder_and_removed_with_it() {
    let mut m = machine();
    let original = files(&m);
    let (plan, icon) = plan(
        &m,
        "floorp",
        &["app.profile-launchers", "app.custom-icon"],
        &[ICON_PARAM],
        false,
    );
    let launchers: Vec<_> = plan
        .to_write()
        .filter(|o| matches!(o.kind, planner::ShortcutKind::Create { .. }))
        .collect();
    assert_eq!(launchers.len(), 2);
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    let folder = format!(r"{START}\Browser Forge");
    assert!(m.backend.files.dir_exists(Path::new(&folder)));
    let made = bytes(&m, &format!(r"{folder}\Floorp - default-release.lnk"));
    let lnk = Lnk::parse(&made).unwrap();
    assert_eq!(lnk.arguments(), Some("-P default-release --no-remote"));
    assert_eq!(lnk.aumid().as_deref(), Some(AUMID));
    assert_eq!(lnk.target().as_deref(), Some(FLOORP));
    let work = Lnk::parse(&bytes(
        &m,
        &format!(r"{folder}\Floorp - Work (private).lnk"),
    ))
    .unwrap();
    assert_eq!(work.arguments(), Some(r#"-P "Work (private)" --no-remote"#));
    // The folder is recorded as created by Browser Forge.
    let (st, _) = read_state(&mut m.backend).unwrap();
    assert!(st
        .records
        .iter()
        .any(|r| r.created_keys.iter().any(|k| k.ends_with("Browser Forge"))));

    let r = revert(&mut m, "floorp").unwrap();
    assert!(r.keys_removed >= 1, "the folder is removed again");
    assert_same(&files(&m), &original, "files");
}

#[test]
fn a_folder_with_something_else_in_it_is_kept() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.profile-launchers"], &[], false);
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    let folder = format!(r"{START}\Browser Forge");
    m.backend
        .files
        .seed_bytes(Path::new(&format!(r"{folder}\Mine.lnk")), &floorp_lnk());
    revert(&mut m, "floorp").unwrap();
    assert!(m
        .backend
        .files
        .bytes(Path::new(&format!(r"{folder}\Mine.lnk")))
        .is_some());
    assert!(m.backend.files.dir_exists(Path::new(&folder)));
}

// ---------------------------------------------------------------- safety

#[test]
fn a_shortcut_that_changed_since_the_plan_stops_everything() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    // Somebody edits one of the shortcuts after the plan was made.
    let path = format!(r"{START}\Floorp.lnk");
    let mut edited = Lnk::parse(&bytes(&m, &path)).unwrap();
    edited.set_description(Some("changed by hand")).unwrap();
    m.backend
        .files
        .seed_bytes(Path::new(&path), &edited.to_bytes());
    let before = files(&m);
    let e = apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap_err();
    assert!(matches!(e, ApplyError::FileChangedSincePlan { .. }), "{e}");
    assert_same(
        &files(&m),
        &before,
        "nothing was written, not even the icon",
    );
    assert!(m.backend.storage.state.is_none() && m.backend.storage.binary_backups.is_empty());
}

#[test]
fn an_existing_launcher_is_never_overwritten() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.profile-launchers"], &[], false);
    let target = format!(r"{START}\Browser Forge\Floorp - default-release.lnk");
    m.backend.files.seed_bytes(Path::new(&target), b"mine");
    let before = files(&m);
    let e = apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap_err();
    assert!(matches!(e, ApplyError::FileChangedSincePlan { .. }), "{e}");
    assert_same(&files(&m), &before, "files");
}

#[test]
fn a_machine_wide_shortcut_needs_an_administrator_a_user_one_does_not() {
    let mut m = machine();
    m.backend.elevated = false;
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    assert!(plan.requires_admin);
    let before = files(&m);
    assert!(matches!(
        apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap_err(),
        ApplyError::NotElevated
    ));
    assert_same(&files(&m), &before, "files");
    // Without the machine-wide shortcuts the same user can do it.
    let mut only_user = plan.clone();
    only_user.ops.retain(|o| !o.machine_wide);
    only_user.requires_admin = false;
    assert!(apply(&mut m, "floorp", &only_user, icon.as_ref()).is_ok());
}

#[test]
fn the_icon_file_must_be_the_prepared_one() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    let before = files(&m);
    assert!(matches!(
        apply(&mut m, "floorp", &plan, None).unwrap_err(),
        ApplyError::BadPlan(_)
    ));
    let mut wrong = icon.clone().unwrap();
    wrong.bytes = vec![1, 2, 3];
    assert!(matches!(
        apply(&mut m, "floorp", &plan, Some(&wrong)).unwrap_err(),
        ApplyError::BadPlan(_)
    ));
    assert_same(&files(&m), &before, "files");
    // A different file already at the icon's place is not replaced.
    let dest = icon.as_ref().unwrap().dest.clone();
    m.backend.files.seed_bytes(&dest, b"something else");
    assert!(matches!(
        apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap_err(),
        ApplyError::BadPlan(_)
    ));
    assert_eq!(bytes(&m, dest.to_str().unwrap()), b"something else");
}

#[test]
fn only_allowed_browsers_and_flags_pass_the_gate() {
    let cat = Catalog::embedded().unwrap();
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    for id in ["firefox-esr", "firefox-nightly"] {
        let mut p = plan.clone();
        p.browser = id.into();
        let e = apply_shortcuts(
            &mut m.backend,
            cat.browser(id).unwrap(),
            &p,
            icon.as_ref(),
            "t",
            opts(),
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::Unsupported(_)), "{id}: {e}");
    }
    for id in ["firefox", "firefox-dev"] {
        let mut p = plan.clone();
        p.browser = id.into();
        let e = apply_shortcuts(
            &mut m.backend,
            cat.browser(id).unwrap(),
            &p,
            icon.as_ref(),
            "t",
            opts(),
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::FirefoxNotConfirmed(_)), "{id}: {e}");
    }
    let mut p = plan.clone();
    p.browser = "chrome".into();
    let e = apply_shortcuts(
        &mut m.backend,
        cat.browser("chrome").unwrap(),
        &p,
        icon.as_ref(),
        "t",
        opts(),
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::ChromeNotConfirmed), "{e}");
    assert!(m.backend.storage.state.is_none());
}

// ---------------------------------------------------------------- revert corner cases

#[test]
fn a_shortcut_changed_after_the_apply_is_left_alone_and_the_icon_stays() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    let path = format!(r"{START}\Floorp.lnk");
    let mut edited = Lnk::parse(&bytes(&m, &path)).unwrap();
    edited.set_description(Some("edited later")).unwrap();
    let edited_bytes = edited.to_bytes();
    m.backend.files.seed_bytes(Path::new(&path), &edited_bytes);
    let r = revert(&mut m, "floorp").unwrap();
    assert_eq!(r.restored, 3);
    assert_eq!(r.changed_files.len(), 1, "{:?}", r.changed_files);
    assert_eq!(
        bytes(&m, &path),
        edited_bytes,
        "the edited shortcut is untouched"
    );
    // That shortcut still points to the icon, so the icon file stays.
    let dest = icon.unwrap().dest;
    assert!(m.backend.files.bytes(&dest).is_some());
}

#[test]
fn a_shortcut_that_already_has_its_original_again_counts_as_original() {
    let mut m = machine();
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap();
    // The user restored one shortcut by hand (for example from the backup).
    let path = format!(r"{START}\Floorp.lnk");
    let original = m.shortcuts[1].1.clone();
    m.backend.files.seed_bytes(Path::new(&path), &original);
    let r = revert(&mut m, "floorp").unwrap();
    assert_eq!((r.restored, r.already_original), (3, 1));
    assert_eq!(sha256_hex(&bytes(&m, &path)), sha256_hex(&original));
}

#[test]
fn the_icon_file_is_shared_and_removed_with_the_last_user() {
    // Zen has its own shortcut and uses the same icon file as Floorp.
    let mut m = machine();
    let zen = SampleLnk::new(ZEN).aumid("F0DC299D809B9700").build();
    let zen_path = format!(r"{COMMON}\Zen.lnk");
    m.sys = m
        .sys
        .clone()
        .file(ZEN, "")
        .file(
            r"C:\Program Files\Zen Browser\application.ini",
            "[App]\nName=Zen\n",
        )
        .file_bytes(&zen_path, &zen);
    m.backend.files.seed_bytes(Path::new(&zen_path), &zen);
    let (fp, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    apply(&mut m, "floorp", &fp, icon.as_ref()).unwrap();
    let (zp, zicon) = plan(&m, "zen", &["app.custom-icon"], &[ICON_PARAM], false);
    assert_eq!(zp.to_write().count(), 1);
    apply(&mut m, "zen", &zp, zicon.as_ref()).unwrap();
    let dest = icon.unwrap().dest;
    revert(&mut m, "floorp").unwrap();
    assert!(m.backend.files.bytes(&dest).is_some(), "Zen still uses it");
    revert(&mut m, "zen").unwrap();
    assert!(
        m.backend.files.bytes(&dest).is_none(),
        "nobody uses it any more"
    );
    assert_eq!(bytes(&m, &zen_path), zen);
}

#[test]
fn a_failure_half_way_is_reported_and_can_be_reverted() {
    let mut m = machine();
    let original = files(&m);
    let (plan, icon) = plan(&m, "floorp", &["app.custom-icon"], &[ICON_PARAM], false);
    // the icon file is the first write; then two shortcuts succeed and the third fails
    m.backend.files.fail_writes_after(3);
    let e = apply(&mut m, "floorp", &plan, icon.as_ref()).unwrap_err();
    assert!(
        matches!(
            e,
            ApplyError::Partial {
                done: 2,
                total: 4,
                ..
            }
        ),
        "{e}"
    );
    assert!(e.to_string().contains("revert --browser floorp"));
    let (st, _) = read_state(&mut m.backend).unwrap();
    assert_eq!(
        st.records
            .iter()
            .filter(|r| r.status == Status::Applied)
            .count(),
        2
    );
    m.backend.files.fail_writes_after(1000);
    let r = revert(&mut m, "floorp").unwrap();
    assert_eq!(r.restored, 2);
    assert_same(&files(&m), &original, "the pending ones were never written");
}
