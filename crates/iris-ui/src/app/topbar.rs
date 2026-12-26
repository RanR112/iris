use egui::{
    Align, Align2, CornerRadius, CursorIcon, FontFamily, FontId, Label, Layout, Margin, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::{icons, theme, widgets};

use super::{IrisApp, View};

const TOPBAR_HORIZONTAL_MARGIN: f32 = 18.0;
const TOPBAR_VERTICAL_MARGIN: f32 = 10.0;

impl IrisApp {
    pub(super) fn topbar(&mut self, ui: &mut egui::Ui) {
        let active_conv = self
            .active_id
            .as_deref()
            .and_then(|id| self.conversations.iter().find(|c| c.id == id).cloned());
        let is_shared = self
            .active_id
            .as_deref()
            .is_some_and(|id| self.shared_id.as_deref() == Some(id));
        let is_chat = self.view == View::Chat;
        let has_active = self.active_id.is_some();
        let current_mode = self
            .active_id
            .as_deref()
            .map(|id| self.chat_mode(id))
            .unwrap_or_default();
        let mut toggle_share = false;
        let mut chosen_mode = None;

        let outer_rect = ui.max_rect();
        let content_rect =
            outer_rect.shrink2(vec2(TOPBAR_HORIZONTAL_MARGIN, TOPBAR_VERTICAL_MARGIN));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::right_to_left(Align::Center))
                .id_salt("topbar_content"),
            |ui| {
                ui.set_width(content_rect.width());

                if is_chat && has_active {
                    if share_button(ui, is_shared).clicked() {
                        toggle_share = true;
                    }
                    ui.add_space(theme::SP_2);
                    let toggle_width = widgets::chat_mode_toggle_width(ui);
                    chosen_mode = ui
                        .allocate_ui_with_layout(
                            vec2(toggle_width, 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| widgets::chat_mode_toggle(ui, current_mode),
                        )
                        .inner;
                }

                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(ui.available_width());
                    if is_chat {
                        let full_title = active_conv
                            .as_ref()
                            .map(|conversation| conversation.title.clone())
                            .unwrap_or_else(|| "Iris".to_string());
                        let chip_text = if is_shared { "Shared to MCP" } else { "Local" };
                        let chip_color = if is_shared { theme::GOLD } else { theme::MUTED };
                        let chip_width = ui
                            .painter()
                            .layout_no_wrap(
                                chip_text.to_owned(),
                                FontId::new(theme::SMALL_SIZE, FontFamily::Proportional),
                                theme::TEXT,
                            )
                            .size()
                            .x
                            + theme::SP_4
                            + theme::SP_2;
                        let title_width =
                            (ui.available_width() - chip_width - theme::SP_2).max(60.0);
                        ui.allocate_ui_with_layout(
                            vec2(title_width, 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&full_title)
                                            .font(theme::heading_font())
                                            .color(theme::TEXT),
                                    )
                                    .truncate()
                                    .selectable(false),
                                )
                                .on_hover_text(&full_title);
                            },
                        );
                        widgets::chip(ui, chip_text, chip_color).on_hover_text(if is_shared {
                            "Shared as the active conversation for MCP"
                        } else {
                            "Stored locally in Iris only"
                        });
                    } else {
                        let heading = match self.view {
                            View::Tools => "Tools & Activity",
                            View::Memory => "Memory & Links",
                            View::Search => "Global Search",
                            View::Settings => "Settings",
                            View::Chat => "Chat",
                        };
                        ui.add(
                            Label::new(
                                RichText::new(heading)
                                    .font(theme::heading_font())
                                    .color(theme::TEXT),
                            )
                            .selectable(false),
                        );
                        ui.add(
                            Label::new(
                                RichText::new("All actions go through the same permission manager")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::FAINT),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    }
                });
            },
        );
        ui.painter().hline(
            outer_rect.x_range(),
            outer_rect.bottom() - 0.5,
            Stroke::new(1.0, theme::BORDER_SUBTLE),
        );

        if let Some(mode) = chosen_mode {
            self.set_chat_mode(mode);
        }
        if toggle_share && let Some(id) = self.active_id.clone() {
            self.toggle_share(&id);
        }
    }

    pub(super) fn error_banner(&mut self, ui: &mut egui::Ui) {
        let Some(err) = self.error.clone() else {
            return;
        };
        let mut close_error = false;
        ui.add_space(theme::SP_2);
        egui::Frame::new()
            .fill(theme::DANGER_SOFT)
            .stroke(Stroke::new(1.0, theme::DANGER))
            .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let close_slot = 68.0;
                    let text_width = (ui.available_width() - close_slot - theme::SP_2).max(100.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(err).size(theme::BODY_SIZE).color(theme::TEXT),
                                )
                                .wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if ui.add(widgets::secondary_button("Close")).clicked() {
                            close_error = true;
                        }
                    });
                });
            });
        ui.add_space(theme::SP_3);
        if close_error {
            self.error = None;
        }
    }
}

fn share_button(ui: &mut Ui, is_shared: bool) -> Response {
    let label = if is_shared { "Shared" } else { "Share to MCP" };
    let font = FontId::new(theme::BUTTON_SIZE, FontFamily::Proportional);
    let label_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme::TEXT)
        .size()
        .x;
    let width = theme::SP_3 + icons::ICON_SIZE + theme::SP_1 + label_width + theme::SP_3;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let hovered = response.hovered();
    let fill = if is_shared || hovered || response.is_pointer_button_down_on() {
        theme::SURFACE_ALT
    } else {
        theme::SURFACE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_CONTROL), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_CONTROL),
        Stroke::new(
            1.0,
            if is_shared {
                theme::BORDER
            } else {
                theme::BORDER_SUBTLE
            },
        ),
        StrokeKind::Inside,
    );
    let color = if is_shared { theme::GOLD } else { theme::TEXT };
    let icon_rect = Rect::from_min_size(
        pos2(
            rect.left() + theme::SP_3,
            rect.center().y - icons::ICON_SIZE / 2.0,
        ),
        vec2(icons::ICON_SIZE, icons::ICON_SIZE),
    );
    icons::paint(ui.painter(), icon_rect, icons::Icon::Share, color, 1.5);
    ui.painter().text(
        pos2(icon_rect.right() + theme::SP_1, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.on_hover_text(
        "Claude/MCP can only read conversations marked active via get_active_conversation",
    )
}
