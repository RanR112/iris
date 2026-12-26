//! Reusable visual building blocks for Iris views.

use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame,
    InnerResponse, Layout, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use iris_common::ChatViewMode;

use crate::brand::ProviderLogos;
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

fn provider_monogram_color(provider_id: &str) -> Color32 {
    const PALETTE: [Color32; 6] = [
        theme::ACCENT,
        theme::INFO,
        theme::ORCHID,
        theme::SUCCESS,
        theme::GOLD,
        theme::WARNING,
    ];
    let hash = provider_id.bytes().fold(0u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    PALETTE[(hash as usize) % PALETTE.len()]
}

/// Paints a provider logo into `rect`, or a deterministic monogram badge when
/// the provider has no embedded logo.
pub fn paint_provider_badge(
    painter: &egui::Painter,
    rect: Rect,
    provider_id: &str,
    display_name: &str,
    logos: &ProviderLogos,
) {
    let size = rect.width();
    if let Some(texture) = logos.texture(provider_id) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(texture.id(), rect, uv, Color32::WHITE);
    } else {
        let color = provider_monogram_color(provider_id);
        painter.circle_filled(rect.center(), size * 0.5, theme::tint(color, 48));
        let letter = display_name
            .chars()
            .find(|c| c.is_alphanumeric())
            .unwrap_or('?')
            .to_uppercase()
            .collect::<String>();
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::new(size * 0.58, theme::semibold_family()),
            color,
        );
    }
}

/// 16 px (or custom size) provider logo. Uses the embedded provider logo when
/// available, otherwise paints a deterministic monogram badge.
pub fn provider_badge(
    ui: &mut Ui,
    provider_id: &str,
    display_name: &str,
    logos: &ProviderLogos,
    size: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_provider_badge(ui.painter(), rect, provider_id, display_name, logos);
    response
}

const CHAT_MODE_OPTIONS: [(ChatViewMode, &str, &str); 2] = [
    (
        ChatViewMode::Combined,
        "Combined",
        "Show every provider in one timeline",
    ),
    (
        ChatViewMode::PerProvider,
        "Per Provider",
        "Focus on one provider at a time",
    ),
];

fn chat_mode_segment_width(ui: &Ui, label: &str) -> f32 {
    let font = FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme::TEXT)
        .size()
        .x;
    text_width + theme::SP_4 + theme::SP_1
}

/// Exact outer width of the mode toggle, useful for placing it in a
/// right-to-left toolbar without letting the nested layout reorder segments.
pub fn chat_mode_toggle_width(ui: &Ui) -> f32 {
    let segments: f32 = CHAT_MODE_OPTIONS
        .iter()
        .map(|(_, label, _)| chat_mode_segment_width(ui, label))
        .sum();
    segments + 2.0 + 4.0
}

/// Segmented control for the chat display mode. Returns the newly chosen mode
/// when the user clicks a different segment.
pub fn chat_mode_toggle(ui: &mut Ui, current: ChatViewMode) -> Option<ChatViewMode> {
    let mut chosen = None;
    Frame::new()
        .fill(theme::INPUT_BG)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (mode, label, hint) in CHAT_MODE_OPTIONS {
                    let font = FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
                    let width = chat_mode_segment_width(ui, label);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
                    let selected = current == mode;
                    let hovered = response.hovered();
                    let pressed = response.is_pointer_button_down_on();
                    let fill = if selected {
                        if pressed {
                            theme::ACCENT_FILL.gamma_multiply(0.9)
                        } else if hovered {
                            theme::ACCENT_FILL.gamma_multiply(1.12)
                        } else {
                            theme::ACCENT_FILL
                        }
                    } else if pressed {
                        theme::ACCENT_SOFT
                    } else if hovered {
                        theme::SURFACE_ALT
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                    let text_color = if selected {
                        theme::ON_ACCENT
                    } else if hovered {
                        theme::TEXT
                    } else {
                        theme::MUTED
                    };
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font,
                        text_color,
                    );
                    if hovered {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if response.on_hover_text(hint).clicked() && !selected {
                        chosen = Some(mode);
                    }
                }
            });
        });
    chosen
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
