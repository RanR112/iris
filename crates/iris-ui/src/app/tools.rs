use egui::{Align, Color32, Label, Layout, RichText, ScrollArea, vec2};

use crate::{theme, widgets};

use super::IrisApp;

impl IrisApp {
    pub(super) fn tools_view(&mut self, ui: &mut egui::Ui) {
        let tools = self.tools.clone();
        let executions = self.tool_executions.clone();
        let mut request = false;

        ScrollArea::vertical()
            .id_salt("tools_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::centered_column(ui, 880.0, |ui| {
                    ui.add_space(theme::SP_5);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Jalankan tool lokal melalui registry dan permission manager yang sama dengan MCP.",
                            )
                            .size(theme::BODY_SIZE)
                            .color(theme::MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(theme::SP_4);

                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_title(ui, "Uji tool lokal");
                        ui.add_space(theme::SP_1);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Tool").size(theme::SMALL_SIZE).color(theme::MUTED));
                            egui::ComboBox::from_id_salt("tool_select")
                                .selected_text(self.selected_tool.clone())
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for info in &tools {
                                        ui.selectable_value(
                                            &mut self.selected_tool,
                                            info.descriptor.name.clone(),
                                            info.descriptor.name.clone(),
                                        );
                                    }
                                });
                        });
                        if let Some(info) = tools
                            .iter()
                            .find(|tool| tool.descriptor.name == self.selected_tool)
                        {
                            ui.add_space(theme::SP_1);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Kategori: {}",
                                        info.descriptor.category.policy_key()
                                    ))
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                                );
                                widgets::chip(
                                    ui,
                                    format!("Risiko {}", risk_label(info.descriptor.risk.as_str())),
                                    risk_color(info.descriptor.risk.as_str()),
                                );
                                widgets::chip(
                                    ui,
                                    decision_label(&info.decision),
                                    status_color(&info.decision),
                                );
                            });
                        }
                        ui.add_space(theme::SP_2);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.tool_args)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace)
                                .hint_text("Argumen JSON, mis. { \"path\": \"README.md\" }"),
                        );
                        ui.add_space(theme::SP_2);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    self.tool_busy.is_none(),
                                    widgets::primary_button("Minta Eksekusi"),
                                )
                                .clicked()
                            {
                                request = true;
                            }
                            if let Some(busy) = &self.tool_busy {
                                ui.spinner();
                                ui.label(
                                    RichText::new(busy).size(theme::SMALL_SIZE).color(theme::MUTED),
                                );
                            }
                        });
                    });

                    ui.add_space(theme::SP_5);
                    widgets::section_title(ui, "Tools terdaftar");
                    ui.add_space(theme::SP_1);
                    if tools.is_empty() {
                        widgets::card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            widgets::empty_state(
                                ui,
                                "Belum ada tool terdaftar",
                                "Registry tool lokal masih kosong.",
                            );
                        });
                    } else {
                        widgets::card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for (index, info) in tools.iter().enumerate() {
                                if index > 0 {
                                    ui.add_space(theme::SP_3);
                                    ui.separator();
                                    ui.add_space(theme::SP_3);
                                }
                                ui.horizontal(|ui| {
                                    let chip_slot = 250.0;
                                    let content_width =
                                        (ui.available_width() - chip_slot - theme::SP_2).max(160.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(content_width, 0.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(content_width);
                                            ui.label(
                                                RichText::new(&info.descriptor.name)
                                                    .monospace()
                                                    .strong()
                                                    .color(theme::TEXT),
                                            );
                                            ui.add(
                                                Label::new(
                                                    RichText::new(format!(
                                                        "{} · {}",
                                                        info.descriptor.category.policy_key(),
                                                        info.descriptor.description
                                                    ))
                                                    .size(theme::SMALL_SIZE)
                                                    .color(theme::MUTED),
                                                )
                                                .wrap(),
                                            );
                                        },
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                        widgets::chip(
                                            ui,
                                            decision_label(&info.decision),
                                            status_color(&info.decision),
                                        );
                                        widgets::chip(
                                            ui,
                                            format!(
                                                "Risiko {}",
                                                risk_label(info.descriptor.risk.as_str())
                                            ),
                                            risk_color(info.descriptor.risk.as_str()),
                                        );
                                    });
                                });
                            }
                        });
                    }

                    ui.add_space(theme::SP_5);
                    widgets::section_title(ui, "Riwayat eksekusi");
                    ui.add_space(theme::SP_1);
                    if executions.is_empty() {
                        widgets::card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            widgets::empty_state(
                                ui,
                                "Belum ada eksekusi tool",
                                "Jalankan tool lewat form di atas untuk melihat riwayat pada percakapan ini.",
                            );
                        });
                    } else {
                        widgets::card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for (index, exec) in executions.iter().enumerate() {
                                if index > 0 {
                                    ui.add_space(theme::SP_2);
                                    ui.separator();
                                    ui.add_space(theme::SP_2);
                                }
                                let status = exec.status.as_str();
                                egui::CollapsingHeader::new(
                                    RichText::new(format!(
                                        "{} · {}",
                                        exec.tool_name,
                                        execution_status_label(status)
                                    ))
                                    .size(theme::BODY_SIZE)
                                    .color(theme::TEXT),
                                )
                                .id_salt(("tool_execution", exec.id.as_str()))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        widgets::chip(
                                            ui,
                                            execution_status_label(status),
                                            status_color(status),
                                        );
                                    });
                                    ui.add_space(theme::SP_2);
                                    ui.label(
                                        RichText::new("Argumen")
                                            .size(theme::SMALL_SIZE)
                                            .strong()
                                            .color(theme::MUTED),
                                    );
                                    let arguments = serde_json::to_string_pretty(&exec.arguments)
                                        .unwrap_or_else(|_| exec.arguments.to_string());
                                    ui.add(
                                        Label::new(
                                            RichText::new(arguments)
                                                .monospace()
                                                .size(theme::MONO_SIZE)
                                                .color(theme::TEXT),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                    ui.add_space(theme::SP_2);
                                    ui.label(
                                        RichText::new("Hasil")
                                            .size(theme::SMALL_SIZE)
                                            .strong()
                                            .color(theme::MUTED),
                                    );
                                    if let Some(result) = &exec.result {
                                        let result_text = serde_json::to_string_pretty(result)
                                            .unwrap_or_else(|_| result.to_string());
                                        ui.add(
                                            Label::new(
                                                RichText::new(result_text)
                                                    .monospace()
                                                    .size(theme::MONO_SIZE)
                                                    .color(theme::TEXT),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new("Belum ada hasil.")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                    }
                                });
                            }
                        });
                    }
                    ui.add_space(theme::SP_5);
                });
            });

        if request {
            self.request_selected_tool();
        }
    }
}

