//! Detection against an in-memory machine. Nothing here touches the real registry or disk.

use catalog::Catalog;
use detect::testing::FakeSystem;
use detect::{
    chromium_profiles, detect_browsers, expand_env, gecko_profiles, parse_ini,
    read_chromium_policies, read_gecko_state, Hive, InstalledBrowser, Level, Scope,
};
use std::path::Path;

const PF: &str = r"C:\Program Files";
const PF86: &str = r"C:\Program Files (x86)";
const LAD: &str = r"C:\Users\tester\AppData\Local";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

fn detect(sys: &FakeSystem) -> Vec<InstalledBrowser> {
    detect_browsers(&Catalog::embedded().unwrap(), sys)
}

fn ids(found: &[InstalledBrowser]) -> Vec<(&str, Scope)> {
    found.iter().map(|b| (b.id.as_str(), b.scope)).collect()
}

fn exe(sys: FakeSystem, dir: &str, name: &str) -> FakeSystem {
    sys.file(&format!(r"{dir}\{name}"), "")
}

#[test]
fn nothing_installed() {
    assert!(detect(&FakeSystem::windows()).is_empty());
}

#[test]
fn chrome_machine_wide_with_version_and_profiles() {
    let app = format!(r"{PF}\Google\Chrome\Application");
    let data = format!(r"{LAD}\Google\Chrome\User Data");
    let sys = exe(FakeSystem::windows(), &app, "chrome.exe")
        .dir(&format!(r"{app}\9.0.0.1"))
        .dir(&format!(r"{app}\130.0.6723.92"))
        .dir(&format!(r"{app}\Locales"))
        .file(
            &format!(r"{data}\Local State"),
            r#"{"profile":{"last_used":"Profile 1","info_cache":{
                "Default":{"name":"Person 1"},"Profile 1":{"name":"Work"},"Profile 9":{"name":"Gone"}}}}"#,
        )
        .file(&format!(r"{data}\Default\Preferences"), "{}")
        .file(&format!(r"{data}\Profile 1\Preferences"), "{}")
        .file(&format!(r"{data}\Profile 2\Preferences"), "{}")
        .dir(&format!(r"{data}\System Profile"));
    let found = detect(&sys);
    assert_eq!(ids(&found), [("chrome", Scope::Machine)]);
    let chrome = &found[0];
    assert_eq!(
        chrome.version.as_deref(),
        Some("130.0.6723.92"),
        "highest numeric version dir wins"
    );
    assert_eq!(chrome.found_via, ["known path"]);
    let profiles: Vec<_> = chrome
        .profiles
        .iter()
        .map(|p| (p.dir.as_str(), p.name.as_deref(), p.is_default))
        .collect();
    assert_eq!(
        profiles,
        [
            ("Default", Some("Person 1"), false),
            ("Profile 1", Some("Work"), true),
            ("Profile 2", None, false)
        ],
        "stale cache entry dropped, uncached profile added, System Profile ignored"
    );
}

#[test]
fn per_user_brave_next_to_a_machine_wide_install() {
    let machine = format!(r"{PF}\BraveSoftware\Brave-Browser\Application");
    let user = format!(r"{LAD}\BraveSoftware\Brave-Browser\Application");
    let sys = exe(
        exe(FakeSystem::windows(), &machine, "brave.exe"),
        &user,
        "brave.exe",
    )
    .reg_str(
        Hive::CurrentUser,
        &format!(r"{UNINSTALL}\Brave"),
        "DisplayName",
        "Brave",
    )
    .reg_str(
        Hive::CurrentUser,
        &format!(r"{UNINSTALL}\Brave"),
        "DisplayVersion",
        "1.80.1",
    )
    .reg_str(
        Hive::LocalMachine,
        &format!(r"{UNINSTALL}\Brave"),
        "DisplayName",
        "Brave",
    )
    .reg_str(
        Hive::LocalMachine,
        &format!(r"{UNINSTALL}\Brave"),
        "DisplayVersion",
        "1.79.0",
    );
    let found = detect(&sys);
    assert_eq!(
        ids(&found),
        [("brave", Scope::Machine), ("brave", Scope::User)]
    );
    assert_eq!(
        found[0].version.as_deref(),
        Some("1.79.0"),
        "HKLM entry belongs to the machine install"
    );
    assert_eq!(
        found[1].version.as_deref(),
        Some("1.80.1"),
        "HKCU entry belongs to the per-user install"
    );
}

