//! Planner: turns a selection (preset + toggles) and the detected state into a [`Plan`].
//!
//! Pure: it receives everything as data and returns data. Rendering a plan into registry entries,
//! `policies.json` or `user.js` text is the job of the `adapters` crate.

pub mod chromium_prefs;
mod merge;
mod params;
mod plan;
mod shortcuts;
mod types;
pub mod userjs;

pub use merge::{canon, deep_merge, same};
pub use params::{resolve, Resolved};
pub use plan::{
    plan, plan_browser, policy_extension_warning, select_features, FLAGS_KEY, NO_PRESET,
    POLICY_EXTENSION_NOTE, USER_CHROME_FILE,
};
pub use shortcuts::{
    plan_shortcuts, ParamOverride, ShortcutFields, ShortcutInput, ShortcutKind, ShortcutOp,
    ShortcutPlan,
};
pub use types::*;
