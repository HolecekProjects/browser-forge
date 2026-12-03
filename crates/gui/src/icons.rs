//! Phosphor icons (MIT, `assets/Phosphor.ttf`), used as text: the font is a fallback of the
//! proportional family, so `format!("{SHIELD_CHECK} Text")` draws the icon next to the text.

pub const SEARCH: &str = "\u{E30C}";
pub const GLOBE: &str = "\u{E32E}";
pub const SHIELD_CHECK: &str = "\u{E40C}";
pub const SHIELD: &str = "\u{E40A}";
pub const SHIELD_WARNING: &str = "\u{E412}";
pub const ROBOT: &str = "\u{E762}";
pub const MEGAPHONE: &str = "\u{E324}";
pub const EYE_SLASH: &str = "\u{E83E}";
pub const EYE: &str = "\u{EA64}";
pub const LOCK: &str = "\u{E2FA}";
pub const LOCK_KEY: &str = "\u{E2FE}";
pub const PAINT_BRUSH: &str = "\u{E6F0}";
pub const GAUGE: &str = "\u{E628}";
pub const PUZZLE: &str = "\u{E596}";
pub const USER: &str = "\u{E4C4}";
pub const BROWSERS: &str = "\u{E0F6}";
pub const CHECK: &str = "\u{E184}";
pub const WARNING: &str = "\u{E4E0}";
pub const X_CIRCLE: &str = "\u{E4F8}";
pub const UNDO: &str = "\u{E75A}";
pub const HISTORY: &str = "\u{E1A0}";
pub const PULSE: &str = "\u{E7EA}";
pub const SAVE: &str = "\u{EAF4}";
pub const OPEN: &str = "\u{E4C0}";
pub const SUN: &str = "\u{E472}";
pub const MOON: &str = "\u{E330}";
pub const TRANSLATE: &str = "\u{E4A2}";
pub const REFRESH: &str = "\u{E3F6}";
pub const LIGHTNING: &str = "\u{E2DE}";
pub const TABS: &str = "\u{E778}";
pub const SLIDERS: &str = "\u{E434}";
pub const WINDOW: &str = "\u{E5DA}";
pub const LIST_CHECKS: &str = "\u{EADC}";
pub const PENCIL: &str = "\u{E3B4}";
pub const STACK: &str = "\u{E466}";
pub const CHAT: &str = "\u{E16C}";
pub const TELEMETRY: &str = "\u{E0F2}";
pub const LAYOUT: &str = "\u{E6D6}";

/// The icon of a catalog category.
pub fn category(id: &str) -> &'static str {
    match id {
        "accounts" => USER,
        "ai" => ROBOT,
        "appearance" | "look" => PAINT_BRUSH,
        "behavior" | "behave" | "tabs" => TABS,
        "extensions" => PUZZLE,
        "hardening" => LOCK_KEY,
        "interface" | "ui" => LAYOUT,
        "performance" | "perf" => GAUGE,
        "privacy" => EYE_SLASH,
        "promotions" | "promo" => MEGAPHONE,
        "search" => SEARCH,
        "security" => SHIELD,
        "telemetry" => TELEMETRY,
        _ => SLIDERS,
    }
}
