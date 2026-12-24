//! Reusable visual building blocks for Iris views.

use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, Frame, InnerResponse, Layout, Margin,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::theme;

/// Centers a content column with a 24 px outer margin and a maximum width.
pub fn centered_column<R>(
    ui: &mut Ui,
    max_width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let outer_margin = theme::SP_5;
    let available_width = (ui.available_width() - outer_margin * 2.0).max(0.0);
    let width = available_width.min(max_width);
    let offset = outer_margin + ((available_width - width) / 2.0).max(0.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(offset);
        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(theme::SP_2, theme::SP_2);
            ui.set_width(width);
            add_contents(ui)
        })
        .inner
    })
    .inner
}

/// Standard card surface: rounded, subtle border, 16 px inner padding.
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(Margin::same(theme::SP_4 as i8))
        .show(ui, add_contents)
}

/// Section heading in the semibold family.
pub fn section_title(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(
        RichText::new(text)
            .font(theme::heading_font())
            .color(theme::TEXT),
    )
}

/// Small pill-shaped status/risk chip.
pub fn chip(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    Frame::new()
        .fill(theme::tint(color, 32))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(theme::RADIUS_CHIP))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.add(egui::Label::new(
                RichText::new(text)
                    .size(theme::SMALL_SIZE)
                    .strong()
                    .color(color),
            ));
        })
        .response
}

fn button_text(text: impl Into<String>, color: Color32, strong: bool) -> RichText {
    let text = RichText::new(text).size(theme::BUTTON_SIZE).color(color);
    if strong { text.strong() } else { text }
}

pub fn primary_button(text: impl Into<String>) -> Button<'static> {
    Button::new(button_text(text, theme::ON_ACCENT, true))
        .fill(theme::ACCENT_FILL)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
}

pub fn secondary_button(text: impl Into<String>) -> Button<'static> {
    Button::new(button_text(text, theme::TEXT, false))
        .fill(theme::SURFACE_ALT)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
}

pub fn danger_button(text: impl Into<String>) -> Button<'static> {
    Button::new(button_text(text, theme::DANGER, true))
        .fill(theme::DANGER_SOFT)
        .stroke(Stroke::new(1.0, theme::DANGER))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
}

/// Small on/off switch used for boolean settings.
pub fn toggle_switch(ui: &mut Ui, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let track = egui::Rect::from_center_size(rect.center(), vec2(36.0, 20.0));
    let fill = if on {
        if pressed {
            theme::ACCENT_FILL.gamma_multiply(0.9)
        } else if hovered {
            theme::ACCENT_FILL.gamma_multiply(1.12)
        } else {
            theme::ACCENT_FILL
        }
    } else if hovered || pressed {
        theme::SURFACE_ALT
    } else {
        theme::INPUT_BG
    };
    ui.painter()
        .rect_filled(track, CornerRadius::same(theme::RADIUS_CHIP), fill);
    if !on {
        ui.painter().rect_stroke(
            track,
            CornerRadius::same(theme::RADIUS_CHIP),
            Stroke::new(1.0, theme::BORDER),
            StrokeKind::Inside,
        );
    }
    let knob_x = if on {
        track.right() - 10.0
    } else {
        track.left() + 10.0
    };
    ui.painter().circle_filled(
        pos2(knob_x, track.center().y),
        8.0,
        if on { theme::ON_ACCENT } else { theme::MUTED },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

/// Centered empty-state message for lists without items.
pub fn empty_state(ui: &mut Ui, title: &str, description: &str) -> Response {
    ui.vertical_centered(|ui| {
        ui.add_space(theme::SP_5);
        let title_response = ui.label(
            RichText::new(title)
                .font(theme::heading_font())
                .color(theme::TEXT),
        );
        if !description.is_empty() {
            ui.add_space(theme::SP_1);
            ui.add(
                egui::Label::new(
                    RichText::new(description)
                        .size(theme::SMALL_SIZE)
                        .color(theme::MUTED),
                )
                .wrap(),
            );
        }
        title_response
    })
    .inner
}
