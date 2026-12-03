//! Catalog crate: serde models, loading and validation of `catalog/*.yaml`.
//!
//! The validation rules are a port of `tools/catalog.py validate`; messages use the same wording so
//! both tools can be compared. Rust-only additions are listed in [`validate`].

mod load;
mod model;
mod presets;
mod safety;
mod util;
mod validate;

pub use load::{parse_strict, LoadError, Sources};
pub use model::*;
pub use safety::SafetyRules;
pub use util::{fnmatch, py_repr};
pub use validate::validate;
