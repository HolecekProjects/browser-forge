//! The Browser Forge window. The view-model ([`vm`]) is plain data built from the same libraries
//! the CLI uses (catalog, detect, engine, state); the window ([`app`]) only shows it. Nothing in
//! this crate writes: writing stays in `adapters`.

pub mod app;
pub mod browser_icon;
pub mod i18n;
pub mod icons;
pub mod theme;
pub mod tr;
pub mod vm;
pub mod widgets;