#[test]
fn per_user_chromium_found_through_hkcu_install_location() {
    let dir = r"D:\Tools\Chromium\Application";
    let sys = exe(FakeSystem::windows(), dir, "chrome.exe")
        .env("USERPROFILE", r"D:\Tools")
        .reg_str(
            Hive::CurrentUser,
            &format!(r"{UNINSTALL}\Chromium"),
            "DisplayName",
            "Chromium",
        )
        .reg_str(
            Hive::CurrentUser,
            &format!(r"{UNINSTALL}\Chromium"),
            "DisplayVersion",
            "131.0.1",
        )
        .reg_str(
            Hive::CurrentUser,
            &format!(r"{UNINSTALL}\Chromium"),
            "InstallLocation",
            r"D:\Tools\Chromium",
        );
    let found = detect(&sys);
    assert_eq!(ids(&found), [("chromium", Scope::User)]);
    assert_eq!(found[0].version.as_deref(), Some("131.0.1"));
    assert_eq!(found[0].found_via, ["Uninstall (HKCU)"]);
}

#[test]
fn edge_is_found_in_program_files_x86() {
    let sys = exe(
        FakeSystem::windows(),
        &format!(r"{PF86}\Microsoft\Edge\Application"),
        "msedge.exe",
    );
    assert_eq!(ids(&detect(&sys)), [("edge", Scope::Machine)]);
}

#[test]
fn stale_uninstall_entries_do_not_count() {
    let sys = FakeSystem::windows()
        .reg_str(
            Hive::LocalMachine,
            &format!(r"{UNINSTALL}\Chrome"),
            "DisplayName",
            "Google Chrome",
        )
        .reg_str(
            Hive::LocalMachine,
            &format!(r"{UNINSTALL}\Chrome"),
            "InstallLocation",
            &format!(r"{PF}\Google\Chrome\Application"),
        );
    assert!(detect(&sys).is_empty());
}

#[test]
fn chrome_exe_in_a_chromium_directory_is_not_chrome() {
    let dir = format!(r"{LAD}\Chromium\Application");
    let sys = exe(FakeSystem::windows(), &dir, "chrome.exe").reg_str(
        Hive::CurrentUser,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe",
        "",
        &format!(r"{dir}\chrome.exe"),
    );
    assert_eq!(ids(&detect(&sys)), [("chromium", Scope::User)]);
}

fn firefox_machine() -> FakeSystem {
    let ff = format!(r"{PF}\Mozilla Firefox");
    let root = r"C:\Users\tester\AppData\Roaming\Mozilla\Firefox";
    exe(FakeSystem::windows(), &ff, "firefox.exe")
        .file(&format!(r"{ff}\application.ini"), "[App]\nName=Firefox\nVersion=131.0\n\n[Gecko]\nMinVersion=131.0\n")
        .file(
            &format!(r"{root}\profiles.ini"),
            "[Profile1]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n\n\
             [Profile0]\nName=dev-edition-default\nIsRelative=1\nPath=Profiles/xyz.dev-edition-default\n\n\
             [Profile2]\nName=gone\nIsRelative=1\nPath=Profiles/missing\n",
        )
        .dir(&format!(r"{root}\Profiles\abc.default-release"))
        .dir(&format!(r"{root}\Profiles\xyz.dev-edition-default"))
}

#[test]
fn firefox_version_and_default_profile() {
    let found = detect(&firefox_machine());
    assert_eq!(ids(&found), [("firefox", Scope::Machine)]);
    assert_eq!(found[0].version.as_deref(), Some("131.0"));
    let names: Vec<_> = found[0]
        .profiles
        .iter()
        .map(|p| (p.name.as_deref().unwrap(), p.is_default))
        .collect();
    assert_eq!(
        names,
        [("default-release", true), ("dev-edition-default", false)],
        "missing dir skipped"
    );
}

#[test]
fn firefox_esr_is_told_apart_by_its_registry_name() {
    let sys = firefox_machine().reg_str(
        Hive::LocalMachine,
        &format!(r"{UNINSTALL}\Mozilla Firefox 128 ESR"),
        "DisplayName",
        "Mozilla Firefox ESR (x64 en-US)",
    );
    assert_eq!(ids(&detect(&sys)), [("firefox-esr", Scope::Machine)]);
}

