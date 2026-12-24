use std::time::Duration;

use egui::{
    Align, Align2, CornerRadius, CursorIcon, FontFamily, FontId, Label, Layout, Margin, Rect,
    Response, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2,
};

use crate::{brand, icons, theme, widgets};

use super::{IrisApp, View, relay_url_from_config};

const CONVERSATION_ROW_HEIGHT: f32 = 50.0;

impl IrisApp {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("sidebar_bottom")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| self.sidebar_status(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| self.sidebar_main(ui));
    }

    fn sidebar_main(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let logo = ui
                .add(
                    egui::Image::new((self.logo.id(), vec2(28.0, 28.0)))
                        .maintain_aspect_ratio(true),
                )
                .on_hover_text(format!(
                    "{} v{}\n{}",
                    brand::APP_NAME,
                    env!("CARGO_PKG_VERSION"),
                    brand::APP_TAGLINE
                ));
            logo.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Image,
                    ui.is_enabled(),
                    format!(
                        "{} v{} — {}",
                        brand::APP_NAME,
                        env!("CARGO_PKG_VERSION"),
                        brand::APP_TAGLINE
                    ),
                )
            });
            ui.label(
                RichText::new(brand::APP_NAME)
                    .font(theme::heading_font())
                    .color(theme::TEXT),
            );
        });
        ui.add_space(theme::SP_4);

        if new_chat_button(ui).clicked() {
            self.new_chat();
        }
        ui.add_space(theme::SP_4);

        let mut chosen_view = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for view in [
                View::Chat,
                View::Tools,
                View::Memory,
                View::Search,
                View::Settings,
            ] {
                if nav_row(ui, view, self.view == view).clicked() {
                    chosen_view = Some(view);
                }
            }
        });
        if let Some(view) = chosen_view {
            self.view = view;
        }

        ui.add_space(theme::SP_3);
        ui.label(
            RichText::new("PERCAKAPAN")
                .size(theme::SMALL_SIZE)
                .strong()
                .color(theme::FAINT),
        );
        ui.add_space(theme::SP_1);

        let conversations = self.conversations.clone();
        let active_id = self.active_id.clone();
        let shared_id = self.shared_id.clone();
        let mut clicked: Option<String> = None;
        let mut toggle: Option<String> = None;
        ScrollArea::vertical()
            .id_salt("conversation_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::SP_1;
                if conversations.is_empty() {
                    ui.add_space(theme::SP_1);
                    ui.add(
                        Label::new(
                            RichText::new("Belum ada percakapan. Mulai dengan percakapan baru.")
                                .color(theme::FAINT)
                                .size(theme::SMALL_SIZE),
                        )
                        .wrap(),
                    );
                }
                for conv in &conversations {
                    let is_active = active_id.as_deref() == Some(conv.id.as_str());
                    let is_shared = shared_id.as_deref() == Some(conv.id.as_str());
                    let (rect, row_response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), CONVERSATION_ROW_HEIGHT),
                        Sense::click(),
                    );
                    // Use the raw rect so hovering the share button doesn't hide it.
                    let hovered = ui.rect_contains_pointer(rect);
                    if is_active || hovered || row_response.is_pointer_button_down_on() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(theme::RADIUS_CONTROL),
                            theme::SURFACE_ALT,
                        );
                    }
                    if hovered {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }

                    let show_share = is_shared || hovered;
                    // Reserve the slot even while hidden so the title doesn't jump on hover.
                    let share_slot = 28.0;
                    let dot_slot = if is_shared { icons::ICON_SIZE } else { 0.0 };
                    let reserve = share_slot + dot_slot + theme::SP_1;

                    let content_rect = rect.shrink2(vec2(theme::SP_2, 3.0));
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(content_rect)
                            .layout(Layout::top_down(Align::Min))
                            .id_salt(("conversation_item", conv.id.as_str())),
                    );
                    child.set_width(content_rect.width());
                    child.spacing_mut().item_spacing = vec2(theme::SP_2, 2.0);

                    let mut share_clicked = false;
                    child.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::SP_1;
                        let title_width = (content_rect.width() - reserve).max(40.0);
                        ui.allocate_ui_with_layout(
                            vec2(title_width, 24.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&conv.title).size(theme::BODY_SIZE).color(
                                            if is_active { theme::TEXT } else { theme::MUTED },
                                        ),
                                    )
                                    .truncate()
                                    .selectable(false),
                                )
                                .on_hover_text(&conv.title);
                            },
                        );
                        if is_shared {
                            icons::icon(ui, icons::Icon::Status, theme::GOLD)
                                .on_hover_text("Dibagikan ke MCP");
                        }
                        if show_share {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let tip = if is_shared {
                                    "Berhenti dibagikan ke MCP"
                                } else {
                                    "Jadikan percakapan aktif untuk MCP"
                                };
                                if icons::icon_button(ui, icons::Icon::Share, tip, is_shared)
                                    .clicked()
                                {
                                    share_clicked = true;
                                }
                            });
                        }
                    });
                    child.add(
                        Label::new(
                            RichText::new(format!(
                                "{} · {}",
                                conv.source,
                                if conv.summary.is_some() {
                                    "ada ringkasan"
                                } else {
                                    "aktif"
                                }
                            ))
                            .size(theme::SMALL_SIZE)
                            .color(theme::FAINT),
                        )
                        .truncate()
                        .selectable(false),
                    );

                    if share_clicked {
                        toggle = Some(conv.id.clone());
                    } else if row_response.clicked() {
                        clicked = Some(conv.id.clone());
                    }
                }
            });
        if let Some(id) = clicked {
            self.select_conversation(&id);
        }
        if let Some(id) = toggle {
            self.toggle_share(&id);
        }
    }

    fn sidebar_status(&mut self, ui: &mut egui::Ui) {
        ui.add_space(theme::SP_2);
        ui.separator();
        let mut restart_bridge = false;
        ui.horizontal(|ui| {
            let (color, label) = if self.bridge_online {
                (theme::SUCCESS, "Bridge online")
            } else {
                (theme::MUTED, "Bridge offline")
            };
            icons::icon(ui, icons::Icon::Status, color);
            ui.label(
                RichText::new(label)
                    .size(theme::SMALL_SIZE)
                    .color(theme::TEXT),
            )
            .on_hover_text(&self.bridge_detail);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(widgets::secondary_button("Restart"))
                    .on_hover_text(
                        "Restart Iris Bridge daemon dan relay worker agar memakai konfigurasi terbaru",
                    )
                    .clicked()
                {
                    restart_bridge = true;
                }
            });
        });
        if restart_bridge {
            let pipe = self.core.config().bridge.pipe_name.clone();
            let relay = relay_url_from_config(&self.core.config().bridge);
            self.start_bridge_restart(pipe, relay);
            self.set_notice("Merestart Iris Bridge...");
        }
        if !self.approvals.is_empty() {
            ui.horizontal(|ui| {
                icons::icon(ui, icons::Icon::Status, theme::WARNING);
                ui.label(
                    RichText::new(format!("{} persetujuan menunggu", self.approvals.len()))
                        .size(theme::SMALL_SIZE)
                        .color(theme::WARNING),
                );
            });
        }
        if let Some(busy) = &self.tool_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(busy)
                        .size(theme::SMALL_SIZE)
                        .color(theme::MUTED),
                );
            });
        }
        if let Some((notice, at)) = &self.notice
            && at.elapsed() < Duration::from_secs(6)
        {
            ui.add(
                Label::new(
                    RichText::new(notice)
                        .size(theme::SMALL_SIZE)
                        .color(theme::ACCENT),
                )
                .wrap(),
            );
        }
    }
}

