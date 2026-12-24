use egui::{Align, Label, Layout, RichText, ScrollArea, Ui, vec2};

use iris_common::MemoryScope;

use crate::{theme, widgets};

use super::{IrisApp, truncate_chars};

impl IrisApp {
    pub(super) fn memory_view(&mut self, ui: &mut egui::Ui) {
        let global = self.memory_global.clone();
        let conversation = self.memory_conversation.clone();
        let links = self.conversation_links.clone();
        let active_title = self
            .active_id
            .as_deref()
            .and_then(|id| self.conversations.iter().find(|c| c.id == id))
            .map(|c| c.title.clone());
        let has_active = active_title.is_some();
        let mut save_memory = false;
        let mut delete_memory: Option<String> = None;
        let mut add_link = false;
        let mut remove_link: Option<(String, String)> = None;

        ScrollArea::vertical()
            .id_salt("memory_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::centered_column(ui, 880.0, |ui| {
                    ui.add_space(theme::SP_5);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Kelola memori global, memori percakapan, dan tautan percakapan secara eksplisit.",
                            )
                            .size(theme::BODY_SIZE)
                            .color(theme::MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(theme::SP_4);

                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, format!("Memori Global ({})", global.len()));
                        ui.add_space(theme::SP_1);
                        if global.is_empty() {
                            ui.label(
                                RichText::new("Belum ada memori global.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, item) in global.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            if memory_row(ui, &item.key, &item.content) {
                                delete_memory = Some(item.id.clone());
                            }
                        }
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let title = active_title
                            .as_deref()
                            .map(|t| {
                                format!(
                                    "Memori Percakapan · {} ({})",
                                    truncate_chars(t, 36),
                                    conversation.len()
                                )
                            })
                            .unwrap_or_else(|| "Memori Percakapan".to_string());
                        widgets::section_title(ui, title);
                        ui.add_space(theme::SP_1);
                        if !has_active {
                            ui.label(
                                RichText::new("Pilih percakapan aktif terlebih dahulu.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        } else if conversation.is_empty() {
                            ui.label(
                                RichText::new("Belum ada memori percakapan.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, item) in conversation.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            if memory_row(ui, &item.key, &item.content) {
                                delete_memory = Some(item.id.clone());
                            }
                        }
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, "Tambah / Perbarui Memori");
                        ui.add_space(theme::SP_1);
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.memory_conversation_scope,
                                false,
                                "Global",
                            );
                            ui.selectable_value(
                                &mut self.memory_conversation_scope,
                                true,
                                "Percakapan aktif",
                            );
                        });
                        ui.add_space(theme::SP_1);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Key").size(theme::SMALL_SIZE).color(theme::MUTED));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.memory_key)
                                    .desired_width(260.0)
                                    .hint_text("mis. preferensi-bahasa"),
                            );
                        });
                        ui.add_space(theme::SP_1);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.memory_content)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .hint_text("Isi memori yang relevan untuk konteks..."),
                        );
                        ui.add_space(theme::SP_2);
                        let can_save = !self.memory_key.trim().is_empty()
                            && !self.memory_content.trim().is_empty()
                            && (!self.memory_conversation_scope || has_active);
                        if ui
                            .add_enabled(can_save, widgets::primary_button("Simpan Memori"))
                            .clicked()
                        {
                            save_memory = true;
                        }
                    });

                    ui.add_space(theme::SP_4);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(
                            ui,
                            format!("Tautan Percakapan ({})", links.len()),
                        );
                        ui.add_space(theme::SP_1);
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "Tautan menghubungkan percakapan Iris dengan chat/sesi eksternal (mis. Claude) untuk sinkronisasi eksplisit.",
                                )
                                .size(theme::SMALL_SIZE)
                                .color(theme::MUTED),
                            )
                            .wrap(),
                        );
                        if links.is_empty() {
                            ui.add_space(theme::SP_1);
                            ui.label(
                                RichText::new("Belum ada tautan untuk percakapan aktif.")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                        for (index, link) in links.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(theme::SP_2);
                                ui.separator();
                            }
                            ui.add_space(theme::SP_2);
                            ui.horizontal(|ui| {
                                let action_slot = 84.0;
                                let content_width =
                                    (ui.available_width() - action_slot - theme::SP_2).max(120.0);
                                let reference = format!(
                                    "{} · {}",
                                    link.external_client, link.external_reference
                                );
                                ui.allocate_ui_with_layout(
                                    vec2(content_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(content_width);
                                        ui.add(
                                            Label::new(
                                                RichText::new(&reference)
                                                    .monospace()
                                                    .size(theme::MONO_SIZE)
                                                    .color(theme::TEXT),
                                            )
                                            .truncate()
                                            .selectable(true),
                                        )
                                        .on_hover_text(&reference);
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(widgets::danger_button("Hapus")).clicked() {
                                        remove_link = Some((
                                            link.external_client.clone(),
                                            link.external_reference.clone(),
                                        ));
                                    }
                                });
                            });
                        }
                        ui.add_space(theme::SP_2);
                        ui.separator();
                        ui.add_space(theme::SP_2);
                        ui.add_enabled_ui(has_active, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Client")
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.link_client)
                                        .desired_width(140.0)
                                        .hint_text("claude"),
                                );
                                ui.label(
                                    RichText::new("Reference")
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.link_reference)
                                        .desired_width(220.0)
                                        .hint_text("chat/session id"),
                                );
                                let can_link = !self.link_client.trim().is_empty()
                                    && !self.link_reference.trim().is_empty();
                                if ui
                                    .add_enabled(can_link, widgets::primary_button("Tautkan"))
                                    .clicked()
                                {
                                    add_link = true;
                                }
                            });
                        });
                    });
                    ui.add_space(theme::SP_5);
                });
            });

        if let Some((client, reference)) = &remove_link
            && let Some(id) = self.active_id.clone()
        {
            match self.core.unlink_conversation(&id, client, reference) {
                Ok(true) => {
                    self.set_notice("Tautan percakapan dihapus.");
                    self.refresh();
                }
                Ok(false) => self.set_notice("Tautan tidak ditemukan."),
                Err(e) => self.set_error(e),
            }
        }
        if add_link && let Some(id) = self.active_id.clone() {
            match self.core.link_conversation(
                &id,
                self.link_client.trim(),
                self.link_reference.trim(),
            ) {
                Ok((_, true)) => {
                    self.link_reference.clear();
                    self.set_notice("Tautan percakapan ditambahkan.");
                    self.refresh();
                }
                Ok((_, false)) => self.set_notice("Tautan sudah ada."),
                Err(e) => self.set_error(e),
            }
        }
        if let Some(id) = delete_memory {
            match self.core.delete_memory_item(&id) {
                Ok(true) => {
                    self.set_notice("Memori dihapus.");
                    self.refresh();
                }
                Ok(false) => self.set_notice("Memori tidak ditemukan."),
                Err(e) => self.set_error(e),
            }
        }
        if save_memory {
            let scope = if self.memory_conversation_scope {
                MemoryScope::Conversation
            } else {
                MemoryScope::Global
            };
            let conversation_id = if scope == MemoryScope::Conversation {
                self.active_id.clone()
            } else {
                None
            };
            match self.core.update_memory(
                scope,
                conversation_id.as_deref(),
                self.memory_key.trim(),
                self.memory_content.trim(),
                &serde_json::json!({}),
            ) {
                Ok(_) => {
                    self.memory_key.clear();
                    self.memory_content.clear();
                    self.set_notice("Memori disimpan.");
                    self.refresh();
                }
                Err(e) => self.set_error(e),
            }
        }
    }
}

fn memory_row(ui: &mut Ui, key: &str, content: &str) -> bool {
    let mut delete = false;
    ui.horizontal(|ui| {
        let action_slot = 84.0;
        let text_width = (ui.available_width() - action_slot - theme::SP_2).max(120.0);
        ui.allocate_ui_with_layout(vec2(text_width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(text_width);
            ui.add(
                Label::new(
                    RichText::new(key)
                        .size(theme::BODY_SIZE)
                        .strong()
                        .color(theme::TEXT),
                )
                .truncate()
                .selectable(true),
            )
            .on_hover_text(key);
            let snippet = truncate_chars(content, 180);
            ui.add(
                Label::new(
                    RichText::new(snippet)
                        .size(theme::SMALL_SIZE)
                        .color(theme::MUTED),
                )
                .truncate()
                .selectable(false),
            )
            .on_hover_text(content);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(widgets::danger_button("Hapus")).clicked() {
                delete = true;
            }
        });
    });
    delete
}
