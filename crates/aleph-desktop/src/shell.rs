//! The window's own frame on Linux: round corners, a shadow, and the buttons
//! at the top right, on the line of the page's own. GNOME draws none under
//! Wayland, and Aleph draws these itself too. macOS and Windows keep theirs.

use crate::theme::Theme;
use eframe::egui::{self, Color32, CornerRadius, CursorIcon, Id, PointerButton, Pos2, Rect, ResizeDirection, SafeAreaInsets, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, ViewportId, WidgetInfo, WidgetType, pos2, vec2};

/// The line the buttons stand on, across the top of the window.
pub const BAND: f32 = 52.0;
/// The room the shadow has around the window.
const SHADE: f32 = 16.0;
const ROUND: u8 = 12;

#[derive(Clone, Copy, Default)]
struct Shell {
    own: bool,
    /// Maximized, full screen, or along the screen's edge: no shadow, no round corners.
    flat: bool,
    maximized: bool,
}

fn of(ctx: &egui::Context) -> Shell {
    ctx.data(|d| d.get_temp(Id::new("shell"))).unwrap_or_default()
}

/// What the window has to be asked for, when it draws its own frame.
pub fn asked(look: egui::ViewportBuilder) -> egui::ViewportBuilder {
    look.with_decorations(false).with_transparent(true)
}

pub fn turn_on(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("shell"), Shell { own: true, ..Shell::default() }));
}

/// How much of the band the buttons take, at its right end.
pub fn buttons_width(ctx: &egui::Context) -> f32 {
    if of(ctx).own { 118.0 } else { 0.0 }
}

pub fn corners(ctx: &egui::Context, left: bool, right: bool) -> CornerRadius {
    let s = of(ctx);
    let (l, r) = (if left { ROUND } else { 0 }, if right { ROUND } else { 0 });
    if s.own && !s.flat { CornerRadius { nw: l, sw: l, ne: r, se: r } } else { CornerRadius::ZERO }
}

/// Keeps the page inside the frame. For `App::raw_input_hook`.
pub fn inset(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let mut s = of(ctx);
    if !s.own {
        return;
    }
    if raw.viewport_id != ViewportId::ROOT {
        raw.safe_area_insets = Some(SafeAreaInsets::default());
        return;
    }
    let v = raw.viewport();
    s.maximized = v.maximized == Some(true) || v.fullscreen == Some(true);
    // The desktop doesn't say that it put the window along an edge, but then it is as tall as the screen has room for.
    let tall = v.monitor_size.zip(raw.screen_rect).is_some_and(|(m, r)| m.y > 0.0 && r.height() > m.y - 90.0);
    s.flat = s.maximized || tall;
    raw.safe_area_insets = Some(SafeAreaInsets(egui::epaint::MarginF32::same(if s.flat { 0.0 } else { SHADE })));
    ctx.data_mut(|d| d.insert_temp(Id::new("shell"), s));
}

/// Draws the window under the page, and takes a drag of its empty places: the
/// band's, or everywhere's. The page goes in what it returns.
pub fn begin(ui: &mut Ui, t: &Theme, everywhere: bool) -> Ui {
    let ctx = ui.ctx().clone();
    let s = of(&ctx);
    let rect = ctx.content_rect();
    if s.own {
        let round = corners(&ctx, true, true);
        if !s.flat {
            let shade = egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 130 } else { 70 }) };
            ui.painter().add(shade.as_shape(rect, round));
        }
        ui.painter().rect_filled(rect, round, t.surface);
        let grip = if everywhere { rect } else { Rect::from_min_size(rect.min, vec2(rect.width(), BAND)) };
        let r = ui.interact(grip, Id::new("window grip"), Sense::click_and_drag());
        if r.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!s.maximized));
        } else if r.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
    ui.new_child(UiBuilder::new().max_rect(rect))
}

