use egui::{
    Align, CornerRadius, CursorIcon, Frame, Key, KeyboardShortcut, Label, Layout, Margin,
    Modifiers, Rect, Response, RichText, ScrollArea, Sense, Stroke, TextStyle, Ui, vec2,
};

use iris_common::{Message, Role};

use crate::{brand, icons, theme};

use super::IrisApp;

const CHAT_COLUMN_MAX_WIDTH: f32 = 760.0;
const COMPOSER_INPUT_ID: &str = "composer_input";

impl IrisApp {
    pub(super) fn chat(&mut self, ui: &mut egui::Ui) {
        let mut send = false;

        egui::Panel::bottom("composer")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(theme::SP_5 as i8, theme::SP_3 as i8)),
            )
            .show(ui, |ui| {
                chat_column(ui, |ui| {
                    let is_sending = self.sending_conversation.is_some();
                    let can_type = !is_sending;
                    let input_id = egui::Id::unique(COMPOSER_INPUT_ID);
                    let focused = ui.ctx().memory(|memory| memory.has_focus(input_id));
                    let border = if focused {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    };

                    Frame::new()
                        .fill(theme::INPUT_BG)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(theme::RADIUS_COMPOSER))
                        .inner_margin(Margin::symmetric(theme::SP_3 as i8, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let line_height = ui.text_style_height(&TextStyle::Body);
                            let max_input_height = line_height * 8.0 + theme::SP_1;

                            ui.add_enabled_ui(can_type, |ui| {
                                ScrollArea::vertical()
                                    .id_salt("composer_scroll")
                                    .max_height(max_input_height)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let resp = ui.add(
                                            egui::TextEdit::multiline(&mut self.input)
                                                .id(input_id)
                                                .desired_rows(2)
                                                .desired_width(f32::INFINITY)
                                                .frame(Frame::new())
                                                .margin(Margin::same(0))
                                                .return_key(KeyboardShortcut::new(
                                                    Modifiers::SHIFT,
                                                    Key::Enter,
                                                ))
                                                .hint_text("Tulis pesan..."),
                                        );
                                        if resp.has_focus()
                                            && ui.input(|i| {
                                                i.key_pressed(Key::Enter) && !i.modifiers.shift
                                            })
                                        {
                                            send = true;
                                        }
                                    });
                            });

                            ui.add_space(theme::SP_1);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Enter untuk kirim · Shift+Enter baris baru")
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::FAINT),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let can_send = can_type && !self.input.trim().is_empty();
                                    if send_button(ui, can_send).clicked() && can_send {
                                        send = true;
                                    }
                                });
                            });
                        });
                });
            });

        let active = self.active_id.clone();
        let messages = self.messages.clone();
        let logo = self.logo.clone();
        let is_sending = self.sending_conversation.is_some();
        let stick = self.scroll_to_bottom;
        self.scroll_to_bottom = false;

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(theme::SP_5 as i8, theme::SP_4 as i8)),
            )
            .show(ui, |ui| {
                let available_width = ui.available_width();
                let available_height = ui.available_height();
                let width = available_width.min(CHAT_COLUMN_MAX_WIDTH);
                let offset = ((available_width - width) / 2.0).max(0.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(offset);
                    ui.allocate_ui_with_layout(
                        vec2(width, available_height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(theme::SP_2, theme::SP_2);
                            ui.set_width(width);

                            if active.is_none() || messages.is_empty() {
                                empty_chat_state(ui, &logo);
                            } else {
                                ScrollArea::vertical()
                                    .id_salt("messages")
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(stick)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        for (index, message) in messages.iter().enumerate() {
                                            if index > 0 {
                                                ui.add_space(theme::SP_4);
                                            }
                                            message_row(ui, message, &logo);
                                        }
                                        if is_sending {
                                            if !messages.is_empty() {
                                                ui.add_space(theme::SP_4);
                                            }
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new(
                                                        "Iris sedang menyusun jawaban...",
                                                    )
                                                    .color(theme::MUTED),
                                                );
                                            });
                                        }
                                    });
                            }
                        },
                    );
                });
            });

        if send {
            self.send_current();
        }
    }
}

fn chat_column<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let available_width = ui.available_width();
    let width = available_width.min(CHAT_COLUMN_MAX_WIDTH);
    let offset = ((available_width - width) / 2.0).max(0.0);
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

fn send_button(ui: &mut Ui, enabled: bool) -> Response {
    let diameter = 32.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        theme::SURFACE_ALT
    } else if pressed {
        theme::ACCENT_FILL.gamma_multiply(0.9)
    } else if hovered {
        theme::ACCENT_FILL.gamma_multiply(1.12)
    } else {
        theme::ACCENT_FILL
    };
    let color = if enabled {
        theme::ON_ACCENT
    } else {
        theme::FAINT
    };
    ui.painter()
        .circle_filled(rect.center(), diameter / 2.0, fill);
    let icon_rect = Rect::from_center_size(rect.center(), vec2(icons::ICON_SIZE, icons::ICON_SIZE));
    icons::paint(ui.painter(), icon_rect, icons::Icon::Send, color, 1.6);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.on_hover_text("Kirim pesan (Enter)")
}

