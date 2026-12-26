use egui::{
    Align, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke,
};

use iris_common::{CLAUDE_ACCOUNT_SLOTS, claude_account_id, claude_panel_label};
use iris_platform::ChromeProfileSummary;

use crate::{theme, widgets};

use super::IrisApp;

const MODAL_OUTER_WIDTH: f32 = 560.0;
const MODAL_PADDING: f32 = 20.0;
const MODAL_CONTENT_WIDTH: f32 = MODAL_OUTER_WIDTH - MODAL_PADDING * 2.0;

impl IrisApp {
    pub(super) fn chrome_profile_picker_modal(&mut self, ctx: &egui::Context) {
        if !self.chrome_picker_open {
            return;
        }
        let Some(target_slot) = self
            .chrome_picker_target_slot
            .filter(|slot| CLAUDE_ACCOUNT_SLOTS.contains(slot))
        else {
            self.chrome_picker_open = false;
            return;
        };
        let target_label = claude_account_id(target_slot)
            .and_then(claude_panel_label)
            .unwrap_or("Claude");
        let profiles = self.chrome_profiles.clone();
        let bindings = self.claude_profile_bindings.clone();
        let mut error = self.chrome_picker_error.clone();
        let mut chosen: Option<ChromeProfileSummary> = None;
        let mut close = false;
        let max_list_height = (ctx.content_rect().height() * 0.45).clamp(160.0, 340.0);

        egui::Modal::new(egui::Id::unique("chrome_profile_picker_modal"))
            .backdrop_color(theme::BACKDROP)
            .frame(
                Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
                    .inner_margin(Margin::same(MODAL_PADDING as i8))
                    .shadow(theme::modal_shadow()),
            )
            .show(ctx, |ui| {
                ui.set_width(MODAL_CONTENT_WIDTH);
                ui.label(
                    RichText::new(format!("Add Account · {target_label}"))
                        .font(theme::heading_font())
                        .color(theme::TEXT),
                );
                ui.add_space(theme::SP_1);
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "Choose the Chrome profile to use for {target_label}. Only Chrome Local State metadata is read; cookies are never accessed and the browser is not automated."
                        ))
                        .size(theme::SMALL_SIZE)
                        .color(theme::MUTED),
                    )
                    .wrap(),
                );

                if let Some(message) = &error {
                    ui.add_space(theme::SP_2);
                    Frame::new()
                        .fill(theme::DANGER_SOFT)
                        .stroke(Stroke::new(1.0, theme::DANGER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(message)
                                        .size(theme::SMALL_SIZE)
                                        .color(theme::DANGER),
                                )
                                .wrap(),
                            );
                        });
                }

                ui.add_space(theme::SP_2);
                Frame::new()
                    .fill(theme::INPUT_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if profiles.is_empty() {
                            ui.add_space(theme::SP_2);
                            ui.label(
                                RichText::new(if error.is_some() {
                                    "No Chrome profiles are available."
                                } else {
                                    "No Chrome profiles found in Chrome Local State."
                                })
                                .size(theme::SMALL_SIZE)
                                .color(theme::MUTED),
                            );
                            ui.add_space(theme::SP_2);
                        } else {
                            ScrollArea::vertical()
                                .id_salt("chrome_profile_picker_list")
                                .max_height(max_list_height)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for (index, profile) in profiles.iter().enumerate() {
                                        let used_by = bindings
                                            .iter()
                                            .find(|b| b.profile_key == profile.profile_key);
                                        ui.add_space(theme::SP_1);
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(&profile.name)
                                                        .strong()
                                                        .color(theme::TEXT),
                                                );
                                                if let Some(hint) = &profile.account_hint {
                                                    ui.label(
                                                        RichText::new(hint)
                                                            .size(theme::SMALL_SIZE)
                                                            .color(theme::MUTED),
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Profile key: {}",
                                                        profile.profile_key
                                                    ))
                                                    .size(theme::SMALL_SIZE)
                                                    .monospace()
                                                    .color(theme::MUTED),
                                                );
                                            });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(widgets::secondary_button(format!(
                                                            "Select for {target_label}"
                                                        )))
                                                        .clicked()
                                                    {
                                                        if let Some(existing) = used_by {
                                                            let existing_label =
                                                                claude_account_id(existing.slot)
                                                                    .and_then(claude_panel_label)
                                                                    .unwrap_or("Claude");
                                                            error = Some(format!(
                                                                "Chrome profile '{}' is already used by {existing_label}. Remove it from {existing_label} first before assigning it to {target_label}.",
                                                                existing.profile_name
                                                            ));
                                                        } else {
                                                            chosen = Some(profile.clone());
                                                        }
                                                    }
                                                    if let Some(existing) = used_by {
                                                        let existing_label =
                                                            claude_account_id(existing.slot)
                                                                .and_then(claude_panel_label)
                                                                .unwrap_or("Claude");
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "Used by {existing_label}"
                                                            ))
                                                            .size(theme::SMALL_SIZE)
                                                            .color(theme::WARNING),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(theme::SP_1);
                                        if index + 1 < profiles.len() {
                                            ui.separator();
                                        }
                                    }
                                });
                        }
                    });

                ui.add_space(theme::SP_3);
                ui.horizontal(|ui| {
                    if ui.add(widgets::secondary_button("Cancel")).clicked() {
                        close = true;
                    }
                });
            });

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }

        if let Some(profile) = chosen {
            match self.core.confirm_claude_chrome_profile(
                target_slot,
                &profile.profile_key,
                &profile.name,
            ) {
                Ok(binding) => {
                    self.chrome_picker_open = false;
                    self.chrome_picker_target_slot = None;
                    self.chrome_picker_error = None;
                    self.set_notice(format!(
                        "{} is now linked to Chrome profile '{}'.",
                        target_label, binding.profile_name
                    ));
                    if let Ok(bindings) = self.core.claude_chrome_profiles() {
                        self.claude_profile_bindings = bindings;
                    }
                }
                Err(err) => {
                    self.chrome_picker_error = Some(err.to_string());
                }
            }
            return;
        }
        if close {
            self.chrome_picker_open = false;
            self.chrome_picker_target_slot = None;
            self.chrome_picker_error = None;
            return;
        }
        self.chrome_picker_error = error;
    }
}
