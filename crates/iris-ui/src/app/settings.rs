use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Label, Layout,
    Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2,
};

use iris_common::PermissionAction;

use crate::{theme, widgets};

use super::IrisApp;

impl IrisApp {
    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut settings = self.settings.clone();
        let mut roots_text = self.roots_text.clone();
        let mut browser_domains_text = self.browser_domains_text.clone();
        let mut desktop_apps_text = self.desktop_apps_text.clone();
        let providers = self.providers.clone();
        let reports = self.provider_reports.clone();
        let mut openai_key_input = self.openai_key_input.clone();
        let mut gemini_key_input = self.gemini_key_input.clone();
        let mut save = false;
        let mut autostart_toggle = false;
        let mut save_openai_key = false;
        let mut remove_openai_key = false;
        let mut save_gemini_key = false;
        let mut remove_gemini_key = false;

        egui::Panel::bottom("settings_save_bar")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(0, theme::SP_3 as i8)),
            )
            .show(ui, |ui| {
                let outer = ui.max_rect();
                ui.painter().hline(
                    outer.x_range(),
                    outer.top(),
                    Stroke::new(1.0, theme::BORDER_SUBTLE),
                );
                widgets::centered_column(ui, 880.0, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(widgets::primary_button("Simpan & Terapkan"))
                            .clicked()
                        {
                            save = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin::same(0)))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        widgets::centered_column(ui, 880.0, |ui| {
                            ui.add_space(theme::SP_5);
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Perubahan permission/workspace berlaku untuk chat, MCP, dan agent sekaligus.",
                                    )
                                    .size(theme::BODY_SIZE)
                                    .color(theme::MUTED),
                                )
                                .wrap(),
                            );
                            ui.add_space(theme::SP_4);

                            settings_section(ui, "Workspace", |ui| {
                                ui.label(RichText::new("Workspace Allowlist").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Satu folder per baris. Tool filesystem, terminal, dan git hanya boleh mengakses folder di bawah root ini. Path traversal ditolak.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                ui.add(
                                    egui::TextEdit::multiline(&mut roots_text)
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace),
                                );
                            });

                            settings_section(ui, "Izin", |ui| {
                                ui.label(RichText::new("Permission Policy").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "allow = langsung jalan, ask = butuh persetujuan di desktop, deny = selalu ditolak.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                permission_row(
                                    ui,
                                    "Baca filesystem",
                                    &mut settings.permissions.filesystem_read,
                                );
                                permission_row(
                                    ui,
                                    "Tulis / hapus filesystem",
                                    &mut settings.permissions.filesystem_write,
                                );
                                permission_row(ui, "Terminal (PowerShell)", &mut settings.permissions.terminal);
                                permission_row(
                                    ui,
                                    "Git baca (status/diff)",
                                    &mut settings.permissions.git_read,
                                );
                                permission_row(
                                    ui,
                                    "Git tulis (commit)",
                                    &mut settings.permissions.git_write,
                                );
                                permission_row(
                                    ui,
                                    "Browser automation",
                                    &mut settings.permissions.browser,
                                );
                                permission_row(
                                    ui,
                                    "Desktop automation",
                                    &mut settings.permissions.desktop,
                                );
                            });

                            settings_section(ui, "Automasi", |ui| {
                                ui.label(RichText::new("Browser & Desktop Automation").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Browser memakai profil terkelola terpisah (CDP port) dan tidak pernah menyentuh profil/cookie browser pengguna. Desktop memakai Windows UI Automation.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Browser executable (kosong = auto)")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut settings.browser.executable)
                                            .desired_width(360.0)
                                            .hint_text("msedge.exe / chrome.exe"),
                                    );
                                });
                                ui.add_space(theme::SP_1);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("CDP port")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut settings.browser.cdp_port)
                                            .range(1..=65535),
                                    );
                                    ui.checkbox(&mut settings.browser.headless, "Headless");
                                    ui.label(
                                        RichText::new("Timeout (ms)")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut settings.browser.timeout_ms)
                                            .range(2000..=120000),
                                    );
                                });
                                ui.add_space(theme::SP_2);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Allowed domains (satu per baris; exact host, *.domain, atau * untuk semua http/https)",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    egui::TextEdit::multiline(&mut browser_domains_text)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace),
                                );
                                ui.add_space(theme::SP_2);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Allowed desktop apps (satu executable per baris, mis. notepad.exe; * untuk semua)",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    egui::TextEdit::multiline(&mut desktop_apps_text)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace),
                                );
                                ui.add_space(theme::SP_3);
                                ui.separator();
                                ui.add_space(theme::SP_3);
                                ui.label(RichText::new("Konteks & Ringkasan").strong());
                                ui.add_space(theme::SP_1);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Max chars")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut settings.context.max_chars)
                                            .range(4000..=200000),
                                    );
                                    ui.label(
                                        RichText::new("History limit")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut settings.context.history_limit)
                                            .range(1..=500),
                                    );
                                    ui.label(
                                        RichText::new("Memory limit")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut settings.context.memory_limit)
                                            .range(0..=50),
                                    );
                                    ui.label(
                                        RichText::new("Keep recent")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut settings.context.keep_recent_messages,
                                        )
                                        .range(1..=100),
                                    );
                                });
                            });

                            settings_section(ui, "Provider", |ui| {
                                ui.label(RichText::new("Provider & Runtime").strong());
                                ui.add_space(theme::SP_1);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Provider default")
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                    );
                                    egui::ComboBox::from_id_salt("settings_provider")
                                        .selected_text(settings.active_provider.clone())
                                        .width(280.0)
                                        .show_ui(ui, |ui| {
                                            for p in &providers {
                                                ui.selectable_value(
                                                    &mut settings.active_provider,
                                                    p.id.clone(),
                                                    format!(
                                                        "{} ({})",
                                                        p.name,
                                                        provider_status_label(&p.status)
                                                    ),
                                                );
                                            }
                                        });
                                });
                                ui.add_space(theme::SP_2);
                                ui.horizontal_wrapped(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("OpenCode command")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.opencode_command,
                                            )
                                            .desired_width(240.0),
                                        );
                                    });
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("Codex CLI command")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.codex_command,
                                            )
                                            .desired_width(240.0),
                                        );
                                    });
                                });
                                ui.add_space(theme::SP_2);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "OpenAI-compatible base URL (jalur API resmi)",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut settings.providers.openai_base_url,
                                    )
                                    .desired_width(f32::INFINITY),
                                );
                                ui.add_space(theme::SP_1);
                                ui.horizontal_wrapped(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("Model")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.openai_model,
                                            )
                                            .desired_width(220.0),
                                        );
                                    });
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("API key env var")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.openai_api_key_env,
                                            )
                                            .desired_width(220.0),
                                        );
                                    });
                                });
                                ui.add_space(theme::SP_3);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Gemini API base URL (Google AI for Developers)",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut settings.providers.gemini_base_url,
                                    )
                                    .desired_width(f32::INFINITY),
                                );
                                ui.add_space(theme::SP_1);
                                ui.horizontal_wrapped(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("Model")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.gemini_model,
                                            )
                                            .desired_width(220.0),
                                        );
                                    });
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("API key env var")
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut settings.providers.gemini_api_key_env,
                                            )
                                            .desired_width(220.0),
                                        );
                                    });
                                });
                                ui.add_space(theme::SP_2);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Iris tidak mengekstrak cookie/session web. Provider gratis hanya lewat jalur resmi yang didukung (MCP, CLI agent, atau API resmi).",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                            });

                            settings_section(ui, "Kredensial", |ui| {
                                ui.label(RichText::new("Kredensial Provider & Status").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "API key disimpan di Windows Credential Manager (service 'Iris'), tidak pernah ditulis ke config.toml atau SQLite. Env var tetap diprioritaskan bila diatur.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                for (index, report) in reports.iter().enumerate() {
                                    if index > 0 {
                                        ui.add_space(theme::SP_3);
                                        ui.separator();
                                    }
                                    ui.add_space(theme::SP_3);
                                    let ready = report.descriptor.status == "ready";
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(&report.descriptor.name).strong());
                                        widgets::chip(
                                            ui,
                                            provider_status_label(&report.descriptor.status),
                                            if ready {
                                                theme::SUCCESS
                                            } else {
                                                theme::MUTED
                                            },
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "· auth: {}",
                                                auth_kind_label(&report.auth_kind)
                                            ))
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                        );
                                    });
                                    ui.add_space(theme::SP_1);
                                    ui.add(
                                        Label::new(
                                            RichText::new(&report.descriptor.description)
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        )
                                        .wrap(),
                                    );
                                    let capabilities =
                                        report.descriptor.capabilities.join(", ");
                                    let usage = if report.usage.requests > 0 {
                                        format!(
                                            "Usage: {} request · {} prompt + {} completion = {} token",
                                            report.usage.requests,
                                            report.usage.prompt_tokens,
                                            report.usage.completion_tokens,
                                            report.usage.total_tokens
                                        )
                                    } else {
                                        "Usage: belum ada data token".to_string()
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "Kemampuan: {capabilities} · {usage}"
                                        ))
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    );
                                    if let Some(env) = &report.env_var {
                                        let env_state = if report.env_configured {
                                            "terdeteksi"
                                        } else {
                                            "belum diatur"
                                        };
                                        let cred_state = if report.credential_stored {
                                            "tersimpan"
                                        } else {
                                            "belum ada"
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "Env {env}: {env_state} · Credential Manager: {cred_state}"
                                            ))
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                        );
                                    }
                                    let is_openai = report.descriptor.id == "openai-compatible";
                                    let is_gemini = report.descriptor.id == "google-gemini";
                                    if is_openai || is_gemini {
                                        let (input, save_flag, remove_flag) = if is_openai {
                                            (
                                                &mut openai_key_input,
                                                &mut save_openai_key,
                                                &mut remove_openai_key,
                                            )
                                        } else {
                                            (
                                                &mut gemini_key_input,
                                                &mut save_gemini_key,
                                                &mut remove_gemini_key,
                                            )
                                        };
                                        ui.add_space(theme::SP_1);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(input)
                                                    .password(true)
                                                    .hint_text("Tempel API key...")
                                                    .desired_width(250.0),
                                            );
                                            if ui
                                                .add_enabled(
                                                    !input.trim().is_empty(),
                                                    widgets::secondary_button(
                                                        "Simpan ke Credential Manager",
                                                    ),
                                                )
                                                .clicked()
                                            {
                                                *save_flag = true;
                                            }
                                            if report.credential_stored
                                                && ui
                                                    .add(widgets::danger_button("Hapus"))
                                                    .clicked()
                                            {
                                                *remove_flag = true;
                                            }
                                        });
                                    }
                                }
                            });

                            settings_section(ui, "Bridge", |ui| {
                                ui.label(RichText::new("Iris Bridge").strong());
                                ui.add_space(theme::SP_1);
                                ui.label(
                                    RichText::new(format!(
                                        "Status: {} · {}",
                                        if self.bridge_online {
                                            "online"
                                        } else {
                                            "offline"
                                        },
                                        self.bridge_detail
                                    ))
                                    .size(theme::SMALL_SIZE)
                                    .color(if self.bridge_online {
                                        theme::SUCCESS
                                    } else {
                                        theme::MUTED
                                    }),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Bridge adalah proses background terpisah. Iris otomatis menjalankan daemon (dan relay remote bila URL diisi) saat dibuka; autostart login Windows menjalankan daemon.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                ui.horizontal(|ui| {
                                    if widgets::toggle_switch(ui, self.autostart)
                                        .on_hover_text(
                                            "Aktifkan atau nonaktifkan autostart Iris Bridge saat login Windows",
                                        )
                                        .clicked()
                                    {
                                        autostart_toggle = true;
                                    }
                                    ui.label("Autostart Iris Bridge (login Windows)");
                                });
                                ui.add_space(theme::SP_2);
                                ui.separator();
                                ui.add_space(theme::SP_2);
                                ui.label(
                                    RichText::new("Relay remote MCP (Vercel, untuk Claude)")
                                        .size(theme::SMALL_SIZE)
                                        .strong()
                                        .color(theme::MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.bridge.relay_url)
                                        .hint_text("https://project-anda.vercel.app")
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Bila diisi, Iris menjalankan `iris-bridge relay <url>` otomatis saat dibuka. Simpan token worker dengan `iris-bridge relay store-token`; perubahan URL berlaku setelah Iris dibuka ulang.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                ui.separator();
                                ui.add_space(theme::SP_2);
                                ui.label(
                                    RichText::new("Lokasi data")
                                        .size(theme::SMALL_SIZE)
                                        .strong()
                                        .color(theme::MUTED),
                                );
                                ui.label(
                                    RichText::new(self.core.paths().data_dir.display().to_string())
                                        .size(theme::SMALL_SIZE)
                                        .monospace()
                                        .color(theme::MUTED),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Config: {}",
                                        self.core.paths().config_path.display()
                                    ))
                                    .size(theme::SMALL_SIZE)
                                    .monospace()
                                    .color(theme::MUTED),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Database: {}",
                                        self.core.paths().db_path.display()
                                    ))
                                    .size(theme::SMALL_SIZE)
                                    .monospace()
                                    .color(theme::MUTED),
                                );
                            });
                            ui.add_space(theme::SP_5);
                        });
                    });
            });

        self.settings = settings;
        self.roots_text = roots_text;
        self.browser_domains_text = browser_domains_text;
        self.desktop_apps_text = desktop_apps_text;
        self.openai_key_input = openai_key_input.clone();
        self.gemini_key_input = gemini_key_input.clone();
        if save {
            self.save_settings();
        }
        if save_openai_key {
            self.save_credential("openai-compatible", openai_key_input.trim());
            self.openai_key_input.clear();
        }
        if remove_openai_key {
            self.remove_credential("openai-compatible");
            self.openai_key_input.clear();
        }
        if save_gemini_key {
            self.save_credential("google-gemini", gemini_key_input.trim());
            self.gemini_key_input.clear();
        }
        if remove_gemini_key {
            self.remove_credential("google-gemini");
            self.gemini_key_input.clear();
        }
        if autostart_toggle {
            self.toggle_autostart();
        }
    }
}

