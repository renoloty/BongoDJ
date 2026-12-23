//! Visual language of the native app: paper white, ink outlines, red accent.
//! Colours, bundled Windows fonts and hand-painted widgets live here.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions,
    FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2, Shape,
};
use std::sync::Arc;

pub const PAPER: Color32 = Color32::from_rgb(0xFA, 0xF8, 0xF4);
pub const CARD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const INK: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
pub const MUTED: Color32 = Color32::from_rgb(0x5A, 0x55, 0x4E);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x4C, 0x48, 0x42);
pub const ACCENT: Color32 = Color32::from_rgb(0xE5, 0x39, 0x35);
pub const ACCENT_INK: Color32 = Color32::from_rgb(0xC6, 0x28, 0x28);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xFD, 0xEC, 0xEA);
pub const ACCENT_TINT: Color32 = Color32::from_rgb(0xFF, 0xF4, 0xF3);
pub const OK: Color32 = Color32::from_rgb(0x2E, 0x7D, 0x32);
pub const OK_INK: Color32 = Color32::from_rgb(0x1B, 0x5E, 0x20);
pub const OK_BG: Color32 = Color32::from_rgb(0xF1, 0xF8, 0xF2);
pub const LINE_DASH: Color32 = Color32::from_rgb(0xCF, 0xC8, 0xBC);
pub const CHECKER: Color32 = Color32::from_rgb(0xEC, 0xE7, 0xDE);
pub const DARK_PREVIEW: Color32 = Color32::from_rgb(0x23, 0x25, 0x2A);
pub const WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);

pub const RADIUS_CARD: u8 = 16;
pub const RADIUS_OPTION: u8 = 14;

fn bold_family() -> FontFamily {
    FontFamily::Name(Arc::from("bold"))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Load Segoe UI / Segoe UI Bold / Consolas from the Windows font folder with
/// egui's bundled fonts as fallback. Vietnamese glyphs come from Segoe UI.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let monospace = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        family.insert(0, "segoeui".to_owned());
    }

    let mut bold_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\segoeuib.ttf") {
        fonts
            .font_data
            .insert("segoeuib".to_owned(), Arc::new(FontData::from_owned(bytes)));
        bold_fallback.insert(0, "segoeuib".to_owned());
    }
    fonts.families.insert(bold_family(), bold_fallback);

    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\consola.ttf") {
        fonts
            .font_data
            .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
        let family = fonts.families.entry(FontFamily::Monospace).or_default();
        family.insert(0, "consola".to_owned());
    } else if fonts.families.get(&FontFamily::Monospace).is_none() {
        fonts.families.insert(FontFamily::Monospace, monospace);
    }

    ctx.set_fonts(fonts);
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Light);
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = PAPER;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = PAPER;
    visuals.faint_bg_color = PAPER;
    visuals.override_text_color = Some(INK);
    visuals.selection.bg_fill = Color32::from_rgb(0xF6, 0xCF, 0xCC);
    visuals.selection.stroke = Stroke::new(1.0, INK);
    visuals.hyperlink_color = ACCENT_INK;
    // Only the scroll bar uses these egui fills; every other widget is custom.
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0xB8, 0xAF, 0xA2);
    visuals.widgets.hovered.bg_fill = MUTED;
    visuals.widgets.active.bg_fill = INK;
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(2.0, INK))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(18))
        .shadow(Shadow {
            offset: [4, 4],
            blur: 0,
            spread: 0,
            color: INK,
        })
}

/// White sticker-style card with 2 px ink border and hard 4,4 shadow.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_width();
    card_frame()
        .show(ui, |ui| {
            ui.set_min_width((available - 40.0).max(0.0));
            ui.set_max_width((available - 40.0).max(0.0));
            add(ui)
        })
        .inner
}

pub fn card_title(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(bold(17.0)).color(INK));
}

pub fn draw_check(painter: &Painter, center: Pos2, size: f32, color: Color32, width: f32) {
    let w = size * 0.5;
    let a = center + vec2(-w, 0.05 * size);
    let b = center + vec2(-0.18 * size, 0.36 * size);
    let c = center + vec2(w, -0.38 * size);
    painter.line_segment([a, b], Stroke::new(width, color));
    painter.line_segment([b, c], Stroke::new(width, color));
}

