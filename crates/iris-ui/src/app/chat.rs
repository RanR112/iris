use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    KeyboardShortcut, Label, Layout, Margin, Modifiers, Painter, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextStyle, Ui, pos2, vec2,
};

use iris_common::{ChatViewMode, Message, ProviderDescriptor, Role, claude_panel_label};

use crate::brand::ProviderLogos;
use crate::{brand, icons, theme, widgets};

use super::IrisApp;
use super::chat_view::{self, ChatItem, PendingSend, PendingState, ProviderTab};

const CHAT_COLUMN_MAX_WIDTH: f32 = 760.0;
const COMPOSER_INPUT_ID: &str = "composer_input";

impl IrisApp {
    pub(super) fn chat(&mut self, ui: &mut egui::Ui) {
        let mut send = false;
        let active_id = self.active_id.clone();
        let mode = active_id
            .as_deref()
            .map(|id| self.chat_mode(id))
            .unwrap_or_default();
        let pending = self
            .pending_send
            .as_ref()
            .filter(|p| active_id.as_deref() == Some(p.conversation_id.as_str()))
            .cloned();
        let conv_key = active_id.clone().unwrap_or_default();
        let tabs = chat_view::provider_tabs(&self.messages, pending.as_ref(), &conv_key);
        let stored_tab = active_id
            .as_deref()
            .and_then(|id| self.active_tabs.get(id))
            .map(String::as_str);
        let effective_tab = chat_view::effective_active_tab(
            &tabs,
            stored_tab,
            &self.messages,
            pending.as_ref(),
            &conv_key,
        );
        let claude_panel_label = if mode == ChatViewMode::PerProvider {
            effective_tab.as_deref().and_then(claude_panel_label)
        } else {
            None
        };
        let providers = self.providers.clone();
        let logos = &self.provider_logos;
        let mut open_tab: Option<String> = None;
        let mut retry = false;
        let mut new_provider: Option<String> = None;

        let is_sending = self.sending_conversation.is_some();
        let can_type = !is_sending;
        let selected_provider = self.selected_provider.clone();
        let selected_name = provider_display_name(&providers, &selected_provider);
        let footer_note = if mode == ChatViewMode::PerProvider && active_id.is_some() {
            Some(if selected_provider == "auto" {
                "Auto routing also reads messages from other providers".to_string()
            } else {
                format!("{selected_name} also reads messages from other providers")
            })
        } else {
            None
        };
        let placeholder = if mode == ChatViewMode::PerProvider
            && selected_provider != "auto"
            && active_id.is_some()
        {
            format!("Type a message to {selected_name}...")
        } else {
            "Type a message...".to_string()
        };

        egui::Panel::bottom("composer")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(theme::SP_5 as i8, theme::SP_3 as i8)),
            )
            .show(ui, |ui| {
                if let Some(label) = claude_panel_label {
                    chat_column(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{label} · read-only"))
                                    .strong()
                                    .color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(
                                    "Synced from Claude in Chrome to this shared chat. Replies continue in Claude; this panel has no input, send, delegation, or handoff.",
                                )
                                .size(theme::SMALL_SIZE)
                                .color(theme::MUTED),
                            );
                        });
                    });
                    return;
                }
                chat_column(ui, |ui| {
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
                            let picker_font =
                                FontId::new(theme::BUTTON_SIZE, FontFamily::Proportional);
                            let name_width = ui
                                .painter()
                                .layout_no_wrap(selected_name.clone(), picker_font, theme::TEXT)
                                .size()
                                .x;
                            let picker_width = (name_width + 68.0).clamp(132.0, 200.0);

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(theme::SP_2, theme::SP_2);
                                if let Some(provider) = provider_picker(
                                    ui,
                                    &selected_provider,
                                    &selected_name,
                                    &providers,
                                    logos,
                                    can_type,
                                    picker_width,
                                ) {
                                    new_provider = Some(provider);
                                }
                                let input_width =
                                    (ui.available_width() - 32.0 - theme::SP_2).max(100.0);
                                ui.allocate_ui_with_layout(
                                    vec2(input_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(input_width);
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
                                                            .desired_rows(1)
                                                            .desired_width(f32::INFINITY)
                                                            .frame(Frame::new())
                                                            .margin(Margin::same(0))
                                                            .return_key(KeyboardShortcut::new(
                                                                Modifiers::SHIFT,
                                                                Key::Enter,
                                                            ))
                                                            .hint_text(placeholder),
                                                    );
                                                    if resp.has_focus()
                                                        && ui.input(|i| {
                                                            i.key_pressed(Key::Enter)
                                                                && !i.modifiers.shift
                                                        })
                                                    {
                                                        send = true;
                                                    }
                                                });
                                        });
                                    },
                                );
                                let can_send = can_type && !self.input.trim().is_empty();
                                if send_button(ui, can_send).clicked() && can_send {
                                    send = true;
                                }
                            });

                            ui.add_space(theme::SP_1);
                            let hint = "Enter to send · Shift+Enter for new line";
                            let small_font =
                                FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
                            let hint_width = ui
                                .painter()
                                .layout_no_wrap(hint.to_owned(), small_font.clone(), theme::FAINT)
                                .size()
                                .x;
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), 16.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    if let Some(note) = &footer_note {
                                        let note_max =
                                            (ui.available_width() - hint_width - theme::SP_3)
                                                .max(0.0);
                                        let note_text = truncate_to_width(
                                            ui.painter(),
                                            note,
                                            &small_font,
                                            note_max,
                                        );
                                        ui.add(
                                            Label::new(
                                                RichText::new(note_text)
                                                    .size(theme::SMALL_SIZE)
                                                    .color(theme::FAINT),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(note);
                                    }
                                    let remaining = ui.available_width();
                                    ui.add_space((remaining - hint_width).max(0.0));
                                    ui.label(
                                        RichText::new(hint)
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::FAINT),
                                    );
                                },
                            );
                        });
                });
            });

        let show_tabs = mode == ChatViewMode::PerProvider
            && !tabs.is_empty()
            && (!self.messages.is_empty() || pending.is_some());
        let tab_viewport_width = ui.available_width() - 2.0 * theme::SP_5;
        if mode == ChatViewMode::PerProvider
            && (tab_viewport_width - self.last_tab_panel_width).abs() > 1.0
        {
            self.last_tab_panel_width = tab_viewport_width;
            self.scroll_to_active_tab = true;
        }
        let scroll_to_active = self.scroll_to_active_tab;
        if show_tabs {
            egui::Panel::top("provider_tabs")
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(theme::BG)
                        .inner_margin(Margin::symmetric(theme::SP_5 as i8, 6)),
                )
                .show(ui, |ui| {
                    chat_column(ui, |ui| {
                        let phase = ((ui.input(|i| i.time) % 1.1) / 1.1) as f32;
                        let mut clicked_tab: Option<String> = None;
                        ScrollArea::horizontal()
                            .id_salt("provider_tabs_scroll")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = theme::SP_1;
                                    for tab in &tabs {
                                        let name =
                                            provider_display_name(&providers, &tab.provider_id);
                                        let active = effective_tab.as_deref()
                                            == Some(tab.provider_id.as_str());
                                        let unread = self
                                            .unread_providers
                                            .contains(&(conv_key.clone(), tab.provider_id.clone()));
                                        let response = provider_tab(
                                            ui, tab, &name, logos, active, unread, phase,
                                        );
                                        if active && scroll_to_active {
                                            response.scroll_to_me(None);
                                        }
                                        if response.clicked() {
                                            clicked_tab = Some(tab.provider_id.clone());
                                        }
                                    }
                                });
                            });
                        if let Some(id) = clicked_tab {
                            open_tab = Some(id);
                        }
                    });
                    let rect = ui.max_rect();
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom() - 0.5,
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                    );
                });
        }
        self.scroll_to_active_tab = false;

        let logo = self.logo.clone();
        let messages = self.messages.clone();
        let stick = self.scroll_to_bottom;
        self.scroll_to_bottom = false;
        let items = chat_view::visible_items(
            &messages,
            mode,
            effective_tab.as_deref(),
            pending.as_ref(),
            &conv_key,
        );
        let show_empty = active_id.is_none() || (messages.is_empty() && pending.is_none());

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

                            if show_empty {
                                empty_chat_state(ui, &logo);
                            } else {
                                ScrollArea::vertical()
                                    .id_salt("messages")
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        for (index, item) in items.iter().enumerate() {
                                            if index > 0 {
                                                ui.add_space(theme::SP_4);
                                            }
                                            match item {
                                                ChatItem::Message(message) => match message.role {
                                                    Role::User => {
                                                        user_message(ui, message, &providers, logos)
                                                    }
                                                    Role::Assistant => assistant_message(
                                                        ui, message, &providers, logos,
                                                    ),
                                                    Role::Tool => tool_message(ui, message),
                                                    Role::System => system_message(ui, message),
                                                },
                                                ChatItem::HiddenGroup { provider_id, count } => {
                                                    let name = provider_display_name(
                                                        &providers,
                                                        provider_id,
                                                    );
                                                    if hidden_separator(
                                                        ui,
                                                        provider_id,
                                                        &name,
                                                        *count,
                                                        logos,
                                                    )
                                                    .clicked()
                                                    {
                                                        open_tab = Some(provider_id.clone());
                                                    }
                                                }
                                                ChatItem::Pending(current) => {
                                                    if pending_message(
                                                        ui, current, &providers, logos,
                                                    ) {
                                                        retry = true;
                                                    }
                                                }
                                            }
                                        }
                                        if stick {
                                            ui.scroll_to_cursor(Some(Align::BOTTOM));
                                        }
                                    });
                            }
                        },
                    );
                });
            });

        if let Some(id) = open_tab {
            self.activate_tab(&id);
        }
        if let Some(provider) = new_provider {
            self.change_provider(&provider);
        }
        if retry {
            self.retry_current_send();
        }
        if send && claude_panel_label.is_none() {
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

fn pretty_provider_id(provider_id: &str) -> String {
    provider_id
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn provider_display_name(providers: &[ProviderDescriptor], provider_id: &str) -> String {
    if let Some(label) = claude_panel_label(provider_id) {
        return label.to_string();
    }
    if provider_id == "auto" {
        return "Auto (smart routing)".to_string();
    }
    providers
        .iter()
        .find(|p| p.id == provider_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| pretty_provider_id(provider_id))
}

fn provider_status_label(status: &str) -> String {
    if status == "ready" {
        "ready".to_string()
    } else if status == "not_installed" {
        "not installed".to_string()
    } else if let Some(env) = status.strip_prefix("needs_api_key:") {
        format!("needs API key ({env})")
    } else {
        status.to_string()
    }
}

fn provider_status_color(status: &str) -> Color32 {
    if status == "ready" {
        theme::SUCCESS
    } else if status.starts_with("needs_api_key") {
        theme::WARNING
    } else {
        theme::MUTED
    }
}

fn truncate_to_width(painter: &Painter, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let color = theme::TEXT;
    if painter
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x
        <= max_width
    {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('…');
        if painter
            .layout_no_wrap(candidate, font.clone(), color)
            .size()
            .x
            > max_width
        {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn provider_picker(
    ui: &mut Ui,
    selected_id: &str,
    selected_name: &str,
    providers: &[ProviderDescriptor],
    logos: &ProviderLogos,
    enabled: bool,
    width: f32,
) -> Option<String> {
    let mut chosen = None;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        theme::INPUT_BG
    } else if pressed {
        theme::ACCENT_SOFT
    } else if hovered {
        theme::SURFACE_ALT
    } else {
        theme::SURFACE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_CONTROL), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_CONTROL),
        Stroke::new(1.0, theme::BORDER_SUBTLE),
        StrokeKind::Inside,
    );
    let center_y = rect.center().y;
    let badge_rect = Rect::from_min_size(pos2(rect.left() + 8.0, center_y - 8.0), vec2(16.0, 16.0));
    widgets::paint_provider_badge(ui.painter(), badge_rect, selected_id, selected_name, logos);
    let chevron_rect = Rect::from_min_size(
        pos2(rect.right() - 8.0 - 16.0, center_y - 8.0),
        vec2(16.0, 16.0),
    );
    icons::paint(
        ui.painter(),
        chevron_rect,
        icons::Icon::ChevronDown,
        if enabled { theme::MUTED } else { theme::FAINT },
        1.5,
    );
    let text_left = badge_rect.right() + 6.0;
    let text_right = chevron_rect.left() - 6.0;
    let font = FontId::new(theme::BUTTON_SIZE, FontFamily::Proportional);
    let text = truncate_to_width(ui.painter(), selected_name, &font, text_right - text_left);
    ui.painter().text(
        pos2(text_left, center_y),
        Align2::LEFT_CENTER,
        text,
        font,
        if enabled { theme::TEXT } else { theme::MUTED },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if !enabled {
        return None;
    }
    let response = response.on_hover_text("Choose provider");
    egui::Popup::menu(&response).width(384.0).show(|ui| {
        ui.set_min_width(368.0);
        if provider_option_row(
            ui,
            selected_id == "auto",
            "auto",
            "Auto (smart routing)",
            "smart routing",
            theme::ACCENT,
            logos,
        )
        .clicked()
        {
            chosen = Some("auto".to_string());
            ui.close();
        }
        for provider in providers {
            let detail = provider_status_label(&provider.status);
            let detail_color = provider_status_color(&provider.status);
            if provider_option_row(
                ui,
                selected_id == provider.id,
                &provider.id,
                &provider.name,
                &detail,
                detail_color,
                logos,
            )
            .clicked()
            {
                chosen = Some(provider.id.clone());
                ui.close();
            }
        }
    });
    chosen
}

fn provider_option_row(
    ui: &mut Ui,
    selected: bool,
    provider_id: &str,
    name: &str,
    detail: &str,
    detail_color: Color32,
    logos: &ProviderLogos,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        theme::ACCENT_SOFT
    } else if hovered {
        theme::SURFACE_ALT
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let badge_rect = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    widgets::paint_provider_badge(ui.painter(), badge_rect, provider_id, name, logos);
    let detail_font = FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
    let detail_w = ui
        .painter()
        .layout_no_wrap(detail.to_owned(), detail_font.clone(), detail_color)
        .size()
        .x;
    ui.painter().text(
        pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        detail,
        detail_font,
        detail_color,
    );
    let name_font = FontId::new(13.0, theme::semibold_family());
    let name_left = badge_rect.right() + 8.0;
    let name_width = (rect.right() - 10.0 - detail_w - 12.0 - name_left).max(40.0);
    let name_text = truncate_to_width(ui.painter(), name, &name_font, name_width);
    ui.painter().text(
        pos2(name_left, rect.center().y),
        Align2::LEFT_CENTER,
        name_text,
        name_font,
        theme::TEXT,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

fn provider_tab(
    ui: &mut Ui,
    tab: &ProviderTab,
    name: &str,
    logos: &ProviderLogos,
    active: bool,
    unread: bool,
    phase: f32,
) -> Response {
    let name_font = FontId::new(13.0, theme::semibold_family());
    let count_font = FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
    let name_w = ui
        .painter()
        .layout_no_wrap(name.to_owned(), name_font.clone(), theme::TEXT)
        .size()
        .x;
    let count_text = tab.answer_count.to_string();
    let count_w = ui
        .painter()
        .layout_no_wrap(count_text.clone(), count_font.clone(), theme::TEXT)
        .size()
        .x;
    let pad_x = theme::SP_3;
    let width = pad_x + 16.0 + 6.0 + name_w + 8.0 + count_w + 10.0 + 8.0 + pad_x;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let hovered = response.hovered();
    if hovered && !active {
        let hover_rect = Rect::from_min_max(
            pos2(rect.left(), rect.top() + 3.0),
            pos2(rect.right(), rect.bottom() - 2.0),
        );
        ui.painter().rect_filled(
            hover_rect,
            CornerRadius::same(6),
            theme::tint(theme::SURFACE_ALT, 160),
        );
    }
    let center_y = rect.center().y - 1.0;
    let badge_rect =
        Rect::from_min_size(pos2(rect.left() + pad_x, center_y - 8.0), vec2(16.0, 16.0));
    widgets::paint_provider_badge(ui.painter(), badge_rect, &tab.provider_id, name, logos);
    let name_x = badge_rect.right() + 6.0;
    ui.painter().text(
        pos2(name_x, center_y),
        Align2::LEFT_CENTER,
        name,
        name_font,
        if active { theme::TEXT } else { theme::MUTED },
    );
    let count_x = name_x + name_w + 8.0;
    ui.painter().text(
        pos2(count_x, center_y),
        Align2::LEFT_CENTER,
        count_text,
        count_font,
        if active { theme::MUTED } else { theme::FAINT },
    );
    let dot_center = pos2(rect.right() - pad_x - 4.0, center_y);
    if tab.is_answering {
        let wave = 0.5 + 0.5 * (phase * std::f32::consts::TAU).sin();
        let alpha = 0.35 + 0.65 * wave;
        ui.painter().circle_filled(
            dot_center,
            4.0 + wave,
            theme::tint(theme::ACCENT, (90.0 * wave) as u8 + 30),
        );
        ui.painter().circle_filled(
            dot_center,
            3.0,
            theme::ACCENT.gamma_multiply(alpha.max(0.4)),
        );
    } else if tab.has_failed {
        ui.painter().circle_filled(dot_center, 3.0, theme::DANGER);
    } else if unread {
        ui.painter().circle_filled(dot_center, 3.0, theme::ACCENT);
    }
    if active {
        let underline = Rect::from_min_max(
            pos2(rect.left() + 4.0, rect.bottom() - 2.5),
            pos2(rect.right() - 4.0, rect.bottom()),
        );
        ui.painter()
            .rect_filled(underline, CornerRadius::same(1), theme::ACCENT);
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let tip = format!(
        "{name} · {} answer{}",
        tab.answer_count,
        if tab.answer_count == 1 { "" } else { "s" }
    );
    response.on_hover_text(tip)
}

fn hidden_separator(
    ui: &mut Ui,
    provider_id: &str,
    name: &str,
    count: usize,
    logos: &ProviderLogos,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let hovered = response.hovered();
    let font = FontId::new(theme::SMALL_SIZE, FontFamily::Proportional);
    let lead = format!("{count} message{} with", if count == 1 { "" } else { "s" });
    let tail = "View";
    let lead_w = ui
        .painter()
        .layout_no_wrap(lead.clone(), font.clone(), theme::TEXT)
        .size()
        .x;
    let name_w = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font.clone(), theme::TEXT)
        .size()
        .x;
    let tail_w = ui
        .painter()
        .layout_no_wrap(tail.to_owned(), font.clone(), theme::TEXT)
        .size()
        .x;
    let badge = 14.0;
    let cluster_w = lead_w + 5.0 + badge + 5.0 + name_w + 8.0 + 3.0 + 8.0 + tail_w;
    let center_y = rect.center().y;
    let cluster_left = (rect.center().x - cluster_w / 2.0).max(rect.left());
    let gap = 12.0;
    let line_color = theme::BORDER_SUBTLE;
    ui.painter().line_segment(
        [
            pos2(rect.left(), center_y),
            pos2((cluster_left - gap).max(rect.left()), center_y),
        ],
        Stroke::new(1.0, line_color),
    );
    ui.painter().line_segment(
        [
            pos2((cluster_left + cluster_w + gap).min(rect.right()), center_y),
            pos2(rect.right(), center_y),
        ],
        Stroke::new(1.0, line_color),
    );
    let mut x = cluster_left;
    let base_color = if hovered { theme::MUTED } else { theme::FAINT };
    ui.painter().text(
        pos2(x, center_y),
        Align2::LEFT_CENTER,
        lead,
        font.clone(),
        base_color,
    );
    x += lead_w + 5.0;
    let badge_rect = Rect::from_min_size(pos2(x, center_y - badge / 2.0), vec2(badge, badge));
    widgets::paint_provider_badge(ui.painter(), badge_rect, provider_id, name, logos);
    x += badge + 5.0;
    ui.painter().text(
        pos2(x, center_y),
        Align2::LEFT_CENTER,
        name,
        font.clone(),
        if hovered { theme::TEXT } else { theme::MUTED },
    );
    x += name_w + 8.0;
    ui.painter()
        .circle_filled(pos2(x + 1.5, center_y), 1.5, theme::FAINT);
    x += 11.0;
    ui.painter().text(
        pos2(x, center_y),
        Align2::CENTER_CENTER,
        tail,
        font,
        theme::ACCENT,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.on_hover_text(format!("Open the {name} tab"))
}

fn pending_message(
    ui: &mut Ui,
    pending: &PendingSend,
    providers: &[ProviderDescriptor],
    logos: &ProviderLogos,
) -> bool {
    let mut retry = false;
    let target_provider = pending.view_provider();
    if !pending.user_message_persisted {
        let marker_provider = target_provider.unwrap_or(pending.requested_provider.as_str());
        let marker_name = provider_display_name(providers, marker_provider);
        user_bubble(
            ui,
            &pending.content,
            false,
            Some((marker_provider, marker_name.as_str())),
            logos,
        );
        ui.add_space(theme::SP_4);
    }
    let (display_id, display_name) = match target_provider {
        Some(id) => (id.to_string(), provider_display_name(providers, id)),
        None => ("auto".to_string(), "Auto (smart routing)".to_string()),
    };
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::provider_badge(ui, &display_id, &display_name, logos, 16.0);
            ui.label(
                RichText::new(&display_name)
                    .font(FontId::new(13.0, theme::semibold_family()))
                    .color(theme::TEXT),
            );
        });
        ui.add_space(theme::SP_1);
        match &pending.state {
            PendingState::Sending => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Iris is composing a reply...")
                            .size(theme::BODY_SIZE)
                            .color(theme::MUTED),
                    );
                });
            }
            PendingState::Failed(error) => {
                Frame::new()
                    .fill(theme::DANGER_SOFT)
                    .stroke(Stroke::new(1.0, theme::DANGER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                    .inner_margin(Margin::symmetric(theme::SP_3 as i8, theme::SP_2 as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(error)
                                    .size(theme::BODY_SIZE)
                                    .color(theme::TEXT),
                            )
                            .wrap()
                            .selectable(true),
                        );
                        ui.add_space(theme::SP_2);
                        if ui.add(widgets::secondary_button("Try again")).clicked() {
                            retry = true;
                        }
                    });
            }
        }
    });
    retry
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
    response.on_hover_text("Send message (Enter)")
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
            RichText::new("One workspace for many AI agents")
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
                "Start a conversation",
                "Click New Chat in the sidebar to get started.",
            ),
            (
                icons::Icon::Settings,
                "Choose a provider",
                "Pick a provider in the message composer, or use Auto.",
            ),
            (
                icons::Icon::Share,
                "Share to MCP",
                "Mark a conversation active so it can be read via MCP.",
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
                    "Iris Echo offline: the 'Iris Echo' provider works offline to test the chat flow.",
                )
                .size(theme::SMALL_SIZE)
                .color(theme::FAINT),
            )
            .wrap(),
        );
    });
}