/// Draws the frame over the page: its line, its buttons, and the edges that resize it.
pub fn end(ui: &mut Ui, t: &Theme) {
    let ctx = ui.ctx().clone();
    let s = of(&ctx);
    if !s.own {
        return;
    }
    let rect = ctx.content_rect();
    if !s.flat {
        ui.painter().rect_stroke(rect, corners(&ctx, true, true), Stroke::new(1.0, if t.dark { Color32::from_white_alpha(28) } else { Color32::from_black_alpha(40) }), StrokeKind::Outside);
    }
    for (i, name) in ["Minimize", if s.maximized { "Restore" } else { "Maximize" }, "Close"].into_iter().enumerate() {
        let c = pos2(rect.right() - 22.0 - 37.0 * (2 - i) as f32, rect.top() + BAND / 2.0);
        let r = ui.interact(Rect::from_center_size(c, Vec2::splat(30.0)), Id::new(("window button", i)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        let shade = if r.is_pointer_button_down_on() { 0.2 } else if r.hovered() { 0.14 } else { 0.08 };
        ui.painter().circle_filled(c, 12.0, t.ink.gamma_multiply(shade));
        let line = Stroke::new(1.2, t.ink);
        let p = ui.painter();
        match i {
            0 => _ = p.line_segment([c + vec2(-3.5, 3.0), c + vec2(3.5, 3.0)], line),
            1 if s.maximized => {
                p.rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), Vec2::splat(6.0)), 0.5, line, StrokeKind::Middle);
                p.add(egui::Shape::line(vec![c + vec2(-1.5, -4.0), c + vec2(4.0, -4.0), c + vec2(4.0, 1.5)], line));
            }
            1 => _ = p.rect_stroke(Rect::from_center_size(c, Vec2::splat(7.0)), 0.5, line, StrokeKind::Middle),
            _ => {
                p.line_segment([c - Vec2::splat(3.5), c + Vec2::splat(3.5)], line);
                p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], line);
            }
        }
        if r.clicked() {
            ctx.send_viewport_cmd(match i {
                0 => ViewportCommand::Minimized(true),
                1 => ViewportCommand::Maximized(!s.maximized),
                _ => ViewportCommand::Close,
            });
        }
    }
    if !s.flat {
        edges(ui, rect);
    }
}

fn edges(ui: &Ui, rect: Rect) {
    use ResizeDirection as D;
    // From inside the line to well into the shadow.
    let (inside, outside, corner) = (3.0, 9.0, 14.0);
    let (a, b) = (rect.shrink(inside), rect.expand(outside));
    let span = |x: (f32, f32), y: (f32, f32)| Rect::from_min_max(Pos2::new(x.0, y.0), Pos2::new(x.1, y.1));
    let (l, r, top, bottom) = ((b.left(), a.left()), (a.right(), b.right()), (b.top(), a.top()), (a.bottom(), b.bottom()));
    let sides = [
        (span((a.left(), a.right()), top), D::North, CursorIcon::ResizeNorth),
        (span((a.left(), a.right()), bottom), D::South, CursorIcon::ResizeSouth),
        (span(l, (a.top(), a.bottom())), D::West, CursorIcon::ResizeWest),
        (span(r, (a.top(), a.bottom())), D::East, CursorIcon::ResizeEast),
        (span((b.left(), a.left() + corner - inside), (b.top(), a.top() + 2.0)), D::NorthWest, CursorIcon::ResizeNorthWest),
        (span((a.right() - 2.0, b.right()), (b.top(), a.top() + 2.0)), D::NorthEast, CursorIcon::ResizeNorthEast),
        (span((b.left(), a.left() + corner - inside), (a.bottom() - 2.0, b.bottom())), D::SouthWest, CursorIcon::ResizeSouthWest),
        (span((a.right() - corner + inside, b.right()), (a.bottom() - 2.0, b.bottom())), D::SouthEast, CursorIcon::ResizeSouthEast),
    ];
    for (i, (zone, way, cursor)) in sides.into_iter().enumerate() {
        let r = ui.interact(zone, Id::new(("window edge", i)), Sense::drag()).on_hover_cursor(cursor);
        // At the press: the desktop takes the drag from there.
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(way));
        }
    }
}