pub fn dashed_rounded_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut points = Vec::new();
    let corner = |center: Pos2, start: f32, end: f32, steps: usize, out: &mut Vec<Pos2>| {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            out.push(center + vec2(a.cos(), a.sin()) * r);
        }
    };
    // top edge (left->right)
    points.push(pos2(rect.left() + r, rect.top()));
    points.push(pos2(rect.right() - r, rect.top()));
    corner(
        pos2(rect.right() - r, rect.top() + r),
        -std::f32::consts::FRAC_PI_2,
        0.0,
        8,
        &mut points,
    );
    points.push(pos2(rect.right(), rect.bottom() - r));
    corner(
        pos2(rect.right() - r, rect.bottom() - r),
        0.0,
        std::f32::consts::FRAC_PI_2,
        8,
        &mut points,
    );
    points.push(pos2(rect.left() + r, rect.bottom()));
    corner(
        pos2(rect.left() + r, rect.bottom() - r),
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::PI,
        8,
        &mut points,
    );
    points.push(pos2(rect.left(), rect.top() + r));
    corner(
        pos2(rect.left() + r, rect.top() + r),
        std::f32::consts::PI,
        std::f32::consts::PI * 1.5,
        8,
        &mut points,
    );
    points.push(pos2(rect.left() + r, rect.top()));
    let mut remaining = 0.0f32;
    let mut drawing = true;
    for pair in points.windows(2) {
        let (mut a, b) = (pair[0], pair[1]);
        let mut length = (b - a).length();
        if length <= 0.0001 {
            continue;
        }
        let dir = (b - a) / length;
        while length > 0.0001 {
            if remaining <= 0.0001 {
                remaining = if drawing { dash } else { gap };
                drawing = !drawing;
            }
            let step = remaining.min(length);
            if drawing {
                painter.line_segment([a, a + dir * step], stroke);
            }
            a += dir * step;
            length -= step;
            remaining -= step;
        }
    }
}

// ---------------------------------------------------------------------------
// chips
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChipTone {
    Ok,
    Neutral,
}

pub fn chip_size(painter: &Painter, text: &str) -> Vec2 {
    let font = bold(14.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, INK);
    vec2(12.0 + 10.0 + 8.0 + galley.size().x + 14.0, 34.0)
}

pub fn paint_chip(painter: &Painter, rect: Rect, text: &str, tone: ChipTone) {
    let font = bold(14.0);
    let shadow = rect.translate(vec2(2.0, 2.0));
    painter.rect_filled(shadow, CornerRadius::same(17), INK);
    let (bg, border, dot, text_color) = match tone {
        ChipTone::Ok => (OK_BG, OK, OK, OK_INK),
        ChipTone::Neutral => (CARD, INK, Color32::from_rgb(0xD9, 0xD2, 0xC6), MUTED),
    };
    painter.rect_filled(rect, CornerRadius::same(17), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(17),
        Stroke::new(2.0, border),
        StrokeKind::Inside,
    );
    let dot_center = pos2(rect.left() + 13.0, rect.center().y);
    painter.circle_filled(dot_center, 5.0, dot);
    painter.circle_stroke(dot_center, 5.0, Stroke::new(1.5, INK));
    painter.text(
        pos2(dot_center.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        text_color,
    );
}

// ---------------------------------------------------------------------------
// buttons + segmented controls
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Success,
}

pub fn button(ui: &mut Ui, text: &str, min_width: f32, height: f32, kind: ButtonKind) -> Response {
    let font = bold(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), INK);
    let width = (galley.size().x + 28.0).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (dx, dy) = if pressed {
        (1.0, 1.0)
    } else if hovered {
        (-1.0, -1.0)
    } else {
        (0.0, 0.0)
    };
    let shadow = if pressed {
        1.0
    } else if hovered {
        3.0
    } else {
        2.0
    };
    let visual = rect.translate(vec2(dx, dy));
    let painter = ui.painter();
    painter.rect_filled(
        visual.translate(vec2(shadow, shadow)),
        CornerRadius::same(10),
        INK,
    );
    let (bg, fg) = match kind {
        ButtonKind::Primary => (ACCENT_INK, WHITE),
        ButtonKind::Secondary => (CARD, INK),
        ButtonKind::Success => (OK_INK, WHITE),
    };
    painter.rect_filled(visual, CornerRadius::same(10), bg);
    painter.rect_stroke(
        visual,
        CornerRadius::same(10),
        Stroke::new(2.0, INK),
        StrokeKind::Inside,
    );
    painter.text(
        visual.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        fg,
    );
    if resp.has_focus() && !pressed {
        painter.rect_stroke(
            visual.expand(2.5),
            CornerRadius::same(12),
            Stroke::new(2.5, ACCENT),
            StrokeKind::Middle,
        );
    }
    resp
}