#[test]
fn developer_edition_uses_its_own_default_profile() {
    let sys = firefox_machine();
    let root = Path::new(r"C:\Users\tester\AppData\Roaming\Mozilla\Firefox");
    let dev = gecko_profiles(&sys, root, "firefox-dev");
    let default: Vec<_> = dev
        .iter()
        .filter(|p| p.is_default)
        .map(|p| p.name.as_deref().unwrap())
        .collect();
    assert_eq!(default, ["dev-edition-default"]);
}

#[test]
fn existing_policies_from_both_hives_and_levels() {
    let key = r"SOFTWARE\Policies\Google\Chrome";
    let sys = FakeSystem::windows()
        .reg_dword(Hive::LocalMachine, key, "ShowHomeButton", 1)
        .reg_dword(Hive::CurrentUser, key, "ShowHomeButton", 0)
        .reg_str(
            Hive::CurrentUser,
            key,
            "HomepageLocation",
            "https://example.org",
        )
        .reg_dword(
            Hive::CurrentUser,
            &format!(r"{key}\Recommended"),
            "BookmarkBarEnabled",
            1,
        )
        .reg_str(
            Hive::LocalMachine,
            &format!(r"{key}\ExtensionInstallForcelist"),
            "2",
            "b",
        )
        .reg_str(
            Hive::LocalMachine,
            &format!(r"{key}\ExtensionInstallForcelist"),
            "1",
            "a",
        );
    let cat = Catalog::embedded().unwrap();
    let entries = read_chromium_policies(&sys, cat.browser("chrome").unwrap());
    let find = |hive, level, name: &str| {
        entries
            .iter()
            .find(|e| e.hive == hive && e.level == level && e.name == name)
            .map(|e| e.value.clone())
    };
    assert_eq!(
        find(Hive::LocalMachine, Level::Mandatory, "ShowHomeButton"),
        Some(1.into())
    );
    assert_eq!(
        find(Hive::CurrentUser, Level::Mandatory, "ShowHomeButton"),
        Some(0.into())
    );
    assert_eq!(
        find(Hive::CurrentUser, Level::Mandatory, "HomepageLocation"),
        Some("https://example.org".into())
    );
    assert_eq!(
        find(Hive::CurrentUser, Level::Recommended, "BookmarkBarEnabled"),
        Some(1.into())
    );
    assert_eq!(
        find(
            Hive::LocalMachine,
            Level::Mandatory,
            "ExtensionInstallForcelist"
        ),
        Some(serde_json::json!(["a", "b"])),
        "list sub-key becomes an ordered array"
    );
    assert!(
        entries.iter().all(|e| e.name != "Recommended"),
        "the Recommended sub-key is a level, not a policy"
    );
}

#[test]
fn existing_policies_are_empty_without_keys() {
    let cat = Catalog::embedded().unwrap();
    assert!(
        read_chromium_policies(&FakeSystem::windows(), cat.browser("edge").unwrap()).is_empty()
    );
}

const FF_KEY: &str = r"SOFTWARE\Policies\Mozilla\Firefox";

fn gecko_state(sys: &FakeSystem, id: &str) -> detect::GeckoState {
    let cat = Catalog::embedded().unwrap();
    let found = detect(sys);
    let installed = found.iter().find(|b| b.id == id).unwrap();
    read_gecko_state(sys, cat.browser(id).unwrap(), installed)
}

fn names(state: &detect::GeckoState) -> Vec<&str> {
    state
        .registry_policies
        .iter()
        .map(|p| p.name.as_str())
        .collect()
}

