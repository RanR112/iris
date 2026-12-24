use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Label, Layout, Margin,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use iris_common::ProviderDescriptor;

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
        let providers = self.providers.clone();
        let selected_provider = self.selected_provider.clone();
        let is_chat = self.view == View::Chat;
        let has_active = self.active_id.is_some();
        let selected_name = if selected_provider == "auto" {
            "Auto (routing cerdas)".to_string()
        } else {
            providers
                .iter()
                .find(|p| p.id == selected_provider)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| selected_provider.clone())
        };
        let (dot_color, dot_tip) = provider_status(&providers, &selected_provider);
        let mut toggle_share = false;
        let mut new_provider = selected_provider.clone();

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

                if is_chat {
                    if has_active {
                        if share_button(ui, is_shared).clicked() {
                            toggle_share = true;
                        }
                        ui.add_space(theme::SP_2);
                    }
                    ui.allocate_ui_with_layout(
                        vec2(280.0, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new("Provider")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                            icons::icon(ui, icons::Icon::Status, dot_color).on_hover_text(&dot_tip);
                            egui::ComboBox::from_id_salt("provider_select")
                                .selected_text(selected_name.clone())
                                .width(190.0)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut new_provider,
                                        "auto".to_string(),
                                        "Auto (routing cerdas)".to_string(),
                                    );
                                    for provider in &providers {
                                        ui.selectable_value(
                                            &mut new_provider,
                                            provider.id.clone(),
                                            format!("{} · {}", provider.name, provider.status),
                                        );
                                    }
                                });
                        },
                    );
                }

                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(ui.available_width());
                    if is_chat {
                        let full_title = active_conv
                            .as_ref()
                            .map(|conversation| conversation.title.clone())
                            .unwrap_or_else(|| "Iris".to_string());
                        let chip_text = if is_shared {
                            "Dibagikan ke MCP"
                        } else {
                            "Lokal"
                        };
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
                            "Dibagikan sebagai conversation aktif untuk MCP"
                        } else {
                            "Hanya tersimpan lokal di Iris"
                        });
                    } else {
                        let heading = match self.view {
                            View::Tools => "Tools & Aktivitas",
                            View::Memory => "Memori & Tautan",
                            View::Search => "Pencarian Global",
                            View::Settings => "Pengaturan",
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
                                RichText::new("Semua aksi melewati permission manager yang sama")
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

        if new_provider != self.selected_provider {
            let previous = self.selected_provider.clone();
            self.selected_provider = new_provider.clone();
            if previous != "auto"
                && new_provider != "auto"
                && !self.messages.is_empty()
                && let Some(id) = self.active_id.clone()
            {
                let ready = self
                    .providers
                    .iter()
                    .any(|p| p.id == new_provider && p.status == "ready");
                if ready {
                    match self.core.handoff_conversation(
                        &id,
                        &new_provider,
                        Some("Provider dipilih lewat Iris Desktop"),
                    ) {
                        Ok(outcome) => self.set_notice(format!(
                            "Handoff {} → {} tercatat (event {}).",
                            outcome.from_provider.as_deref().unwrap_or("?"),
                            outcome.to_provider,
                            outcome.event_id
                        )),
                        Err(e) => self.set_error(e),
                    }
                }
            }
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
                        if ui.add(widgets::secondary_button("Tutup")).clicked() {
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

fn provider_status(providers: &[ProviderDescriptor], selected_provider: &str) -> (Color32, String) {
    if selected_provider == "auto" {
        if providers.iter().any(|p| p.status == "ready") {
            (
                theme::SUCCESS,
                "Auto (routing cerdas) · ada provider siap".to_string(),
            )
        } else if providers.is_empty() {
            (
                theme::MUTED,
                "Auto (routing cerdas) · belum ada provider".to_string(),
            )
        } else {
            (
                theme::WARNING,
                "Auto (routing cerdas) · belum ada provider siap".to_string(),
            )
        }
    } else if let Some(provider) = providers.iter().find(|p| p.id == selected_provider) {
        let (color, status_label) = if provider.status == "ready" {
            (theme::SUCCESS, "siap".to_string())
        } else if provider.status == "not_installed" {
            (theme::MUTED, "belum terpasang".to_string())
        } else if let Some(env) = provider.status.strip_prefix("needs_api_key:") {
            (theme::WARNING, format!("butuh API key ({env})"))
        } else {
            (theme::MUTED, provider.status.clone())
        };
        (color, format!("{} · {}", provider.name, status_label))
    } else {
        (
            theme::MUTED,
            format!("{selected_provider} · belum terdaftar"),
        )
    }
}

fn share_button(ui: &mut Ui, is_shared: bool) -> Response {
    let label = if is_shared {
        "Dibagikan"
    } else {
        "Bagikan ke MCP"
    };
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
        "Claude/MCP hanya bisa membaca percakapan yang ditandai aktif lewat get_active_conversation",
    )
}