pub struct SegmentedResponse {
    pub clicked: Option<usize>,
}

/// Pill segmented control: ink outline, white card, accent-soft selected pill
/// with a hand-drawn check.
pub fn segmented(
    ui: &mut Ui,
    id_salt: &str,
    options: &[&str],
    selected: Option<usize>,
) -> SegmentedResponse {
    let width = ui.available_width();
    let height = 36.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect.translate(vec2(2.0, 2.0)), CornerRadius::same(18), INK);
    painter.rect_filled(rect, CornerRadius::same(18), CARD);
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(2.0, INK),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(4.0);
    let count = options.len().max(1);
    let seg_w = inner.width() / count as f32;
    let mut clicked = None;
    for (index, option) in options.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            pos2(inner.left() + seg_w * index as f32, inner.top()),
            vec2(seg_w, inner.height()),
        );
        let id = ui.make_persistent_id((id_salt, index));
        let resp = ui
            .interact(seg_rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let is_selected = selected == Some(index);
        let hovered = resp.hovered();
        let pressed = resp.is_pointer_button_down_on();
        let (dx, dy) = if pressed {
            (1.0, 1.0)
        } else if hovered {
            (-1.0, -1.0)
        } else {
            (0.0, 0.0)
        };
        let vis = seg_rect.translate(vec2(dx, dy));
        if is_selected {
            painter.rect_filled(vis, CornerRadius::same(14), ACCENT_TINT);
            painter.rect_stroke(
                vis,
                CornerRadius::same(14),
                Stroke::new(2.0, ACCENT),
                StrokeKind::Inside,
            );
        } else if hovered || pressed {
            let shadow = if pressed { 1.0 } else { 2.0 };
            painter.rect_filled(
                vis.translate(vec2(shadow, shadow)),
                CornerRadius::same(14),
                INK,
            );
            painter.rect_filled(vis, CornerRadius::same(14), PAPER);
            painter.rect_stroke(
                vis,
                CornerRadius::same(14),
                Stroke::new(1.5, INK),
                StrokeKind::Inside,
            );
        }
        let font = bold(14.0);
        let color = if is_selected { ACCENT_DEEP } else { INK_SOFT };
        let galley = painter.layout_no_wrap(option.to_string(), font.clone(), color);
        let text_w = galley.size().x;
        let check_w = if is_selected { 13.0 } else { 0.0 };
        let total = text_w + check_w;
        let left = vis.center().x - total / 2.0;
        if is_selected {
            draw_check(
                &painter,
                pos2(left + 4.0, vis.center().y),
                9.0,
                ACCENT,
                2.2,
            );
        }
        painter.galley(
            pos2(left + check_w, vis.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        if resp.has_focus() {
            painter.rect_stroke(
                vis,
                CornerRadius::same(14),
                Stroke::new(2.0, ACCENT),
                StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            clicked = Some(index);
        } else if resp.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
        {
            clicked = Some(index);
        }
    }
    SegmentedResponse { clicked }
}

// ---------------------------------------------------------------------------
// option cells (character / background)
// ---------------------------------------------------------------------------

pub struct OptionCell {
    pub response: Response,
}

/// Clickable card cell used in the 2x2 character grid and 3-up background row.
pub fn option_cell(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    size: Vec2,
    selected: bool,
    add_content: impl FnOnce(&Painter, Rect),
) -> OptionCell {
    let _ = ui.make_persistent_id(id_salt);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (dx, dy) = if pressed {
        (1.0, 1.0)
    } else if hovered {
        (-1.0, -1.0)
    } else {
        (0.0, 0.0)
    };
    let base_shadow = if selected { 3.0 } else { 2.0 };
    let shadow = if pressed {
        1.0
    } else if hovered {
        base_shadow + 1.0
    } else {
        base_shadow
    };
    let visual = rect.translate(vec2(dx, dy));
    let painter = ui.painter();
    let radius = CornerRadius::same(RADIUS_OPTION);
    painter.rect_filled(
        visual.translate(vec2(shadow, shadow)),
        radius,
        INK,
    );
    painter.rect_filled(visual, radius, if selected { ACCENT_TINT } else { CARD });
    if selected {
        painter.rect_stroke(
            visual,
            radius,
            Stroke::new(3.0, ACCENT),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_stroke(
            visual,
            radius,
            Stroke::new(2.0, INK),
            StrokeKind::Inside,
        );
    }
    let content = visual.shrink(6.0);
    add_content(painter, content);
    if selected {
        // Check lives in the footer row, bottom-right.
        let center = pos2(content.right() - 9.0, content.bottom() - 9.0);
        draw_check(painter, center, 11.0, ACCENT, 2.5);
    }
    if resp.has_focus() && !pressed {
        painter.rect_stroke(
            visual.expand(2.5),
            CornerRadius::same(RADIUS_OPTION + 2),
            Stroke::new(2.5, ACCENT),
            StrokeKind::Middle,
        );
    }
    OptionCell { response: resp }
}

/// Small circular reset button with a hand-drawn counter-clockwise arrow.
pub fn reset_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    tip: &str,
) -> Response {
    let _ = ui.make_persistent_id(id_salt);
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (dx, dy) = if pressed {
        (1.0, 1.0)
    } else if hovered {
        (-1.0, -1.0)
    } else {
        (0.0, 0.0)
    };
    let center = rect.center() + vec2(dx, dy);
    let painter = ui.painter();
    painter.circle_filled(center + vec2(1.5, 1.5), 12.0, INK);
    painter.circle_filled(center, 12.0, if hovered { ACCENT_SOFT } else { PAPER });
    painter.circle_stroke(center, 12.0, Stroke::new(2.0, INK));
    // Arc + arrow head.
    let r = 5.0;
    let mut pts = Vec::new();
    for i in 0..=18 {
        let a = -0.35 * std::f32::consts::PI + i as f32 / 18.0 * 1.55 * std::f32::consts::PI;
        pts.push(center + vec2(a.cos(), a.sin()) * r);
    }
    painter.line(pts, Stroke::new(1.8, INK));
    let tip = center + vec2((-0.35f32 * std::f32::consts::PI).cos(), (-0.35f32 * std::f32::consts::PI).sin()) * r;
    painter.line_segment([tip, tip + vec2(-0.5, -2.6)], Stroke::new(1.8, INK));
    painter.line_segment([tip, tip + vec2(2.8, -0.4)], Stroke::new(1.8, INK));
    if resp.has_focus() {
        painter.circle_stroke(center, 15.0, Stroke::new(2.0, ACCENT));
    }
    resp
}

// ---------------------------------------------------------------------------
// strength slider
// ---------------------------------------------------------------------------

pub struct SliderResponse {
    pub changed: bool,
    pub released: bool,
    pub double_clicked: bool,
}

/// Range slider 0..=3 with ink track, pink filled part and red round thumb.
/// Double click resets to 100% (value 1.0).
pub fn strength_slider(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut f64,
) -> SliderResponse {
    let _ = ui.make_persistent_id(id_salt);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let mut double_clicked = false;
    let mut changed = false;
    let mut released = false;

    let track = Rect::from_min_max(
        pos2(rect.left() + 4.0, rect.center().y - 5.0),
        pos2(rect.right() - 4.0, rect.center().y + 5.0),
    );
    let width_track = track.width().max(1.0);
    if resp.double_clicked() {
        double_clicked = true;
        *value = 1.0;
        changed = true;
        released = true;
    } else {
        let dragging = resp.dragged() || resp.is_pointer_button_down_on();
        if dragging || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t = ((pos.x - track.left()) / width_track).clamp(0.0, 1.0);
                let new_value = (t as f64) * 3.0;
                if (new_value - *value).abs() > 0.0005 {
                    *value = new_value;
                    changed = true;
                }
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            released = true;
        }
        // Keyboard nudging while focused.
        if resp.has_focus() {
            let delta = if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                0.05
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                -0.05
            } else {
                0.0
            };
            if delta != 0.0 {
                *value = (*value + delta).clamp(0.0, 3.0);
                changed = true;
                released = true;
            }
        }
    }

    let t = (*value / 3.0).clamp(0.0, 1.0) as f32;
    let painter = ui.painter();
    let radius = CornerRadius::same(5);
    painter.rect_filled(track, radius, CARD);
    let fill_right = track.left() + width_track * t;
    if fill_right > track.left() + 0.5 {
        let fill = Rect::from_min_max(track.min, pos2(fill_right, track.max.y));
        // keep the rounded right end subtle by drawing a rounded fill
        painter.rect_filled(fill, radius, ACCENT_SOFT);
    }
    painter.rect_stroke(track, radius, Stroke::new(2.0, INK), StrokeKind::Inside);

    let thumb_center = pos2(track.left() + width_track * t, track.center().y);
    let pressed = resp.is_pointer_button_down_on();
    let radius_thumb = if pressed {
        9.5
    } else if resp.hovered() {
        11.0
    } else {
        10.0
    };
    painter.circle_filled(thumb_center + vec2(1.5, 1.5), radius_thumb, INK);
    painter.circle_filled(thumb_center, radius_thumb, ACCENT);
    painter.circle_stroke(thumb_center, radius_thumb, Stroke::new(2.0, INK));
    if resp.has_focus() {
        let focus = Rect::from_min_max(
            pos2(track.left() - 3.0, rect.center().y - 11.0),
            pos2(track.right() + 3.0, rect.center().y + 11.0),
        );
        painter.rect_stroke(
            focus,
            CornerRadius::same(10),
            Stroke::new(2.0, ACCENT),
            StrokeKind::Middle,
        );
    }
    SliderResponse {
        changed,
        released,
        double_clicked,
    }
}

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

