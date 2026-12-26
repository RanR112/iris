//! Painter-drawn 16 px icons so the UI never depends on font glyph coverage.

use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::theme;

pub const ICON_SIZE: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Chat,
    Tools,
    Memory,
    Search,
    Settings,
    Plus,
    Share,
    Send,
    Status,
    Close,
    ChevronDown,
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32, stroke_width: f32) {
    let stroke = Stroke::new(stroke_width, color);
    let scale = rect.width() / 16.0;
    let point = |x: f32, y: f32| -> Pos2 {
        pos2(
            rect.left() + x * scale,
            rect.top() + y * rect.height() / 16.0,
        )
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([point(a.0, a.1), point(b.0, b.1)], stroke);
    };

    match icon {
        Icon::Chat => {
            let bubble = Rect::from_min_max(point(2.0, 3.0), point(14.0, 11.5));
            painter.rect_stroke(bubble, CornerRadius::same(4), stroke, StrokeKind::Inside);
            line((5.0, 11.5), (5.0, 14.0));
            line((5.0, 14.0), (8.0, 11.5));
            line((5.0, 6.5), (11.0, 6.5));
            line((5.0, 8.8), (9.0, 8.8));
        }
        Icon::Tools => {
            painter.circle_stroke(point(11.0, 5.0), 2.5 * scale, stroke);
            line((9.2, 6.8), (3.0, 13.0));
        }
        Icon::Memory => {
            let body = Rect::from_min_max(point(4.0, 4.0), point(12.0, 12.0));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let inner = Rect::from_min_max(point(6.5, 6.5), point(9.5, 9.5));
            painter.rect_stroke(inner, CornerRadius::same(1), stroke, StrokeKind::Inside);
            line((6.0, 2.0), (6.0, 4.0));
            line((10.0, 2.0), (10.0, 4.0));
            line((6.0, 12.0), (6.0, 14.0));
            line((10.0, 12.0), (10.0, 14.0));
            line((2.0, 6.0), (4.0, 6.0));
            line((2.0, 10.0), (4.0, 10.0));
            line((12.0, 6.0), (14.0, 6.0));
            line((12.0, 10.0), (14.0, 10.0));
        }
        Icon::Search => {
            painter.circle_stroke(point(7.0, 7.0), 4.0 * scale, stroke);
            line((10.0, 10.0), (13.5, 13.5));
        }
        Icon::Settings => {
            let center = point(8.0, 8.0);
            painter.circle_stroke(center, 2.4 * scale, stroke);
            for tick in 0..8 {
                let angle = tick as f32 * std::f32::consts::TAU / 8.0;
                let direction = vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [
                        center + direction * 4.1 * scale,
                        center + direction * 6.0 * scale,
                    ],
                    stroke,
                );
            }
        }
        Icon::Plus => {
            line((8.0, 3.0), (8.0, 13.0));
            line((3.0, 8.0), (13.0, 8.0));
        }
        Icon::Share => {
            painter.circle_filled(point(4.0, 8.0), 1.6 * scale, color);
            painter.circle_filled(point(12.0, 4.0), 1.6 * scale, color);
            painter.circle_filled(point(12.0, 12.0), 1.6 * scale, color);
            line((5.5, 7.3), (10.5, 4.8));
            line((5.5, 8.7), (10.5, 11.2));
        }
        Icon::Send => {
            line((2.0, 8.0), (14.0, 2.0));
            line((14.0, 2.0), (10.0, 14.0));
            line((10.0, 14.0), (7.5, 9.5));
            line((7.5, 9.5), (2.0, 8.0));
            line((7.5, 9.5), (14.0, 2.0));
        }
        Icon::Status => {
            painter.circle_filled(point(8.0, 8.0), 2.8 * scale, color);
        }
        Icon::Close => {
            line((4.0, 4.0), (12.0, 12.0));
            line((12.0, 4.0), (4.0, 12.0));
        }
        Icon::ChevronDown => {
            line((4.0, 6.0), (8.0, 10.0));
            line((8.0, 10.0), (12.0, 6.0));
        }
    }
}

/// Allocates a 16x16 slot and paints a non-interactive icon.
pub fn icon(ui: &mut Ui, icon: Icon, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ICON_SIZE, ICON_SIZE), Sense::hover());
    paint(ui.painter(), rect, icon, color, 1.5);
    response
}

/// 28x28 icon button. Always carries its required hover tooltip.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    if active || hovered || pressed {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(theme::RADIUS_CONTROL),
            theme::SURFACE_ALT,
        );
    }
    let color = if active || hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let icon_rect = Rect::from_center_size(rect.center(), vec2(ICON_SIZE, ICON_SIZE));
    paint(ui.painter(), icon_rect, icon, color, 1.5);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(tooltip)
}
