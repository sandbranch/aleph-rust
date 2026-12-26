//! A picture by itself over the window, to look at closely.

use crate::app::Aleph;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Key as K, Rect, Sense, Stroke, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use std::path::PathBuf;

pub struct Viewer {
    pub path: PathBuf,
    picture: egui::TextureHandle,
    /// Points for a pixel of it; none while it stands at its fit.
    zoom: Option<f32>,
    /// How far its middle is from the window's.
    pan: Vec2,
    fresh: bool,
}

const MARGIN: f32 = 24.0;

/// Whole in the window, or as wide as it when it is a long page.
fn fit(picture: Vec2, room: Vec2) -> f32 {
    let whole = (room.x / picture.x).min(room.y / picture.y).min(1.0);
    if picture.y > picture.x * 2.5 { (room.x.min(900.0) / picture.x).min(1.0).max(whole) } else { whole }
}

impl Aleph {
    pub fn view_picture(&mut self, ctx: &egui::Context, path: PathBuf) {
        let side = ctx.input(|i| i.max_texture_side).min(4096) as u32;
        let read = image::ImageReader::open(&path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok());
        let Some(i) = read else { return self.say("This picture can't be read.") };
        let i = if i.width().max(i.height()) > side { i.thumbnail(side, side) } else { i }.to_rgba8();
        let size = [i.width() as usize, i.height() as usize];
        let picture = ctx.load_texture("viewer", egui::ColorImage::from_rgba_unmultiplied(size, &i), egui::TextureOptions::LINEAR);
        self.end_edit();
        self.viewing = Some(Viewer { path, picture, zoom: None, pan: Vec2::ZERO, fresh: true });
    }

    pub fn viewer(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.viewing.take() else { return };
        let all = ctx.content_rect();
        let size = v.picture.size_vec2();
        let fitted = fit(size, all.size() - Vec2::splat(MARGIN * 2.0));
        let mut zoom = v.zoom.unwrap_or(fitted);
        if v.fresh {
            // A long one begins at its top.
            v.pan.y = ((size.y * zoom - all.height()) / 2.0 + MARGIN).max(0.0);
        }
        let (keys, wheel, pinch, at) = ctx.input_mut(|i| {
            let mut hit = |m, k| i.consume_key(m, k);
            let cmd = egui::Modifiers::COMMAND;
            let keys = (hit(cmd, K::Equals) || hit(cmd, K::Plus), hit(cmd, K::Minus), hit(cmd, K::Num0), hit(egui::Modifiers::NONE, K::Escape));
            (keys, i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos())
        });
        let mut shut = keys.3;
        let mut to = zoom * pinch;
        let mut about = at.unwrap_or(all.center());
        if keys.0 || keys.1 {
            (to, about) = (zoom * if keys.0 { 1.25 } else { 0.8 }, all.center());
        }
        if keys.2 {
            (to, v.pan) = (fitted, Vec2::ZERO);
        }
        if pinch == 1.0 {
            v.pan += wheel;
        }
        egui::Area::new(Id::new("viewer")).order(egui::Order::Foreground).fixed_pos(all.min).show(ctx, |ui| {
            let r = ui.allocate_rect(all, Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "The picture"));
            ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(215));
            let place = |zoom: f32, pan: Vec2| Rect::from_center_size(all.center() + pan, size * zoom);
            if r.dragged() {
                v.pan += r.drag_delta();
            }
            let shown = place(zoom, v.pan);
            let on = |p| shown.contains(p);
            if r.double_clicked() && at.is_some_and(on) {
                to = if (zoom - fitted).abs() < 0.01 { fitted.max(1.0) * if fitted >= 1.0 { 2.0 } else { 1.0 } } else { fitted };
            } else if r.clicked() && !v.fresh && !r.interact_pointer_pos().is_some_and(on) {
                shut = true;
            }
            let to = to.clamp(fitted.min(0.1), 16.0);
            if to != zoom {
                // The point under the pointer stays under it.
                let from = about - all.center();
                v.pan = from - (from - v.pan) * (to / zoom);
                zoom = to;
                v.zoom = Some(to);
            }
            // It can't be lost off the window.
            let far = (size * zoom - all.size()) / 2.0 + Vec2::splat(MARGIN * 2.0);
            v.pan = v.pan.clamp(-far.max(Vec2::ZERO), far.max(Vec2::ZERO));
            egui::Image::new(&v.picture).paint_at(ui, place(zoom, v.pan));
            if r.hovered() {
                ui.ctx().set_cursor_icon(if r.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
            }
            // The bar: smaller, how large, larger, close.
            let bar = Rect::from_center_size(pos2(all.center().x, all.bottom() - 34.0), vec2(190.0, 36.0));
            ui.interact(bar, Id::new("viewer bar"), Sense::click());
            ui.painter().rect_filled(bar, 9.0, Color32::from_gray(38));
            let mut x = bar.left() + 4.0;
            for (name, wide) in [("Smaller", 36.0), ("Fit", 72.0), ("Larger", 36.0), ("Close", 36.0)] {
                let b = Rect::from_min_size(pos2(x, bar.top() + 3.0), vec2(wide, 30.0));
                let r = ui.interact(b, Id::new(("viewer", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{name} picture")));
                if r.hovered() {
                    ui.painter().rect_filled(b, 6.0, Color32::from_gray(66));
                }
                let (c, s) = (b.center(), Stroke::new(1.5, Color32::from_gray(230)));
                let line = |a: Vec2, b: Vec2| {
                    ui.painter().line_segment([c + a, c + b], s);
                };
                match name {
                    "Fit" => {
                        ui.painter().text(c, Align2::CENTER_CENTER, format!("{:.0} %", zoom * 100.0), FontId::proportional(13.0), Color32::from_gray(230));
                    }
                    "Close" => {
                        line(vec2(-4.5, -4.5), vec2(4.5, 4.5));
                        line(vec2(-4.5, 4.5), vec2(4.5, -4.5));
                    }
                    _ => {
                        line(vec2(-5.0, 0.0), vec2(5.0, 0.0));
                        if name == "Larger" {
                            line(vec2(0.0, -5.0), vec2(0.0, 5.0));
                        }
                    }
                }
                if r.clicked() {
                    match name {
                        "Close" => shut = true,
                        "Fit" => (v.zoom, v.pan) = (None, Vec2::ZERO),
                        _ => {
                            let to = (zoom * if name == "Larger" { 1.25 } else { 0.8 }).clamp(fitted.min(0.1), 16.0);
                            v.pan *= to / zoom;
                            v.zoom = Some(to);
                        }
                    }
                }
                x = b.right() + 2.0;
            }
        });
        v.fresh = false;
        if !shut {
            self.viewing = Some(v);
        }
    }
}
