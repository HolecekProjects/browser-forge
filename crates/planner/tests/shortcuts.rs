//! Planning shortcut changes from the real catalog features (`app.custom-icon`, `app.custom-name`,
//! `app.profile-launchers`) and shortcuts given as data.

use catalog::Catalog;
use detect::{InstalledBrowser, Place, PreparedIcon, Profile, Scope, ShortcutFile, ShortcutScan};
use planner::{plan_shortcuts, Action, ParamOverride, ShortcutInput, ShortcutKind, ShortcutPlan};
use std::path::PathBuf;

const EXE: &str = r"C:\Program Files\Ablaze Floorp\floorp.exe";
const ICON_DEST: &str = r"C:\Users\tester\AppData\Local\browser-forge\icons\0123456789abcdef.ico";

fn installed(id: &str) -> InstalledBrowser {
    InstalledBrowser {
        id: id.into(),
        name: id.into(),
        engine: "gecko".into(),
        scope: Scope::Machine,
        install_dir: PathBuf::from(r"C:\Program Files\Ablaze Floorp"),
        exe: PathBuf::from(EXE),
        version: Some("12.21.0".into()),
        found_via: vec![],
        user_data: None,
        profiles: vec![],
    }
}

fn file(path: &str, place: Place, machine_wide: bool) -> ShortcutFile {
    ShortcutFile {
        path: PathBuf::from(path),
        place,
        machine_wide,
        synced: false,
        target: EXE.into(),
        arguments: None,
        description: Some("Fast and private web browsing".into()),
        icon: None,
        aumid: Some("22EB8429C9C8096C".into()),
        sha256: "aa".repeat(32),
    }
}

fn scan() -> ShortcutScan {
    ShortcutScan {
        files: vec![
            file(r"C:\Users\Public\Desktop\Floorp.lnk", Place::Desktop, true),
            file(
                r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Floorp.lnk",
                Place::StartMenu,
                false,
            ),
            file(
                r"C:\Users\tester\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Floorp.lnk",
                Place::Taskbar,
                false,
            ),
        ],
        launcher_dir: Some(PathBuf::from(
            r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Browser Forge",
        )),
    }
}

fn icon() -> Result<PreparedIcon, String> {
    Ok(PreparedIcon {
        source: PathBuf::from(r"C:\icons\work.ico"),
        bytes: vec![1, 2, 3],
        sha256: "01".repeat(32),
        dest: PathBuf::from(ICON_DEST),
        sizes: vec![(16, 16), (32, 32), (48, 48), (256, 256)],
        warnings: vec![],
    })
}

fn profile(dir: &str, name: Option<&str>) -> Profile {
    Profile {
        dir: dir.into(),
        name: name.map(str::to_owned),
        path: PathBuf::from(format!(r"C:\profiles\{dir}")),
        is_default: true,
    }
}

fn run(
    browser: &str,
    features: &[&str],
    scan: &ShortcutScan,
    icon: Option<&Result<PreparedIcon, String>>,
    profiles: &[Profile],
    allow_synced: bool,
    overrides: &[&str],
) -> ShortcutPlan {
    let cat = Catalog::embedded().unwrap();
    let inst = installed(browser);
    let overrides: Vec<ParamOverride> = overrides
        .iter()
        .map(|o| ParamOverride::parse(o).unwrap())
        .collect();
    let ids: Vec<String> = features.iter().map(|s| (*s).to_owned()).collect();
    plan_shortcuts(
        &cat,
        &ids,
        &ShortcutInput {
            browser: cat.browser(browser).unwrap(),
            installed: Some(&inst),
            scan,
            icon,
            profiles,
            allow_synced,
            overrides: &overrides,
        },
    )
}

#[test]
fn parameters_are_parsed_from_feature_dot_param_equals_value() {
    let p = ParamOverride::parse(r"app.custom-icon.icon=C:\a b\c.ico").unwrap();
    assert_eq!(
        (p.feature.as_str(), p.param.as_str(), p.value.as_str()),
        ("app.custom-icon", "icon", r"C:\a b\c.ico")
    );
    assert!(ParamOverride::parse("nothing").is_err());
    assert!(ParamOverride::parse("=x").is_err());
    assert!(ParamOverride::parse("icon=x").is_err());
}

#[test]
fn a_new_icon_changes_every_shortcut_and_nothing_else() {
    let icon = icon();
    let p = run(
        "floorp",
        &["app.custom-icon"],
        &scan(),
        Some(&icon),
        &[],
        false,
        &[r"app.custom-icon.icon=C:\icons\work.ico"],
    );
    assert_eq!(p.ops.len(), 3);
    for op in &p.ops {
        assert_eq!(op.action, Action::Change, "{}", op.path.display());
        assert_eq!(op.after.icon.as_deref(), Some(ICON_DEST));
        // Nothing but the icon differs: description and arguments are as they were.
        assert_eq!(op.after.description, op.before.description);
        assert_eq!(op.after.arguments, op.before.arguments);
        assert_eq!(op.aumid.as_deref(), Some("22EB8429C9C8096C"));
        assert_eq!(op.kind, ShortcutKind::Edit);
    }
    assert!(p.requires_admin, "the public desktop shortcut needs it");
    assert_eq!(p.icon.as_ref().unwrap().dest, PathBuf::from(ICON_DEST));
}

