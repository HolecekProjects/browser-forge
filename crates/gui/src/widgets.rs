//! The building blocks of the window: toggle switch, chips, cards, primary button, skeleton and
//! empty state. They draw with the palette of [`crate::theme`].

use crate::theme::{self, Palette, GRID};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Response, RichText, Sense, Stroke,
    Ui, Vec2,
};

/// An on/off switch (Windows 11 style). Returns the response; `changed()` when flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool, enabled: bool) -> Response {
    let p = theme::current(ui.ctx());
    let size = egui::vec2(5.0 * GRID, 2.5 * GRID);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(size, sense);
    if enabled && response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = rect.height() / 2.0;
        let off_fill = p.card;
        let fill = if !enabled {
            p.card_hover
        } else if *on {
            p.accent
        } else {
            off_fill
        };
        let stroke = if *on && enabled {
            Stroke::new(1.0, p.accent)
        } else if response.hovered() && enabled {
            Stroke::new(1.0, p.text)
        } else {
            Stroke::new(1.0, p.dim)
        };
        ui.painter().rect(
            rect,
            CornerRadius::from(radius),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let knob = if *on && enabled {
            p.on_accent
        } else if enabled {
            p.text
        } else {
            p.dim
        };
        let r = if response.is_pointer_button_down_on() {
            radius * 0.7
        } else {
            radius * 0.55
        };
        ui.painter()
            .circle_filled(egui::pos2(knob_x, rect.center().y), r, knob);
    }
    response
}

/// A small rounded label in a state colour.
pub fn chip(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    let p = theme::current(ui.ctx());
    let fill = if p.dark {
        color.gamma_multiply(0.16)
    } else {
        color.gamma_multiply(0.10)
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(text.into()).small().color(color))
                    .wrap_mode(egui::TextWrapMode::Extend),
            );
        })
        .response
}

/// A card: the frame features, browsers and plans sit in.
pub fn card(p: &Palette, selected: bool) -> Frame {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { p.accent } else { p.border },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
}

/// The primary action (accent fill).
pub fn primary_button(ui: &mut Ui, text: impl Into<String>, enabled: bool) -> Response {
    let p = theme::current(ui.ctx());
    let label = RichText::new(text.into())
        .family(theme::semibold())
        .color(if enabled { p.on_accent } else { p.dim });
    let button = egui::Button::new(label)
        .fill(if enabled { p.accent } else { p.card_hover })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(12.0 * GRID, 4.5 * GRID));
    ui.add_enabled(enabled, button)
}

/// One of a row of equal choices (a preset): the same shape for all, the picked one filled with
/// the accent colour.
pub fn pill(ui: &mut Ui, text: impl Into<String>, selected: bool) -> Response {
    let p = theme::current(ui.ctx());
    let label = RichText::new(text.into()).color(if selected { p.on_accent } else { p.text });
    let label = if selected {
        label.family(theme::semibold())
    } else {
        label
    };
    let button = egui::Button::new(label)
        .fill(if selected { p.accent } else { p.card })
        .stroke(Stroke::new(1.0, if selected { p.accent } else { p.border }))
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::new(12.0 * GRID, 4.0 * GRID));
    let response = ui.add(button);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, ""));
    response
}

/// A secondary action (outlined).
pub fn button(ui: &mut Ui, text: impl Into<String>, enabled: bool) -> Response {
    let button = egui::Button::new(text.into())
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(4.0 * GRID, 4.5 * GRID));
    ui.add_enabled(enabled, button)
}

/// A pulsing grey bar that stands in for text while it loads.
pub fn skeleton(ui: &mut Ui, width: f32, height: f32) {
    let p = theme::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let t = ui.input(|i| i.time);
    let pulse = 0.55 + 0.45 * ((t * 2.5).sin() as f32 * 0.5 + 0.5);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        p.card_hover.gamma_multiply(pulse),
    );
    ui.ctx().request_repaint();
}

/// Several skeleton cards, for a list that is loading.
pub fn skeleton_cards(ui: &mut Ui, count: usize, height: f32) {
    let p = theme::current(ui.ctx());
    for _ in 0..count {
        card(&p, false).show(ui, |ui| {
            ui.set_min_height(height);
            let w = ui.available_width();
            skeleton(ui, w * 0.45, 14.0);
            skeleton(ui, w * 0.85, 10.0);
        });
    }
}

/// A centred message for an empty place: a big icon, a title and why it is empty.
pub fn empty_state(ui: &mut Ui, icon: &str, title: &str, text: &str) {
    let p = theme::current(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space(6.0 * GRID);
        ui.label(RichText::new(icon).size(48.0).color(p.dim));
        ui.add_space(GRID);
        ui.label(RichText::new(title).family(theme::semibold()).size(16.0));
        ui.label(RichText::new(text).color(p.dim));
    });
}

/// A round placeholder with a letter, for a browser without an icon.
pub fn letter_icon(ui: &mut Ui, letter: char, size: f32) {
    let p = theme::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size / 2.0, p.accent.gamma_multiply(0.25));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter.to_uppercase().to_string(),
        FontId::new(size * 0.5, theme::semibold()),
        p.accent,
    );
}

/// A section title with an icon.
pub fn section_title(ui: &mut Ui, icon: &str, text: &str) {
    ui.label(
        RichText::new(format!("{icon}  {text}"))
            .family(theme::semibold())
            .size(16.0),
    );
}

/// An action that cannot be taken back easily (danger fill), such as reverting a whole browser.
pub fn danger_button(ui: &mut Ui, text: impl Into<String>, enabled: bool) -> Response {
    let p = theme::current(ui.ctx());
    let label = RichText::new(text.into())
        .family(theme::semibold())
        .color(if enabled { p.on_accent } else { p.dim });
    let button = egui::Button::new(label)
        .fill(if enabled { p.danger } else { p.card_hover })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(12.0 * GRID, 4.5 * GRID));
    ui.add_enabled(enabled, button)
}

/// A tinted box with an icon and wrapped text: a warning, a note or an error.
pub fn callout(ui: &mut Ui, icon: &str, text: &str, color: Color32) {
    let p = theme::current(ui.ctx());
    Frame::new()
        .fill(color.gamma_multiply(if p.dark { 0.12 } else { 0.08 }))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(icon).color(color));
                ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
            });
        });
}
