//! Adapters: turn a [`planner::BrowserPlan`] into the concrete artefacts each browser family
//! understands. Rendering (data structures and text) is pure. The only code that writes is the
//! [`apply`] module (registry `HKLM`, mandatory level, browser `chromium` only).

pub mod apply;
pub mod check;
mod gecko;
mod registry;

pub use gecko::{
    block_range, block_range_in, current_block, current_css_block, find_pref_line, insert_pref,
    newline_of, pref_value, put_block, put_css_block, remove_block, remove_css_block, remove_pref,
    render_css_block, render_policies_json, render_user_js, render_user_js_block,
    render_user_js_block_with, replace_pref, same_block, with_current_markers, CSS_BEGIN, CSS_END,
};
pub use registry::{policy_key, registry_entries, render_reg_file, RegData, RegistryEntry};
