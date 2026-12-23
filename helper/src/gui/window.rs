//! Window frame drawn by the app: the header drags the window and carries the
//! minimize / maximize / close buttons, the edges resize it.

use super::theme;
use crate::state::Lang;
use eframe::egui::{
    pos2, vec2, CornerRadius, CursorIcon, PointerButton, Rect, ResizeDirection, Sense, Stroke,
    StrokeKind, Ui, ViewportCommand, WidgetInfo, WidgetType,
};

const HEADER_HEIGHT: f32 = 60.0;
const STEP: f32 = 36.0;
/// Space the three buttons take at the right end of the header.
pub const BUTTONS_WIDTH: f32 = STEP * 3.0 - 4.0;
const EDGE: f32 = 5.0;
const CORNER: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Minimize,
    Maximize,
    Close,
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Call before the other header widgets, so that those stay on top of the drag area.
pub fn title_bar(ui: &mut Ui, lang: Lang) {
    let full = ui.max_rect();
    let maximized = is_maximized(ui);
    let bar = Rect::from_min_size(full.min, vec2(full.width(), HEADER_HEIGHT));
    let drag = ui.interact(bar, ui.id().with("title_bar"), Sense::click_and_drag());
    if drag.double_clicked_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let last = full.right() - 24.0 - 16.0;
    for (index, action) in [Action::Minimize, Action::Maximize, Action::Close].into_iter().enumerate() {
        let center = pos2(last - STEP * (2 - index) as f32, full.top() + HEADER_HEIGHT / 2.0);
        // The click area fills the header; Close also reaches the window corner.
        let mut hit = Rect::from_center_size(center, vec2(STEP, HEADER_HEIGHT));
        if action == Action::Close {
            hit.max.x = full.right();
        }
        let label = match action {
            Action::Minimize => lang.tr("Minimize", "Thu nhỏ"),
            Action::Maximize if maximized => lang.tr("Restore", "Khôi phục"),
            Action::Maximize => lang.tr("Maximize", "Phóng to"),
            Action::Close => lang.tr("Close", "Đóng"),
        };
        let response = ui.interact(hit, ui.id().with(("window_button", index)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));

        let painter = ui.painter();
        let face = Rect::from_center_size(center, vec2(32.0, 32.0));
        let radius = CornerRadius::same(10);
        let hot = response.hovered() || response.has_focus();
        let ink = match (action, hot) {
            (Action::Close, true) => {
                let fill = if response.is_pointer_button_down_on() { theme::ACCENT_DEEP } else { theme::ACCENT_INK };
                painter.rect_filled(face, radius, fill);
                theme::WHITE
            }
            (_, true) => {
                let fill = if response.is_pointer_button_down_on() { theme::LINE_DASH } else { theme::CHECKER };
                painter.rect_filled(face, radius, fill);
                theme::INK
            }
            _ => theme::INK,
        };
        if response.has_focus() {
            painter.rect_stroke(face, radius, Stroke::new(2.0, theme::INK), StrokeKind::Outside);
        }
        let stroke = Stroke::new(2.0, ink);
        let c = center;
        match action {
            Action::Minimize => {
                painter.line_segment([pos2(c.x - 5.5, c.y), pos2(c.x + 5.5, c.y)], stroke);
            }
            Action::Maximize if maximized => {
                let front = Rect::from_min_size(c + vec2(-5.5, -2.5), vec2(8.0, 8.0));
                painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Middle);
                painter.line(
                    vec![c + vec2(-2.0, -5.5), c + vec2(5.5, -5.5), c + vec2(5.5, 2.0)],
                    stroke,
                );
            }
            Action::Maximize => {
                let square = Rect::from_center_size(c, vec2(10.0, 10.0));
                painter.rect_stroke(square, CornerRadius::same(2), stroke, StrokeKind::Middle);
            }
            Action::Close => {
                painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], stroke);
                painter.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], stroke);
            }
        }
        if response.clicked() {
            ui.ctx().send_viewport_cmd(match action {
                Action::Minimize => ViewportCommand::Minimized(true),
                Action::Maximize => ViewportCommand::Maximized(!maximized),
                Action::Close => ViewportCommand::Close,
            });
        }
    }
}

/// Call last, so that the edges win over whatever lies under them.
pub fn resize_edges(ui: &mut Ui) {
    if is_maximized(ui) {
        return;
    }
    let r = ui.max_rect();
    ui.painter().rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, theme::LINE_DASH), StrokeKind::Inside);
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let area = |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    use CursorIcon as C;
    use ResizeDirection as D;
    // Corners come after the sides they overlap.
    let zones = [
        (area(l, t, rt, t + EDGE), D::North, C::ResizeVertical),
        (area(l, b - EDGE, rt, b), D::South, C::ResizeVertical),
        (area(l, t, l + EDGE, b), D::West, C::ResizeHorizontal),
        (area(rt - EDGE, t, rt, b), D::East, C::ResizeHorizontal),
        (area(l, t, l + CORNER, t + EDGE), D::NorthWest, C::ResizeNwSe),
        (area(rt - CORNER, t, rt, t + EDGE), D::NorthEast, C::ResizeNeSw),
        (area(l, b - CORNER, l + CORNER, b), D::SouthWest, C::ResizeNeSw),
        (area(rt - CORNER, b - CORNER, rt, b), D::SouthEast, C::ResizeNwSe),
    ];
    for (index, (rect, direction, cursor)) in zones.into_iter().enumerate() {
        let response = ui
            .interact(rect, ui.id().with(("resize_edge", index)), Sense::drag())
            .on_hover_cursor(cursor);
        if response.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