#[test]
fn policies_json_is_read_next_to_the_registry_not_instead_of_it() {
    let plain = gecko_state(&firefox_machine(), "firefox");
    assert!(plain.registry_policies.is_empty() && plain.policies_json.is_none());
    let sys = firefox_machine()
        .reg_dword(Hive::LocalMachine, FF_KEY, "DisableTelemetry", 1)
        .file(
            &format!(r"{PF}\Mozilla Firefox\distribution\policies.json"),
            r#"{"policies":{}}"#,
        );
    let state = gecko_state(&sys, "firefox");
    assert_eq!(names(&state), ["DisableTelemetry"]);
    assert_eq!(state.registry_policies[0].value, serde_json::json!(1));
    assert_eq!(state.registry_policies[0].source, format!(r"HKLM\{FF_KEY}"));
    assert_eq!(state.policies_json.as_deref(), Some(r#"{"policies":{}}"#));
}

#[test]
fn an_empty_registry_key_is_ignored() {
    // The state of the real machine: Mozilla\Firefox with an empty Certificates sub-key.
    let sys = firefox_machine().reg_key(Hive::LocalMachine, &format!(r"{FF_KEY}\Certificates"));
    assert!(gecko_state(&sys, "firefox").registry_policies.is_empty());
    let bare = firefox_machine().reg_key(Hive::CurrentUser, FF_KEY);
    assert!(gecko_state(&bare, "firefox").registry_policies.is_empty());
}

#[test]
fn a_value_of_any_type_makes_the_key_non_empty() {
    // Gecko counts even "" and a multi-string as something; so does the detection.
    let empty_string = firefox_machine().reg_str(Hive::LocalMachine, FF_KEY, "Homepage", "");
    assert_eq!(names(&gecko_state(&empty_string, "firefox")), ["Homepage"]);
    let multi = firefox_machine().reg_value(
        Hive::LocalMachine,
        FF_KEY,
        "ExtensionSettings",
        detect::RegValue::Other,
    );
    assert_eq!(
        names(&gecko_state(&multi, "firefox")),
        ["ExtensionSettings"]
    );
}

#[test]
fn a_non_empty_registry_shadows_even_its_empty_policies() {
    // Gecko merges per top-level name: once the registry has anything, an empty `Certificates`
    // next to it replaces the same policy from policies.json.
    let sys = firefox_machine()
        .reg_dword(Hive::LocalMachine, FF_KEY, "DisableTelemetry", 1)
        .reg_key(Hive::LocalMachine, &format!(r"{FF_KEY}\Certificates"));
    let state = gecko_state(&sys, "firefox");
    assert_eq!(names(&state), ["DisableTelemetry", "Certificates"]);
    assert_eq!(state.registry_policies[1].value, serde_json::json!({}));
}

#[test]
fn machine_policies_override_user_policies_per_name() {
    let sys = firefox_machine()
        .reg_dword(Hive::CurrentUser, FF_KEY, "DisableTelemetry", 0)
        .reg_dword(Hive::CurrentUser, FF_KEY, "DisableAppUpdate", 1)
        .reg_dword(Hive::LocalMachine, FF_KEY, "DisableTelemetry", 1);
    let state = gecko_state(&sys, "firefox");
    let find = |n: &str| {
        state
            .registry_policies
            .iter()
            .find(|p| p.name == n)
            .unwrap()
    };
    assert_eq!(find("DisableTelemetry").value, serde_json::json!(1));
    assert!(find("DisableTelemetry").source.starts_with("HKLM"));
    assert!(find("DisableAppUpdate").source.starts_with("HKCU"));
}

fn waterfox_machine() -> FakeSystem {
    let wf = format!(r"{PF}\Waterfox");
    exe(FakeSystem::windows(), &wf, "waterfox.exe").file(
        &format!(r"{wf}\application.ini"),
        "[App]\nVendor=BrowserWorks\nName=Waterfox\nVersion=153.7.0\n",
    )
}

#[test]
fn waterfox_reads_its_own_keys_and_not_the_firefox_one() {
    let sys = waterfox_machine()
        .reg_dword(Hive::LocalMachine, FF_KEY, "DisableTelemetry", 1)
        .reg_str(
            Hive::LocalMachine,
            r"SOFTWARE\Policies\BrowserWorks\Waterfox",
            "Homepage",
            "x",
        )
        .reg_dword(
            Hive::CurrentUser,
            r"SOFTWARE\Policies\Mozilla\Waterfox",
            "DisableAppUpdate",
            1,
        );
    let state = gecko_state(&sys, "waterfox");
    assert_eq!(names(&state), ["DisableAppUpdate", "Homepage"]);
    assert_eq!(
        state.registry_policies[1].source,
        r"HKLM\SOFTWARE\Policies\BrowserWorks\Waterfox"
    );
    // Firefox does not read the BrowserWorks vendor key.
    let firefox = firefox_machine().reg_str(
        Hive::LocalMachine,
        r"SOFTWARE\Policies\BrowserWorks\Firefox",
        "Homepage",
        "x",
    );
    assert!(gecko_state(&firefox, "firefox")
        .registry_policies
        .is_empty());
}

#[test]
fn the_registry_key_name_comes_from_application_ini() {
    let wf = format!(r"{PF}\Waterfox");
    let renamed = exe(FakeSystem::windows(), &wf, "waterfox.exe")
        .file(&format!(r"{wf}\application.ini"), "[App]\nName=Water Fox\n")
        .reg_dword(
            Hive::LocalMachine,
            r"SOFTWARE\Policies\Mozilla\Water Fox",
            "DisableTelemetry",
            1,
        );
    assert_eq!(
        names(&gecko_state(&renamed, "waterfox")),
        ["DisableTelemetry"]
    );
    // Without application.ini the catalog name is the fallback.
    let bare = exe(FakeSystem::windows(), &wf, "waterfox.exe").reg_dword(
        Hive::LocalMachine,
        r"SOFTWARE\Policies\Mozilla\Waterfox",
        "DisableTelemetry",
        1,
    );
    assert_eq!(names(&gecko_state(&bare, "waterfox")), ["DisableTelemetry"]);
}

#[test]
fn helpers() {
    let sys = FakeSystem::windows();
    assert_eq!(
        expand_env(&sys, r"%LOCALAPPDATA%\X").unwrap(),
        Path::new(r"C:\Users\tester\AppData\Local\X")
    );
    assert!(expand_env(&sys, r"%NOPE%\X").is_none());
    let ini = parse_ini("; c\n[A]\nk = v\n\n[B]\nx=1\n");
    assert_eq!(ini[0], ("A".into(), vec![("k".into(), "v".into())]));
    assert_eq!(ini.len(), 2);
    assert!(chromium_profiles(&sys, Path::new(r"C:\nowhere")).is_empty());
}

/// Modelled on a real profiles.ini: the legacy `Default=1` flag sits on a stray profile, while the
/// `[Install…]` sections (one per installed channel) name the real defaults.
fn shared_root() -> FakeSystem {
    let root = r"C:\Users\tester\AppData\Roaming\Mozilla\Firefox";
    let mut sys = FakeSystem::windows().file(
        &format!(r"{root}\profiles.ini"),
        "[General]\nVersion=2\n\n[InstallAAAA]\nDefault=Profiles/n1.default-nightly\nLocked=1\n\n\
         [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/r1.default-release\n\n\
         [Profile3]\nName=default-nightly\nIsRelative=1\nPath=Profiles/n1.default-nightly\n\n\
         [Profile2]\nName=dev-edition-default\nIsRelative=1\nPath=Profiles/d1.dev\n\n\
         [Profile1]\nName=default\nIsRelative=1\nPath=Profiles/s1.default\nDefault=1\n",
    );
    for dir in [
        "r1.default-release",
        "n1.default-nightly",
        "d1.dev",
        "s1.default",
    ] {
        sys = sys.dir(&format!(r"{root}\Profiles\{dir}"));
    }
    sys
}

fn default_of(sys: &FakeSystem, id: &str) -> Vec<String> {
    let root = Path::new(r"C:\Users\tester\AppData\Roaming\Mozilla\Firefox");
    gecko_profiles(sys, root, id)
        .into_iter()
        .filter(|p| p.is_default)
        .map(|p| p.name.unwrap())
        .collect()
}

#[test]
fn each_firefox_channel_gets_its_own_default_profile() {
    let sys = shared_root();
    assert_eq!(
        default_of(&sys, "firefox"),
        ["default-release"],
        "not the stray Default=1 profile"
    );
    assert_eq!(default_of(&sys, "firefox-dev"), ["dev-edition-default"]);
    assert_eq!(default_of(&sys, "firefox-nightly"), ["default-nightly"]);
    assert_eq!(
        default_of(&sys, "firefox-esr"),
        ["default"],
        "no default-esr profile: falls back to Default=1"
    );
}

#[test]
fn a_fork_uses_its_only_install_default_then_the_legacy_flag() {
    let root = r"C:\Users\tester\AppData\Roaming\Zen";
    let ini = |install: &str| {
        format!("{install}[Profile0]\nName=one\nIsRelative=1\nPath=Profiles/a\nDefault=1\n\n[Profile1]\nName=two\nIsRelative=1\nPath=Profiles/b\n")
    };
    let machine = |install: &str| {
        FakeSystem::windows()
            .file(&format!(r"{root}\profiles.ini"), &ini(install))
            .dir(&format!(r"{root}\Profiles\a"))
            .dir(&format!(r"{root}\Profiles\b"))
    };
    let names = |sys: &FakeSystem| {
        gecko_profiles(sys, Path::new(root), "zen")
            .into_iter()
            .filter(|p| p.is_default)
            .map(|p| p.name.unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&machine("[InstallX]\nDefault=Profiles/b\n\n")),
        ["two"]
    );
    assert_eq!(
        names(&machine("")),
        ["one"],
        "no Install section: legacy flag"
    );
    assert_eq!(
        names(&machine(
            "[InstallX]\nDefault=Profiles/b\n[InstallY]\nDefault=Profiles/a\n\n"
        )),
        ["one"],
        "ambiguous Install sections: legacy flag"
    );
}

#[test]
fn the_fake_machine_knows_which_processes_run() {
    use detect::System;
    let sys = FakeSystem::windows().running("Waterfox.exe");
    assert!(sys.is_process_running("waterfox.exe"));
    assert!(
        sys.is_process_running("WATERFOX.EXE"),
        "case does not matter"
    );
    assert!(!sys.is_process_running("firefox.exe"));
    assert!(!FakeSystem::windows().is_process_running("waterfox.exe"));
}

/// The real process list: this test binary is running, and a made-up program is not.
#[cfg(windows)]
#[test]
fn the_host_sees_its_own_process() {
    use detect::{HostSystem, System};
    let me = std::env::current_exe().unwrap();
    let name = me.file_name().unwrap().to_string_lossy().into_owned();
    assert!(HostSystem.is_process_running(&name));
    assert!(HostSystem.is_process_running(&name.to_uppercase()));
    assert!(!HostSystem.is_process_running("browser-forge-no-such-program.exe"));
}

fn fork_machine(dir: &str, exe: &str, name: &str) -> FakeSystem {
    let app = format!(r"{PF}\{dir}");
    exe_file(FakeSystem::windows(), &app, exe).file(
        &format!(r"{app}\application.ini"),
        &format!("[App]\nName={name}\nVersion=1.0\n"),
    )
}

fn exe_file(sys: FakeSystem, dir: &str, name: &str) -> FakeSystem {
    sys.file(&format!(r"{dir}\{name}"), "")
}

#[test]
fn floorp_zen_and_the_firefox_editions_read_the_mozilla_vendor_key_by_application_name() {
    // (browser id, install folder, executable, application.ini Name, registry app key)
    for (id, dir, exe_name, name, key) in [
        ("floorp", "Ablaze Floorp", "floorp.exe", "Floorp", "Floorp"),
        ("zen", "Zen Browser", "zen.exe", "Zen", "Zen"),
        (
            "firefox",
            "Mozilla Firefox",
            "firefox.exe",
            "Firefox",
            "Firefox",
        ),
        (
            "firefox-dev",
            "Firefox Developer Edition",
            "firefox.exe",
            "Firefox",
            "Firefox",
        ),
    ] {
        let own = format!(r"SOFTWARE\Policies\Mozilla\{key}");
        let sys = fork_machine(dir, exe_name, name).reg_dword(
            Hive::LocalMachine,
            &own,
            "DisableTelemetry",
            1,
        );
        let state = gecko_state(&sys, id);
        assert_eq!(names(&state), ["DisableTelemetry"], "{id}");
        assert_eq!(
            state.registry_policies[0].source,
            format!(r"HKLM\{own}"),
            "{id}"
        );
        // None of them reads the BrowserWorks vendor key (only Waterfox does).
        let other = fork_machine(dir, exe_name, name).reg_dword(
            Hive::LocalMachine,
            &format!(r"SOFTWARE\Policies\BrowserWorks\{key}"),
            "DisableTelemetry",
            1,
        );
        assert!(gecko_state(&other, id).registry_policies.is_empty(), "{id}");
        // And a key of another browser does not leak in.
        let foreign = fork_machine(dir, exe_name, name).reg_dword(
            Hive::LocalMachine,
            r"SOFTWARE\Policies\Mozilla\Waterfox",
            "DisableTelemetry",
            1,
        );
        assert!(
            gecko_state(&foreign, id).registry_policies.is_empty(),
            "{id}"
        );
    }
}

#[test]
fn a_per_user_vivaldi_is_found() {
    // Vivaldi's installer puts it in %LOCALAPPDATA%\Vivaldi\Application by default.
    let user = format!(r"{LAD}\Vivaldi\Application");
    let sys = exe(FakeSystem::windows(), &user, "vivaldi.exe").reg_str(
        Hive::CurrentUser,
        &format!(r"{UNINSTALL}\Vivaldi"),
        "DisplayName",
        "Vivaldi",
    );
    assert_eq!(ids(&detect(&sys)), [("vivaldi", Scope::User)]);
}