pub fn checker_inside(painter: &Painter, rect: Rect, cell: f32) {
    painter.rect_filled(rect, CornerRadius::same(8), WHITE);
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left();
        let mut col = 0;
        while x < rect.right() {
            if (row + col) % 2 == 0 {
                let r = Rect::from_min_max(
                    pos2(x, y),
                    pos2((x + cell).min(rect.right()), (y + cell).min(rect.bottom())),
                );
                painter.rect_filled(r, CornerRadius::ZERO, CHECKER);
            }
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

pub fn fit_text(painter: &Painter, text: &str, font: FontId, max_width: f32) -> String {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), INK);
    if full.size().x <= max_width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        let measured = painter.layout_no_wrap(candidate.clone(), font.clone(), INK);
        if measured.size().x <= max_width {
            return candidate;
        }
    }
    "…".to_owned()
}

/// Mask the four corner squares outside a rounded rectangle with `color`.
pub fn mask_rounded_corners(painter: &Painter, rect: Rect, radius: f32, color: Color32) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let steps = 10u32;
    // (sx, sy) points from the arc centre to the outer corner. A plain fan from
    // that corner: the area is concave, so convex_polygon would mis-fill it.
    let fill_corner = |cx: f32, cy: f32, sx: f32, sy: f32| {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(pos2(cx + sx * r, cy + sy * r), color);
        for i in 0..=steps {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
            mesh.colored_vertex(pos2(cx + sx * a.cos() * r, cy + sy * a.sin() * r), color);
        }
        for i in 1..=steps {
            mesh.add_triangle(0, i, i + 1);
        }
        painter.add(Shape::mesh(mesh));
    };
    // top-left
    fill_corner(rect.left() + r, rect.top() + r, -1.0, -1.0);
    // top-right
    fill_corner(rect.right() - r, rect.top() + r, 1.0, -1.0);
    // bottom-right
    fill_corner(rect.right() - r, rect.bottom() - r, 1.0, 1.0);
    // bottom-left
    fill_corner(rect.left() + r, rect.bottom() - r, -1.0, 1.0);
}

pub fn icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let bytes = include_bytes!("../../assets/icon.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    Some(ctx.load_texture("app-icon", color, egui::TextureOptions::LINEAR))
}