fn view_icon(view: View) -> icons::Icon {
    match view {
        View::Chat => icons::Icon::Chat,
        View::Tools => icons::Icon::Tools,
        View::Memory => icons::Icon::Memory,
        View::Search => icons::Icon::Search,
        View::Settings => icons::Icon::Settings,
    }
}

fn nav_row(ui: &mut Ui, view: View, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let hovered = response.hovered();
    if active || hovered || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(theme::RADIUS_CONTROL),
            theme::SURFACE_ALT,
        );
    }
    if active {
        let line_rect = Rect::from_center_size(
            pos2(rect.left() + 1.5, rect.center().y),
            vec2(3.0, rect.height() - 8.0),
        );
        ui.painter()
            .rect_filled(line_rect, CornerRadius::same(2), theme::ACCENT);
    }

    let icon_color = if active {
        theme::ACCENT
    } else if hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let text_color = if active || hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let icon_rect = Rect::from_center_size(rect.center(), vec2(icons::ICON_SIZE, icons::ICON_SIZE));
    let icon_rect = icon_rect.translate(vec2(-rect.width() / 2.0 + 18.0, 0.0));
    icons::paint(ui.painter(), icon_rect, view_icon(view), icon_color, 1.5);
    ui.painter().text(
        pos2(icon_rect.right() + theme::SP_2, rect.center().y),
        Align2::LEFT_CENTER,
        view.label(),
        FontId::new(theme::BODY_SIZE, FontFamily::Proportional),
        text_color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

fn new_chat_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if pressed {
        theme::ACCENT_FILL.gamma_multiply(0.9)
    } else if hovered {
        theme::ACCENT_FILL.gamma_multiply(1.12)
    } else {
        theme::ACCENT_FILL
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_CONTROL), fill);

    let label = "Percakapan Baru";
    let font = FontId::new(theme::BUTTON_SIZE, FontFamily::Proportional);
    let label_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme::ON_ACCENT)
        .size()
        .x;
    let content_width = icons::ICON_SIZE + theme::SP_1 + label_width;
    let start_x = rect.center().x - content_width / 2.0;
    let icon_rect = Rect::from_min_size(
        pos2(start_x, rect.center().y - icons::ICON_SIZE / 2.0),
        vec2(icons::ICON_SIZE, icons::ICON_SIZE),
    );
    icons::paint(
        ui.painter(),
        icon_rect,
        icons::Icon::Plus,
        theme::ON_ACCENT,
        1.7,
    );
    ui.painter().text(
        pos2(icon_rect.right() + theme::SP_1, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        theme::ON_ACCENT,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}