#[test]
fn a_shortcut_that_already_has_the_icon_is_unchanged() {
    let icon = icon();
    let mut s = scan();
    for f in &mut s.files {
        f.icon = Some((ICON_DEST.to_ascii_uppercase(), 0));
    }
    let p = run(
        "floorp",
        &["app.custom-icon"],
        &s,
        Some(&icon),
        &[],
        false,
        &[],
    );
    assert!(p.ops.iter().all(|o| o.action == Action::Unchanged));
    assert!(!p.requires_admin);
    assert_eq!(p.to_write().count(), 0);
}

#[test]
fn the_name_is_a_description_and_a_pinned_shortcut_keeps_its_name() {
    let p = run(
        "floorp",
        &["app.custom-name"],
        &scan(),
        None,
        &[],
        false,
        &["app.custom-name.name=Work"],
    );
    let by_place = |place: Place| p.ops.iter().find(|o| o.place == place).unwrap();
    let desktop = by_place(Place::Desktop);
    assert_eq!(desktop.after.description.as_deref(), Some("Work"));
    assert_eq!(desktop.after.icon, desktop.before.icon);
    // The path (the file name) is never changed.
    assert_eq!(
        desktop.path,
        PathBuf::from(r"C:\Users\Public\Desktop\Floorp.lnk")
    );
    let pinned = by_place(Place::Taskbar);
    assert_eq!(pinned.action, Action::Unchanged);
    assert_eq!(pinned.after, pinned.before);
    assert!(p
        .messages
        .iter()
        .any(|m| m.text.contains("pinned to the taskbar keeps its name")));
}

#[test]
fn a_pinned_shortcut_gets_the_icon_but_not_the_name() {
    let icon = icon();
    let p = run(
        "floorp",
        &["app.custom-icon", "app.custom-name"],
        &scan(),
        Some(&icon),
        &[],
        false,
        &[
            r"app.custom-icon.icon=C:\icons\work.ico",
            "app.custom-name.name=Work",
        ],
    );
    let pinned = p.ops.iter().find(|o| o.place == Place::Taskbar).unwrap();
    assert_eq!(pinned.after.icon.as_deref(), Some(ICON_DEST));
    assert_eq!(pinned.after.description, pinned.before.description);
    assert_eq!(pinned.after.arguments, pinned.before.arguments);
}

#[test]
fn synced_folders_are_skipped_unless_allowed() {
    let icon = icon();
    let mut s = scan();
    s.files[0].synced = true;
    let skipped = run(
        "floorp",
        &["app.custom-icon"],
        &s,
        Some(&icon),
        &[],
        false,
        &[r"app.custom-icon.icon=C:\icons\work.ico"],
    );
    let op = &skipped.ops[0];
    assert_eq!(op.action, Action::KeepExisting);
    assert!(op
        .skipped
        .as_deref()
        .unwrap()
        .contains("--allow-synced-folders"));
    assert_eq!(skipped.to_write().count(), 2);
    assert!(
        !skipped.requires_admin,
        "the skipped one was the machine-wide one"
    );
    let allowed = run(
        "floorp",
        &["app.custom-icon"],
        &s,
        Some(&icon),
        &[],
        true,
        &[r"app.custom-icon.icon=C:\icons\work.ico"],
    );
    assert_eq!(allowed.ops[0].action, Action::Change);
    assert!(allowed.ops[0].skipped.is_none());
}

#[test]
fn built_in_icons_and_bad_icons_are_reported_not_applied() {
    // The default parameter is a built-in set, which is not available yet.
    let p = run(
        "floorp",
        &["app.custom-icon"],
        &scan(),
        None,
        &[],
        false,
        &[],
    );
    assert!(p.ops.iter().all(|o| o.action == Action::Unchanged));
    assert!(p
        .messages
        .iter()
        .any(|m| m.text.contains("built-in icons are not available yet")));
    let bad: Result<PreparedIcon, String> = Err("C:\\x.ico: not an .ico file".into());
    let p = run(
        "floorp",
        &["app.custom-icon"],
        &scan(),
        Some(&bad),
        &[],
        false,
        &[r"app.custom-icon.icon=C:\x.ico"],
    );
    assert!(p.ops.iter().all(|o| o.action == Action::Unchanged));
    assert!(p.messages.iter().any(|m| m.text.contains("icon not used")));
    // An unknown parameter is pointed out.
    let p = run(
        "floorp",
        &["app.custom-icon"],
        &scan(),
        None,
        &[],
        false,
        &["app.custom-icon.colour=red"],
    );
    assert!(p
        .messages
        .iter()
        .any(|m| m.text.contains("no parameter 'colour'")));
}