fn status_color(status: &str) -> Color32 {
    match status {
        "ready" | "success" | "allowed" | "executed" => theme::SUCCESS,
        "pending_approval" | "needs_approval" | "running" | "processing" | "pending" => {
            theme::WARNING
        }
        "denied" | "error" | "not_installed" | "failed" => theme::DANGER,
        other if other.starts_with("needs_api_key") => theme::WARNING,
        _ => theme::MUTED,
    }
}

fn risk_color(risk: &str) -> Color32 {
    match risk {
        "high" => theme::DANGER,
        "medium" => theme::WARNING,
        _ => theme::SUCCESS,
    }
}

fn risk_label(risk: &str) -> &'static str {
    match risk {
        "high" => "tinggi",
        "medium" => "sedang",
        "low" => "rendah",
        _ => "tidak diketahui",
    }
}

fn decision_label(decision: &str) -> String {
    match decision {
        "allowed" => "Diizinkan".to_string(),
        "needs_approval" => "Butuh persetujuan".to_string(),
        "denied" => "Ditolak".to_string(),
        other => other.to_string(),
    }
}

fn execution_status_label(status: &str) -> String {
    match status {
        "pending_approval" => "Menunggu persetujuan".to_string(),
        "running" => "Berjalan".to_string(),
        "success" => "Berhasil".to_string(),
        "error" => "Error".to_string(),
        "denied" => "Ditolak".to_string(),
        other => other.to_string(),
    }
}
