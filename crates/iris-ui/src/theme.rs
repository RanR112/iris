//! Iris design system for the native egui desktop UI.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke,
    TextStyle, Visuals,
};

// ---------------------------------------------------------------------------
// Color tokens (Iris Bloom)
// ---------------------------------------------------------------------------

pub const SIDEBAR_BG: Color32 = Color32::from_rgb(11, 10, 20);
pub const BG: Color32 = Color32::from_rgb(16, 15, 28);
pub const SURFACE: Color32 = Color32::from_rgb(23, 21, 39);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(32, 29, 54);
pub const INPUT_BG: Color32 = Color32::from_rgb(13, 12, 24);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(37, 34, 56);
pub const BORDER: Color32 = Color32::from_rgb(53, 49, 79);
pub const TEXT: Color32 = Color32::from_rgb(236, 234, 248);
pub const MUTED: Color32 = Color32::from_rgb(163, 160, 191);
pub const FAINT: Color32 = Color32::from_rgb(138, 135, 168);
pub const ACCENT: Color32 = Color32::from_rgb(169, 150, 255);
pub const ACCENT_FILL: Color32 = Color32::from_rgb(106, 75, 232);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(36, 30, 74);
pub const GOLD: Color32 = Color32::from_rgb(240, 204, 106);
pub const ORCHID: Color32 = Color32::from_rgb(208, 149, 240);
pub const INFO: Color32 = Color32::from_rgb(90, 162, 245);
pub const SUCCESS: Color32 = Color32::from_rgb(76, 195, 138);
pub const WARNING: Color32 = Color32::from_rgb(242, 157, 75);
pub const DANGER: Color32 = Color32::from_rgb(240, 106, 106);
pub const USER_BUBBLE: Color32 = Color32::from_rgb(36, 30, 74);

/// Text color on top of `ACCENT_FILL` (contrast 5.55:1).
pub const ON_ACCENT: Color32 = Color32::from_rgb(255, 255, 255);
/// Dim green fill for positive/approval surfaces.
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(26, 56, 46);
/// Dim red fill for error banners and destructive surfaces.
pub const DANGER_SOFT: Color32 = Color32::from_rgb(54, 29, 38);
/// Modal backdrop scrim.
pub const BACKDROP: Color32 = Color32::from_black_alpha(160);

/// Shadow reserved for modals and popups.
pub fn modal_shadow() -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(150),
    }
}

// ---------------------------------------------------------------------------
// Typography
// ---------------------------------------------------------------------------

pub const DISPLAY_SIZE: f32 = 28.0;
pub const HEADING_SIZE: f32 = 18.0;
pub const BODY_SIZE: f32 = 14.5;
pub const BUTTON_SIZE: f32 = 13.5;
pub const SMALL_SIZE: f32 = 12.0;
pub const MONO_SIZE: f32 = 13.0;

const PROPORTIONAL_FONT_FILE: &str = r"C:\Windows\Fonts\segoeui.ttf";
const SEMIBOLD_FONT_FILE: &str = r"C:\Windows\Fonts\seguisb.ttf";
const SEMIBOLD_FAMILY_NAME: &str = "semibold";

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD_FAMILY_NAME.into())
}

pub fn heading_font() -> FontId {
    FontId::new(HEADING_SIZE, semibold_family())
}

pub fn display_font() -> FontId {
    FontId::new(DISPLAY_SIZE, semibold_family())
}

// ---------------------------------------------------------------------------
// Spacing and radii
// ---------------------------------------------------------------------------

pub const SP_1: f32 = 4.0;
pub const SP_2: f32 = 8.0;
pub const SP_3: f32 = 12.0;
pub const SP_4: f32 = 16.0;
pub const SP_5: f32 = 24.0;
pub const SP_6: f32 = 32.0;

pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_COMPOSER: u8 = 16;
pub const RADIUS_CHIP: u8 = u8::MAX;

/// Returns `color` with the requested alpha (0-255), keeping its RGB tint.
pub fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

// ---------------------------------------------------------------------------
// Style and fonts
// ---------------------------------------------------------------------------

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let proportional_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut semibold_chain: Vec<String> = Vec::new();

    if let Ok(bytes) = std::fs::read(PROPORTIONAL_FONT_FILE) {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "segoe_ui".to_owned());
        }
        semibold_chain.push("segoe_ui".to_owned());
    }

    if let Ok(bytes) = std::fs::read(SEMIBOLD_FONT_FILE) {
        fonts.font_data.insert(
            "segoe_ui_semibold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        semibold_chain.insert(0, "segoe_ui_semibold".to_owned());
    }

    if semibold_chain.is_empty() {
        semibold_chain = proportional_fallback;
    } else {
        for name in proportional_fallback {
            if !semibold_chain.contains(&name) {
                semibold_chain.push(name);
            }
        }
    }
    fonts.families.insert(semibold_family(), semibold_chain);

    ctx.set_fonts(fonts);
}

pub fn configure(ctx: &egui::Context) {
    configure_fonts(ctx);

    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(MUTED);
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CONTROL);
    visuals.window_shadow = modal_shadow();
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    visuals.extreme_bg_color = INPUT_BG;
    visuals.text_edit_bg_color = Some(INPUT_BG);
    visuals.faint_bg_color = SURFACE_ALT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = DANGER;
    visuals.hyperlink_color = INFO;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = SURFACE_ALT;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.open.bg_fill = SURFACE_ALT;
    visuals.widgets.open.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(SP_2, SP_2);
        style.spacing.button_padding = egui::vec2(SP_3, 7.0);
        style.spacing.interact_size.y = 32.0;
        style.text_styles.insert(TextStyle::Heading, heading_font());
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(BODY_SIZE, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(BUTTON_SIZE, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(SMALL_SIZE, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(MONO_SIZE, FontFamily::Monospace),
        );
    });
}