fn user_message(
    ui: &mut Ui,
    message: &Message,
    providers: &[ProviderDescriptor],
    logos: &ProviderLogos,
) {
    let target = message
        .provider
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(|id| (id, provider_display_name(providers, id)));
    user_bubble(
        ui,
        &message.content,
        message.source == "mcp",
        target.as_ref().map(|(id, name)| (*id, name.as_str())),
        logos,
    );
}

fn user_bubble(
    ui: &mut Ui,
    content: &str,
    via_mcp: bool,
    target: Option<(&str, &str)>,
    logos: &ProviderLogos,
) {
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
                if via_mcp {
                    ui.label(
                        RichText::new("via MCP")
                            .size(theme::SMALL_SIZE)
                            .color(theme::FAINT),
                    );
                    ui.add_space(2.0);
                }
                ui.add(
                    Label::new(
                        RichText::new(content)
                            .size(theme::BODY_SIZE)
                            .color(theme::TEXT),
                    )
                    .wrap()
                    .selectable(true),
                );
            });
    });
    if let Some((provider_id, provider_name)) = target {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 16.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                widgets::provider_badge(ui, provider_id, provider_name, logos, 12.0)
                    .on_hover_text(format!("Sent to {provider_name}"));
                ui.label(
                    RichText::new("to")
                        .size(theme::SMALL_SIZE)
                        .color(theme::FAINT),
                );
            },
        );
    }
}

fn assistant_message(
    ui: &mut Ui,
    message: &Message,
    providers: &[ProviderDescriptor],
    logos: &ProviderLogos,
) {
    let (provider_id, provider_name) = match message.provider.as_deref().filter(|p| !p.is_empty()) {
        Some(id) => (id.to_string(), provider_display_name(providers, id)),
        None => ("assistant".to_string(), "Assistant".to_string()),
    };
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::provider_badge(ui, &provider_id, &provider_name, logos, 16.0);
            ui.label(
                RichText::new(&provider_name)
                    .font(FontId::new(13.0, theme::semibold_family()))
                    .color(theme::TEXT),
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
