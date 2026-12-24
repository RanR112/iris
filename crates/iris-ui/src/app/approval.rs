use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, Ui, vec2,
};

use crate::{theme, widgets};

use super::IrisApp;

const MODAL_OUTER_WIDTH: f32 = 560.0;
const MODAL_PADDING: f32 = 20.0;
const MODAL_CONTENT_WIDTH: f32 = MODAL_OUTER_WIDTH - MODAL_PADDING * 2.0;

impl IrisApp {
    pub(super) fn approval_modal(&mut self, ctx: &egui::Context) {
        if self.approvals.is_empty() {
            return;
        }
        let approval = self.approvals[0].clone();
        let pending_count = self.approvals.len();
        let risk = self
            .tools
            .iter()
            .find(|info| info.descriptor.name == approval.tool_name)
            .map(|info| info.descriptor.risk.as_str().to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let mut decision: Option<bool> = None;

        egui::Modal::new(egui::Id::unique("approval_modal"))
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

                ui.horizontal(|ui| {
                    warning_badge(ui);
                    ui.add_space(theme::SP_2);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Persetujuan Diperlukan")
                                .font(theme::heading_font())
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("Tool berikut ingin dijalankan:")
                                .size(theme::SMALL_SIZE)
                                .color(theme::MUTED),
                        );
                    });
                });

                ui.add_space(theme::SP_3);
                ui.label(
                    RichText::new(&approval.tool_name)
                        .monospace()
                        .strong()
                        .size(16.0)
                        .color(theme::TEXT),
                );
                ui.add_space(theme::SP_2);
                ui.horizontal_wrapped(|ui| {
                    widgets::chip(
                        ui,
                        format!("Risiko {}", risk_label(&risk)),
                        risk_color(&risk),
                    );
                    widgets::chip(ui, format!("Kategori: {}", approval.scope), theme::ACCENT);
                });
                ui.add_space(theme::SP_1);
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "Percakapan: {}",
                            approval
                                .conversation_id
                                .clone()
                                .unwrap_or_else(|| "-".to_string())
                        ))
                        .size(theme::SMALL_SIZE)
                        .color(theme::MUTED),
                    )
                    .wrap(),
                );

                ui.add_space(theme::SP_3);
                let max_args_height = 320.0_f32.min(ctx.content_rect().height() * 0.45);
                Frame::new()
                    .fill(theme::INPUT_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("approval_arguments")
                            .max_height(max_args_height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let arguments = serde_json::to_string_pretty(&approval.arguments)
                                    .unwrap_or_else(|_| approval.arguments.to_string());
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
                            });
                    });

                ui.add_space(theme::SP_2);
                ui.add(
                    Label::new(
                        RichText::new("Periksa command dan target file sebelum menyetujui.")
                            .size(theme::SMALL_SIZE)
                            .color(theme::MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SP_3);

                let busy = self.tool_busy.is_some();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, widgets::danger_button("Tolak"))
                        .clicked()
                    {
                        decision = Some(false);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!busy, widgets::primary_button("Setujui & Jalankan"))
                            .clicked()
                        {
                            decision = Some(true);
                        }
                        if busy {
                            ui.spinner();
                            ui.label(
                                RichText::new("Memproses...")
                                    .size(theme::SMALL_SIZE)
                                    .color(theme::MUTED),
                            );
                        }
                    });
                });
                if pending_count > 1 {
                    ui.add_space(theme::SP_2);
                    ui.label(
                        RichText::new(format!("+{} permintaan lain menunggu", pending_count - 1))
                            .size(theme::SMALL_SIZE)
                            .color(theme::MUTED),
                    );
                }
            });

        if let Some(approve) = decision {
            self.decide_approval(&approval.id, approve);
        }
    }
}

fn warning_badge(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
    let center = rect.center();
    ui.painter()
        .circle_filled(center, 16.0, theme::tint(theme::WARNING, 40));
    ui.painter()
        .circle_stroke(center, 16.0, Stroke::new(1.0, theme::WARNING));
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        "!",
        FontId::new(theme::HEADING_SIZE, theme::semibold_family()),
        theme::WARNING,
    );
}

fn risk_label(risk: &str) -> &'static str {
    match risk {
        "high" => "tinggi",
        "medium" => "sedang",
        "low" => "rendah",
        _ => "tidak diketahui",
    }
}

fn risk_color(risk: &str) -> Color32 {
    match risk {
        "high" => theme::DANGER,
        "medium" => theme::WARNING,
        "low" => theme::SUCCESS,
        _ => theme::MUTED,
    }
}