#[test]
fn gecko_launchers_use_the_profile_name_and_are_created_in_the_browser_forge_folder() {
    let icon = icon();
    let profiles = [
        profile("abc.default-release", Some("default-release")),
        profile("xyz.Work", Some("Work (private)")),
    ];
    let p = run(
        "floorp",
        &["app.profile-launchers", "app.custom-icon"],
        &scan(),
        Some(&icon),
        &profiles,
        false,
        &[r"app.custom-icon.icon=C:\icons\work.ico"],
    );
    let created: Vec<_> = p
        .ops
        .iter()
        .filter(|o| matches!(o.kind, ShortcutKind::Create { .. }))
        .collect();
    assert_eq!(created.len(), 2);
    let dir = PathBuf::from(
        r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Browser Forge",
    );
    for op in &created {
        assert_eq!(op.path.parent().unwrap(), dir);
        assert_eq!(op.action, Action::Add);
        assert_eq!(op.after.icon.as_deref(), Some(ICON_DEST));
        assert_eq!(op.aumid.as_deref(), Some("22EB8429C9C8096C"));
        assert!(op.sha256.is_empty());
        // The copy is made from the user's own Start menu shortcut.
        let ShortcutKind::Create { base, .. } = &op.kind else {
            unreachable!()
        };
        assert!(base
            .to_string_lossy()
            .contains(r"Roaming\Microsoft\Windows\Start Menu"));
    }
    assert_eq!(
        created[0].after.arguments.as_deref(),
        Some("-P default-release --no-remote")
    );
    assert_eq!(
        created[1].after.arguments.as_deref(),
        Some(r#"-P "Work (private)" --no-remote"#)
    );
    assert!(created[1]
        .path
        .to_string_lossy()
        .replace('\\', "/")
        .ends_with("Browser Forge/Floorp - Work (private).lnk"));
}

#[test]
fn chromium_launchers_use_the_profile_folder_and_keep_the_existing_arguments() {
    let mut s = scan();
    s.files[1].arguments = Some("--source-shortcut-location=start-menu".into());
    let p = run(
        "chrome",
        &["app.profile-launchers", "app.custom-name"],
        &s,
        None,
        &[profile("Profile 1", Some("Work"))],
        false,
        &["app.custom-name.name=Mail"],
    );
    let op = p
        .ops
        .iter()
        .find(|o| matches!(o.kind, ShortcutKind::Create { .. }))
        .unwrap();
    assert_eq!(
        op.after.arguments.as_deref(),
        Some(r#"--source-shortcut-location=start-menu --profile-directory="Profile 1""#)
    );
    assert_eq!(op.after.description.as_deref(), Some("Mail - Profile 1"));
    assert!(op
        .path
        .to_string_lossy()
        .replace('\\', "/")
        .ends_with("Browser Forge/Mail - Profile 1.lnk"));
}

#[test]
fn an_existing_launcher_is_not_created_again_and_no_base_means_no_launchers() {
    let profiles = [profile("abc.default-release", Some("default-release"))];
    let mut s = scan();
    s.files.push(file(
        r"C:\Users\tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Browser Forge\Floorp - default-release.lnk",
        Place::StartMenu,
        false,
    ));
    let p = run(
        "floorp",
        &["app.profile-launchers"],
        &s,
        None,
        &profiles,
        false,
        &[],
    );
    assert!(p.ops.iter().all(|o| matches!(o.kind, ShortcutKind::Edit)));
    assert!(p.messages.iter().any(|m| m.text.contains("already exists")));

    let only_pin = ShortcutScan {
        files: vec![file(r"C:\pin.lnk", Place::Taskbar, false)],
        launcher_dir: scan().launcher_dir,
    };
    let p = run(
        "floorp",
        &["app.profile-launchers"],
        &only_pin,
        None,
        &profiles,
        false,
        &[],
    );
    assert!(p.ops.iter().all(|o| matches!(o.kind, ShortcutKind::Edit)));
    assert!(p
        .messages
        .iter()
        .any(|m| m.text.contains("no shortcut to copy")));
}

#[test]
fn no_shortcut_feature_means_an_empty_plan() {
    let p = run("floorp", &["ai.assistant"], &scan(), None, &[], false, &[]);
    assert!(p.ops.is_empty() && p.messages.is_empty());
}

#[test]
fn a_launch_switch_of_another_feature_is_added_to_the_launcher_not_put_in_its_place() {
    // Task 0021: `privacy.hyperlink-pings` adds `--no-pings`; the launcher must keep its
    // `--profile-directory`, whatever the order of the features.
    for features in [
        ["app.profile-launchers", "privacy.hyperlink-pings"],
        ["privacy.hyperlink-pings", "app.profile-launchers"],
    ] {
        let p = run(
            "chrome",
            &features,
            &scan(),
            None,
            &[profile("Profile 1", Some("Work"))],
            false,
            &[],
        );
        let op = p
            .ops
            .iter()
            .find(|o| matches!(o.kind, ShortcutKind::Create { .. }))
            .unwrap();
        let args = op.after.arguments.as_deref().unwrap_or_default();
        assert!(
            args.contains(r#"--profile-directory="Profile 1""#) && args.contains("--no-pings"),
            "{features:?}: {args}"
        );
    }
}
