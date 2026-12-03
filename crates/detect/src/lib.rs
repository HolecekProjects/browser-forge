//! Read-only detection of installed browsers, their profiles and existing policies (Windows).
//!
//! Everything goes through the [`System`] trait, which cannot write; tests use
//! [`testing::FakeSystem`].

mod browsers;
mod policies;
mod profiles;
mod shortcuts;
mod system;
pub mod testing;

pub use browsers::{detect_browsers, InstalledBrowser, Profile, Scope};
pub use policies::{
    read_chromium_policies, read_gecko_state, read_preferences, read_user_js, GeckoState, Level,
    PolicyEntry, RegistryPolicy,
};
pub use profiles::{chromium_profiles, gecko_profiles, parse_ini};
pub use shortcuts::{
    find_shortcuts, prepare_icon, Place, PreparedIcon, ShortcutFile, ShortcutScan,
};
pub use system::{
    expand_env, normalize_exe_path, reg_join, same_exe, Hive, HostSystem, RegKeyData, RegValue,
    System,
};
