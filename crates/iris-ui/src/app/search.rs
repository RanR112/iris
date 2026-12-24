use egui::{Align, Label, Layout, RichText, ScrollArea, Ui, vec2};

use iris_common::MemoryScope;

use crate::{theme, widgets};

use super::{IrisApp, View, truncate_chars};

impl IrisApp {
    pub(super) fn search_view(&mut self, ui: &mut egui::Ui) {
        let conversations = self.search_conversations.clone();
        let messages = self.search_messages.clone();
        let memory = self.search_memory.clone();
        let mut run = false;
        let mut open_conversation: Option<String> = None;

        ScrollArea::vertical()
            .id_salt("search_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::centered_column(ui, 880.0, |ui| {
                    ui.add_space(theme::SP_5);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Cari lintas judul/ringkasan percakapan, riwayat pesan, dan memori (global + percakapan).",
                            )
                            .size(theme::BODY_SIZE)
                            .color(theme::MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(theme::SP_4);

                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .desired_width(460.0)
                                    .hint_text("Kata kunci pencarian..."),
                            );
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                run = true;
                            }
                            if ui
                                .add(widgets::primary_button("Cari"))
                                .clicked()
                            {
                                run = true;
                            }
                        });
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(
                            ui,
                            format!("Percakapan ({})", conversations.len()),
                        );
                        ui.add_space(theme::SP_1);
                        if conversations.is_empty() {
                            ui.label(
                                RichText::new("Tidak ada judul/ringkasan yang cocok.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, conv) in conversations.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            let snippet = match &conv.summary {
                                Some(summary) => {
                                    format!("{} · {}", conv.source, truncate_chars(summary, 220))
                                }
                                None => conv.source.clone(),
                            };
                            if search_item_row(
                                ui,
                                &conv.title,
                                &snippet,
                                Some("Buka"),
                            ) {
                                open_conversation = Some(conv.id.clone());
                            }
                        }
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, format!("Pesan ({})", messages.len()));
                        ui.add_space(theme::SP_1);
                        if messages.is_empty() {
                            ui.label(
                                RichText::new("Tidak ada pesan yang cocok.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, hit) in messages.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            let title = format!(
                                "{} · {}",
                                hit.conversation_title,
                                hit.message.role.as_str()
                            );
                            let snippet = truncate_chars(&hit.message.content, 260);
                            if search_item_row(ui, &title, &snippet, Some("Buka")) {
                                open_conversation = Some(hit.message.conversation_id.clone());
                            }
                        }
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, format!("Memori ({})", memory.len()));
                        ui.add_space(theme::SP_1);
                        if memory.is_empty() {
                            ui.label(
                                RichText::new("Tidak ada memori yang cocok.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, item) in memory.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            let scope = match item.scope {
                                MemoryScope::Global => "global",
                                MemoryScope::Conversation => "percakapan",
                            };
                            let snippet =
                                format!("{} · {}", scope, truncate_chars(&item.content, 260));
                            let action = item.conversation_id.as_ref().map(|_| "Buka");
                            if search_item_row(ui, &item.key, &snippet, action)
                                && let Some(conv_id) = &item.conversation_id
                            {
                                open_conversation = Some(conv_id.clone());
                            }
                        }
                    });
                    ui.add_space(theme::SP_5);
                });
            });

        if run {
            self.run_search();
        }
        if let Some(id) = open_conversation {
            self.select_conversation(&id);
            self.view = View::Chat;
        }
    }
}

fn search_item_row(ui: &mut Ui, title: &str, snippet: &str, action_label: Option<&str>) -> bool {
    let mut activated = false;
    ui.horizontal(|ui| {
        let action_slot = if action_label.is_some() { 84.0 } else { 0.0 };
        let gap = if action_label.is_some() {
            theme::SP_2
        } else {
            0.0
        };
        let content_width = (ui.available_width() - action_slot - gap).max(120.0);
        ui.allocate_ui_with_layout(
            vec2(content_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(content_width);
                ui.add(
                    Label::new(
                        RichText::new(title)
                            .size(theme::BODY_SIZE)
                            .strong()
                            .color(theme::TEXT),
                    )
                    .truncate()
                    .selectable(true),
                )
                .on_hover_text(title);
                if !snippet.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(snippet)
                                .size(theme::SMALL_SIZE)
                                .color(theme::MUTED),
                        )
                        .truncate()
                        .selectable(false),
                    )
                    .on_hover_text(snippet);
                }
            },
        );
        if let Some(action_label) = action_label {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(widgets::secondary_button(action_label)).clicked() {
                    activated = true;
                }
            });
        }
    });
    activated
}