fn settings_section(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    widgets::section_title(ui, title);
    ui.add_space(theme::SP_1);
    widgets::card(ui, |ui| {
        ui.set_width(ui.available_width());
        add_contents(ui);
    });
    ui.add_space(theme::SP_4);
}

fn provider_status_label(status: &str) -> String {
    if status == "ready" {
        "siap".to_string()
    } else if status == "not_installed" {
        "belum terpasang".to_string()
    } else if let Some(env) = status.strip_prefix("needs_api_key:") {
        format!("butuh API key ({env})")
    } else {
        status.to_string()
    }
}

fn auth_kind_label(kind: &str) -> &'static str {
    match kind {
        "none" => "tanpa akun",
        "cli" => "login CLI",
        "env" => "environment variable",
        "credential_manager" => "Windows Credential Manager",
        "missing" => "belum diatur",
        _ => "tidak diketahui",
    }
}

fn permission_row(ui: &mut Ui, label: &str, action: &mut PermissionAction) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(theme::BODY_SIZE)
                .color(theme::TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            segmented_permission(ui, action);
        });
    });
}

fn segmented_permission(ui: &mut Ui, action: &mut PermissionAction) {
    Frame::new()
        .fill(theme::INPUT_BG)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for option in [
                    PermissionAction::Allow,
                    PermissionAction::Ask,
                    PermissionAction::Deny,
                ] {
                    let (rect, response) = ui.allocate_exact_size(vec2(56.0, 24.0), Sense::click());
                    let selected = *action == option;
                    let color = permission_color(option);
                    let hovered = response.hovered();
                    let pressed = response.is_pointer_button_down_on();
                    let fill = if selected {
                        if pressed {
                            color.gamma_multiply(0.86)
                        } else if hovered {
                            color.gamma_multiply(1.08)
                        } else {
                            color
                        }
                    } else if pressed {
                        theme::ACCENT_SOFT
                    } else if hovered {
                        theme::SURFACE_ALT
                    } else {
                        theme::INPUT_BG
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                    let text_color = if selected {
                        theme::BG
                    } else if hovered {
                        theme::TEXT
                    } else {
                        theme::MUTED
                    };
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        permission_label(option),
                        FontId::new(theme::SMALL_SIZE, FontFamily::Proportional),
                        text_color,
                    );
                    if hovered {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if response.on_hover_text(permission_hint(option)).clicked() {
                        *action = option;
                    }
                }
            });
        });
}

fn permission_color(action: PermissionAction) -> Color32 {
    match action {
        PermissionAction::Allow => theme::SUCCESS,
        PermissionAction::Ask => theme::WARNING,
        PermissionAction::Deny => theme::DANGER,
    }
}

fn permission_label(action: PermissionAction) -> &'static str {
    match action {
        PermissionAction::Allow => "allow",
        PermissionAction::Ask => "ask",
        PermissionAction::Deny => "deny",
    }
}

fn permission_hint(action: PermissionAction) -> &'static str {
    match action {
        PermissionAction::Allow => "Izinkan tanpa persetujuan",
        PermissionAction::Ask => "Minta persetujuan di desktop",
        PermissionAction::Deny => "Selalu tolak",
    }
}