fn empty_chat_state(ui: &mut Ui, logo: &egui::TextureHandle) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.10).clamp(8.0, 64.0));
        let logo_response =
            ui.add(egui::Image::new((logo.id(), vec2(96.0, 96.0))).maintain_aspect_ratio(true));
        logo_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), brand::APP_NAME)
        });
        ui.add_space(theme::SP_2);
        ui.label(
            RichText::new(brand::APP_NAME)
                .font(theme::display_font())
                .color(theme::TEXT),
        );
        ui.add_space(theme::SP_1);
        ui.label(
            RichText::new("Satu ruang kerja untuk banyak AI agent")
                .size(theme::BODY_SIZE)
                .color(theme::MUTED),
        );
        ui.add_space(theme::SP_5);
    });

    let gap = theme::SP_3;
    let card_width = ((ui.available_width() - gap * 2.0) / 3.0).max(150.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (icon, title, description) in [
            (
                icons::Icon::Plus,
                "Buat percakapan",
                "Klik Percakapan Baru di sidebar untuk mulai.",
            ),
            (
                icons::Icon::Settings,
                "Pilih provider",
                "Gunakan Auto atau pilih provider di kanan atas.",
            ),
            (
                icons::Icon::Share,
                "Bagikan ke MCP",
                "Tandai percakapan aktif agar bisa dibaca lewat MCP.",
            ),
        ] {
            ui.allocate_ui_with_layout(vec2(card_width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(card_width);
                Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
                    .inner_margin(Margin::same(theme::SP_3 as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        icons::icon(ui, icon, theme::ACCENT);
                        ui.add_space(theme::SP_1);
                        ui.label(
                            RichText::new(title)
                                .size(theme::BODY_SIZE)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            Label::new(
                                RichText::new(description)
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            )
                            .wrap(),
                        );
                    });
            });
        }
    });

    ui.add_space(theme::SP_4);
    ui.vertical_centered(|ui| {
        ui.add(
            Label::new(
                RichText::new(
                    "Iris Echo offline: provider 'Iris Echo' bekerja offline untuk menguji alur chat.",
                )
                .size(theme::SMALL_SIZE)
                .color(theme::FAINT),
            )
            .wrap(),
        );
    });
}

fn message_row(ui: &mut Ui, message: &Message, logo: &egui::TextureHandle) {
    match message.role {
        Role::User => user_message(ui, message),
        Role::Assistant => assistant_message(ui, message, logo),
        Role::Tool => tool_message(ui, message),
        Role::System => system_message(ui, message),
    }
}

fn user_message(ui: &mut Ui, message: &Message) {
    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
        let max_width = (ui.available_width() * 0.80).max(180.0);
        ui.set_max_width(max_width);
        Frame::new()
            .fill(theme::USER_BUBBLE)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(theme::RADIUS_COMPOSER))
            .inner_margin(Margin::symmetric(theme::SP_3 as i8, 10))
            .show(ui, |ui| {
                ui.set_max_width((max_width - theme::SP_3 * 2.0).max(100.0));
                if message.source == "mcp" {
                    ui.label(
                        RichText::new("via MCP")
                            .size(theme::SMALL_SIZE)
                            .color(theme::FAINT),
                    );
                    ui.add_space(2.0);
                }
                ui.add(
                    Label::new(
                        RichText::new(&message.content)
                            .size(theme::BODY_SIZE)
                            .color(theme::TEXT),
                    )
                    .wrap()
                    .selectable(true),
                );
            });
    });
}

fn assistant_message(ui: &mut Ui, message: &Message, logo: &egui::TextureHandle) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((logo.id(), vec2(20.0, 20.0))).maintain_aspect_ratio(true));
            ui.add_space(theme::SP_1);
            let provider_label = match &message.provider {
                Some(provider) => format!("Asisten · {provider}"),
                None => "Asisten".to_string(),
            };
            ui.label(
                RichText::new(provider_label)
                    .size(theme::SMALL_SIZE)
                    .color(theme::MUTED),
            );
            if message.source == "mcp" {
                ui.label(
                    RichText::new("· via MCP")
                        .size(theme::SMALL_SIZE)
                        .color(theme::FAINT),
                );
            }
        });
        ui.add_space(theme::SP_1);
        ui.add(
            Label::new(
                RichText::new(&message.content)
                    .size(theme::BODY_SIZE)
                    .color(theme::TEXT),
            )
            .wrap()
            .selectable(true),
        );
    });
}

fn tool_message(ui: &mut Ui, message: &Message) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        let header = if message.source == "mcp" {
            "Tool · via MCP"
        } else {
            "Tool"
        };
        let response = Frame::new()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
            .inner_margin(Margin::symmetric(theme::SP_3 as i8, theme::SP_2 as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::CollapsingHeader::new(
                    RichText::new(header)
                        .size(theme::SMALL_SIZE)
                        .strong()
                        .color(theme::ORCHID),
                )
                .id_salt(("tool_message", message.id.as_str()))
                .wrap_mode(egui::TextWrapMode::Truncate)
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(&message.content)
                                .monospace()
                                .size(theme::MONO_SIZE)
                                .color(theme::TEXT),
                        )
                        .wrap()
                        .selectable(true),
                    );
                });
            });
        let rect = response.response.rect;
        let stripe = Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.top() + 8.0),
            egui::pos2(rect.left() + 4.0, rect.bottom() - 8.0),
        );
        ui.painter()
            .rect_filled(stripe, CornerRadius::same(2), theme::ORCHID);
    });
}

fn system_message(ui: &mut Ui, message: &Message) {
    let text = if message.source == "mcp" {
        format!("{} · via MCP", message.content)
    } else {
        message.content.clone()
    };
    ui.vertical_centered(|ui| {
        ui.add(
            Label::new(
                RichText::new(text)
                    .size(theme::SMALL_SIZE)
                    .color(theme::MUTED),
            )
            .wrap()
            .selectable(true),
        );
    });
}
