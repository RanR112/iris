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
        let mut open_chrome_picker = false;
        let mut remove_profile_slot: Option<u8> = None;
        let claude_bindings = self.claude_profile_bindings.clone();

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
                        if ui.add(widgets::primary_button("Save & Apply")).clicked() {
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
                                        "Permission/workspace changes apply to chat, MCP, and agents at once.",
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
                                            "One folder per line. Filesystem, terminal, and git tools may only access folders under these roots. Path traversal is rejected.",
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

                            settings_section(ui, "Permissions", |ui| {
                                ui.label(RichText::new("Permission Policy").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "allow = run immediately, ask = needs approval in desktop, deny = always denied.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                permission_row(
                                    ui,
                                    "Read filesystem",
                                    &mut settings.permissions.filesystem_read,
                                );
                                permission_row(
                                    ui,
                                    "Write / delete filesystem",
                                    &mut settings.permissions.filesystem_write,
                                );
                                permission_row(ui, "Terminal (PowerShell)", &mut settings.permissions.terminal);
                                permission_row(
                                    ui,
                                    "Git read (status/diff)",
                                    &mut settings.permissions.git_read,
                                );
                                permission_row(
                                    ui,
                                    "Git write (commit)",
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

                            settings_section(ui, "Automation", |ui| {
                                ui.label(RichText::new("Browser & Desktop Automation").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Browser uses a separate managed profile (CDP port) and never touches the user's browser profile/cookies. Desktop uses Windows UI Automation.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Browser executable (empty = auto)")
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
                                            "Allowed domains (one per line; exact host, *.domain, or * for all http/https)",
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
                                            "Allowed desktop apps (one executable per line, e.g. notepad.exe; * for all)",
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
                                ui.label(RichText::new("Context & Summary").strong());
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
                                        RichText::new("Default provider")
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
                                            "OpenAI-compatible base URL (official API path)",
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
                                            "Iris does not extract web cookies/sessions. Free providers are only used via supported official paths (MCP, CLI agents, or official APIs).",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                            });

                            settings_section(ui, "Credentials", |ui| {
                                ui.label(RichText::new("Provider Credentials & Status").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "API keys are stored in Windows Credential Manager (service 'Iris') and never written to config.toml or SQLite. Env vars still take priority when set.",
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
                                            "Usage: {} requests · {} prompt + {} completion = {} tokens",
                                            report.usage.requests,
                                            report.usage.prompt_tokens,
                                            report.usage.completion_tokens,
                                            report.usage.total_tokens
                                        )
                                    } else {
                                        "Usage: no token data yet".to_string()
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "Capabilities: {capabilities} · {usage}"
                                        ))
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    );
                                    if let Some(env) = &report.env_var {
                                        let env_state = if report.env_configured {
                                            "detected"
                                        } else {
                                            "not set"
                                        };
                                        let cred_state = if report.credential_stored {
                                            "stored"
                                        } else {
                                            "none"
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
                                                    .hint_text("Paste API key...")
                                                    .desired_width(250.0),
                                            );
                                            if ui
                                                .add_enabled(
                                                    !input.trim().is_empty(),
                                                    widgets::secondary_button(
                                                        "Save to Credential Manager",
                                                    ),
                                                )
                                                .clicked()
                                            {
                                                *save_flag = true;
                                            }
                                            if report.credential_stored
                                                && ui
                                                    .add(widgets::danger_button("Delete"))
                                                    .clicked()
                                            {
                                                *remove_flag = true;
                                            }
                                        });
                                    }
                                }
                            });

                            settings_section(ui, "Claude in Chrome", |ui| {
                                ui.label(RichText::new("Claude 1-4 accounts (read-only panels)").strong());
                                ui.add_space(theme::SP_1);
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Link each Claude account manually to one Chrome profile. Click + Add Account and choose a profile in the picker; it becomes the next free Claude number. Iris reads only Chrome Local State metadata (never cookies, never automates the browser). Removing an account frees its Claude number without shifting the others.",
                                        )
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(theme::SP_2);
                                for slot in iris_common::CLAUDE_ACCOUNT_SLOTS {
                                    let label = iris_common::claude_account_id(slot)
                                        .and_then(iris_common::claude_panel_label)
                                        .unwrap_or("Claude");
                                    let binding = claude_bindings.iter().find(|b| b.slot == slot);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!("{label}:"))
                                                .size(theme::SMALL_SIZE)
                                                .strong(),
                                        );
                                        if let Some(binding) = binding {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    "\u{2192}", binding.profile_name
                                                ))
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::SUCCESS),
                                            );
                                            if binding.profile_name != binding.profile_key {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "[key: {}]",
                                                        binding.profile_key
                                                    ))
                                                    .size(theme::SMALL_SIZE)
                                                    .color(theme::MUTED),
                                                );
                                            }
                                            if ui
                                                .add(widgets::danger_button("Remove"))
                                                .on_hover_text(format!(
                                                    "Unlink this Chrome profile from {label} and free the slot"
                                                ))
                                                .clicked()
                                            {
                                                remove_profile_slot = Some(slot);
                                            }
                                        } else {
                                            ui.label(
                                                RichText::new("Not set")
                                                    .size(theme::SMALL_SIZE)
                                                    .color(theme::MUTED),
                                            );
                                        }
                                    });
                                }
                                ui.add_space(theme::SP_2);
                                let next_free = iris_common::CLAUDE_ACCOUNT_SLOTS
                                    .iter()
                                    .copied()
                                    .find(|slot| {
                                        !claude_bindings.iter().any(|b| b.slot == *slot)
                                    });
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            next_free.is_some(),
                                            widgets::secondary_button("+ Add Account"),
                                        )
                                        .clicked()
                                    {
                                        open_chrome_picker = true;
                                    }
                                    if let Some(slot) = next_free {
                                        let label = iris_common::claude_account_id(slot)
                                            .and_then(iris_common::claude_panel_label)
                                            .unwrap_or("Claude");
                                        ui.label(
                                            RichText::new(format!("Next available: {label}"))
                                                .size(theme::SMALL_SIZE)
                                                .color(theme::MUTED),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(
                                                "All 4 Claude slots are in use. Remove one to choose another Chrome profile.",
                                            )
                                            .size(theme::SMALL_SIZE)
                                            .color(theme::MUTED),
                                        );
                                    }
                                });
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
                                            "Bridge is a separate background process. Iris automatically starts the daemon (and remote relay if a URL is set) on launch; Windows login autostart starts the daemon.",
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
                                            "Enable or disable Iris Bridge autostart at Windows login",
                                        )
                                        .clicked()
                                    {
                                        autostart_toggle = true;
                                    }
                                    ui.label("Autostart Iris Bridge (Windows login)");
                                });
                                ui.add_space(theme::SP_2);
                                ui.separator();
                                ui.add_space(theme::SP_2);
                                ui.label(
                                    RichText::new("Remote MCP relay (Vercel, for Claude)")
                                        .size(theme::SMALL_SIZE)
                                        .strong()
                                        .color(theme::MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.bridge.relay_url)
                                        .hint_text("https://your-project.vercel.app")
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "If set, Iris automatically runs `iris-bridge relay <url>` on launch. Store the worker token with `iris-bridge relay store-token`; URL changes take effect after reopening Iris.",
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
                                    RichText::new("Data location")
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
        if open_chrome_picker {
            let next_free = iris_common::CLAUDE_ACCOUNT_SLOTS
                .iter()
                .copied()
                .find(|slot| {
                    !self
                        .claude_profile_bindings
                        .iter()
                        .any(|b| b.slot == *slot)
                });
            self.chrome_picker_target_slot = next_free;
            self.chrome_picker_error = None;
            if next_free.is_some() {
                match iris_platform::read_chrome_profiles() {
                    Ok(profiles) => {
                        self.chrome_profiles = profiles;
                        self.chrome_picker_open = true;
                    }
                    Err(error) => {
                        self.chrome_profiles.clear();
                        self.chrome_picker_error =
                            Some(format!("Could not read Chrome profiles: {error}"));
                        self.chrome_picker_open = true;
                    }
                }
            }
        }
        if let Some(slot) = remove_profile_slot {
            match self.core.remove_claude_chrome_profile(slot) {
                Ok(Some(binding)) => {
                    self.set_notice(format!(
                        "Removed Chrome profile '{}' from Claude {}. Claude {} is now available.",
                        binding.profile_name, binding.slot, binding.slot
                    ));
                    if let Ok(bindings) = self.core.claude_chrome_profiles() {
                        self.claude_profile_bindings = bindings;
                    }
                }
                Ok(None) => self.set_notice(format!("Claude {slot} is already empty.")),
                Err(error) => self.set_error(error),
            }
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
        "ready".to_string()
    } else if status == "not_installed" {
        "not installed".to_string()
    } else if let Some(env) = status.strip_prefix("needs_api_key:") {
        format!("needs API key ({env})")
    } else {
        status.to_string()
    }
}

fn auth_kind_label(kind: &str) -> &'static str {
    match kind {
        "none" => "no account",
        "cli" => "CLI login",
        "env" => "environment variable",
        "credential_manager" => "Windows Credential Manager",
        "missing" => "not set",
        _ => "unknown",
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
        PermissionAction::Allow => "Allow without approval",
        PermissionAction::Ask => "Require approval in desktop",
        PermissionAction::Deny => "Always deny",
    }
}
