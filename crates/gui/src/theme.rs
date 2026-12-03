//! The look of the window: one palette per theme (dark and light, Windows 11 style), the Inter
//! font with the Phosphor icons as fallback, an 8 px spacing grid and rounded corners. Text and
//! state colours keep at least WCAG AA contrast (4.5:1) on their backgrounds.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle,
};
use std::sync::Arc;

/// The 8 px grid.
pub const GRID: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Window background.
    pub bg: Color32,
    /// Side and top panels.
    pub panel: Color32,
    /// Cards and inputs.
    pub card: Color32,
    pub card_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    /// Secondary text (descriptions, paths).
    pub dim: Color32,
    /// The one accent colour (selection, primary button, toggles).
    pub accent: Color32,
    /// Text on the accent colour.
    pub on_accent: Color32,
    /// Verified, safe, ok.
    pub ok: Color32,
    /// Experimental, changes behaviour, warnings.
    pub warn: Color32,
    /// Not supported, may break, errors.
    pub danger: Color32,
    /// Information, running.
    pub info: Color32,
}

pub const DARK: Palette = Palette {
    dark: true,
    bg: Color32::from_rgb(0x1C, 0x1C, 0x1C),
    panel: Color32::from_rgb(0x20, 0x20, 0x20),
    card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
    card_hover: Color32::from_rgb(0x33, 0x33, 0x33),
    border: Color32::from_rgb(0x3D, 0x3D, 0x3D),
    text: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    dim: Color32::from_rgb(0xAD, 0xAD, 0xAD),
    accent: Color32::from_rgb(0x4C, 0xC2, 0xFF),
    on_accent: Color32::from_rgb(0x00, 0x1A, 0x28),
    ok: Color32::from_rgb(0x6C, 0xCB, 0x5F),
    warn: Color32::from_rgb(0xF2, 0xC6, 0x4D),
    danger: Color32::from_rgb(0xFF, 0x8A, 0x80),
    info: Color32::from_rgb(0x60, 0xCD, 0xFF),
};

pub const LIGHT: Palette = Palette {
    dark: false,
    bg: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    panel: Color32::from_rgb(0xFA, 0xFA, 0xFA),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF4, 0xF6, 0xF8),
    border: Color32::from_rgb(0xDC, 0xDC, 0xDC),
    text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    dim: Color32::from_rgb(0x5A, 0x5A, 0x5A),
    accent: Color32::from_rgb(0x00, 0x5F, 0xB8),
    on_accent: Color32::WHITE,
    ok: Color32::from_rgb(0x0E, 0x70, 0x0E),
    warn: Color32::from_rgb(0x8A, 0x52, 0x00),
    danger: Color32::from_rgb(0xB4, 0x26, 0x18),
    info: Color32::from_rgb(0x00, 0x5F, 0xB8),
};

pub fn palette(dark: bool) -> Palette {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

/// The palette the context is drawn with now.
pub fn current(ctx: &egui::Context) -> Palette {
    palette(ctx.global_style().visuals.dark_mode)
}

/// The semibold weight of Inter, for titles and buttons.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Inter for text, Phosphor for icons (as fallback, so icons can sit inside any text).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "phosphor".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Phosphor.ttf"
        ))),
    );
    // Phosphor last: it also has glyphs for letters. The icons used are the ones whose code
    // points Inter leaves free (see `icons.rs`).
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    proportional.push("phosphor".into());
    fonts.families.insert(
        semibold(),
        vec!["inter-semibold".into(), "inter".into(), "phosphor".into()],
    );
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("phosphor".into());
    ctx.set_fonts(fonts);
}

/// Applies the palette, the type scale and the spacing to the context.
pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = palette(dark);
    ctx.global_style_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, semibold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(GRID, GRID);
        s.button_padding = egui::vec2(1.5 * GRID, 0.75 * GRID);
        s.interact_size = egui::vec2(4.0 * GRID, 4.0 * GRID);
        s.window_margin = Margin::same(16);
        s.menu_margin = Margin::same(8);
        s.indent = 2.0 * GRID;
        s.scroll.bar_width = 8.0;

        let mut v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = p.panel;
        v.window_fill = p.panel;
        v.extreme_bg_color = p.card;
        v.faint_bg_color = p.card_hover;
        v.code_bg_color = p.card;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.override_text_color = Some(p.text);
        v.hyperlink_color = p.accent;
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.danger;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(1.0, p.on_accent);
        let radius = CornerRadius::same(6);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = p.panel;
        w.noninteractive.weak_bg_fill = p.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        w.noninteractive.corner_radius = radius;
        for (state, fill, stroke) in [
            (&mut w.inactive, p.card, p.border),
            (&mut w.hovered, p.card_hover, p.accent),
            (&mut w.active, p.card_hover, p.accent),
            (&mut w.open, p.card_hover, p.border),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.5, p.text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        style.visuals = v;
    });
}
