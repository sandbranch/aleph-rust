//! The small bar over words chosen with the mouse, and the months of a year.

use crate::app::{Aleph, Page};
use crate::chrome::card;
use crate::theme;
use aleph_core::{dates, line::Line};
use chrono::{Datelike, Days, NaiveDate};
use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

const TOOLS: [(&str, &str); 9] = [
    ("text.bold", "Bold"), ("text.italic", "Italic"), ("text.underline", "Underline"), ("text.strike", "Strikethrough"), ("text.code", "Code"), ("text.highlight", "Highlight"),
    ("text.link", "Link"), ("text.clear", "Clear formatting"), ("text.search", "Search"),
];

impl Aleph {
    /// Draws the bar over `at`; what was pressed on it, and its place.
    pub fn toolbar(&self, ui: &Ui, line: &Line, title: bool, at: Pos2) -> (Option<&'static str>, Rect) {
        let t = &self.theme;
        let has = line.styles();
        let on = [has.bold, has.italic, has.underline, has.strike, has.code || has.verbatim, has.highlight, false, false, false];
        let mut pressed = None;
        let area = egui::Area::new(Id::new("tools")).order(egui::Order::Foreground).pivot(Align2::CENTER_BOTTOM).fixed_pos(at - vec2(0.0, 6.0)).constrain(true);
        let shown = area.show(ui.ctx(), |ui| {
            card(t).inner_margin(3.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    // A page's title holds no links.
                    for ((id, name), on) in TOOLS.into_iter().zip(on).filter(|((id, _), _)| !title || *id != "text.link") {
                        let (rect, r) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        r.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, format!("Make {name}")));
                        if on || r.hovered() {
                            ui.painter().rect_filled(rect, 5.0, if on { t.accent.gamma_multiply(0.14) } else { t.hover });
                        }
                        mark(ui, id, rect.center(), if on { t.accent } else { t.ink }, t);
                        if r.clicked() {
                            pressed = Some(id);
                        }
                        let keys = self.keys_named(id);
                        r.on_hover_text(if keys.is_empty() { name.into() } else { format!("{name}  {keys}") }).on_hover_cursor(CursorIcon::PointingHand);
                    }
                });
            });
        });
        (pressed, shown.response.rect)
    }

    /// Twelve small months. A day that holds something stands in ink; a press opens it.
    pub(crate) fn year(&self, ui: &Ui, year: i32, at: Pos2, width: f32) -> (f32, Option<Page>) {
        let t = &self.theme;
        let days: std::collections::HashSet<NaiveDate> = self.ws.days().into_iter().filter(|(d, k)| d.year() == year && self.ws.rows(*k).next().is_some()).map(|d| d.0).collect();
        let across = ((width + 24.0) / 200.0).floor().clamp(1.0, 4.0) as usize;
        let wide = (width + 24.0) / across as f32 - 24.0;
        let cell = wide / 7.0;
        let mut to = None;
        let press = |ui: &Ui, rect: Rect, name: String| {
            let r = ui.interact(rect, Id::new(("year", &name, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, &name));
            r
        };
        for m in 0..12 {
            let Some(first) = NaiveDate::from_ymd_opt(year, m as u32 + 1, 1) else { continue };
            let o = at + vec2((m % across) as f32 * (wide + 24.0), (m / across) as f32 * (cell * 6.0 + 48.0));
            let name = first.format("%B").to_string();
            let g = ui.painter().layout_no_wrap(name.clone(), theme::semibold(14.0), t.ink);
            let r = press(ui, Rect::from_min_size(o, g.size()), format!("{name} {year}"));
            ui.painter().galley(o, g, t.ink);
            if r.hovered() {
                ui.painter().line_segment([r.rect.left_bottom(), r.rect.right_bottom()], Stroke::new(1.0, t.accent));
            }
            if r.clicked() {
                to = Some(Page::Month(first));
            }
            let skip = first.weekday().num_days_from_sunday() as usize;
            for d in first.iter_days().take_while(|d| d.month() == first.month()) {
                let i = d.day0() as usize + skip;
                let c = o + vec2((i % 7) as f32 * cell + cell / 2.0, 26.0 + (i / 7) as f32 * cell + cell / 2.0);
                let rect = Rect::from_center_size(c, Vec2::splat(cell - 1.0));
                let r = press(ui, rect, d.to_string());
                let has = days.contains(&d);
                if has || r.hovered() {
                    ui.painter().rect_filled(rect.shrink(1.0), 5.0, if has { t.accent.gamma_multiply(if r.hovered() { 0.22 } else { 0.13 }) } else { t.hover });
                }
                if d == dates::today() {
                    ui.painter().rect_stroke(rect.shrink(1.0), 5.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
                }
                ui.painter().text(c, Align2::CENTER_CENTER, d.day(), FontId::proportional(12.0), if has { t.ink } else { t.faint });
                if r.clicked() {
                    to = Some(Page::Day(d));
                }
            }
        }
        ((12usize.div_ceil(across)) as f32 * (cell * 6.0 + 48.0), to)
    }
}

/// The step from a page of days: a day, a month or a year on either side of it.
pub fn beside(page: &Page) -> Option<[(&'static str, Page); 3]> {
    let today = dates::today();
    let first = |d: NaiveDate| d.with_day(1).unwrap_or(d);
    Some(match page {
        Page::Day(d) => [("Previous day", Page::Day(d.pred_opt()?)), ("Today", Page::Day(today)), ("Next day", Page::Day(d.succ_opt()?))],
        Page::Month(m) => [("Previous month", Page::Month(first(*m - Days::new(1)))), ("This month", Page::Month(first(today))), ("Next month", Page::Month(first(*m + Days::new(31))))],
        Page::Year(y) => [("Previous year", Page::Year(y - 1)), ("This year", Page::Year(today.year())), ("Next year", Page::Year(y + 1))],
        _ => return None,
    })
}

fn mark(ui: &Ui, id: &str, c: Pos2, ink: egui::Color32, t: &theme::Theme) {
    let p = ui.painter();
    let s = Stroke::new(1.4, ink);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([c + vec2(a.0, a.1), c + vec2(b.0, b.1)], s);
    };
    let letter = |w: &str, f: FontId| {
        p.text(c, Align2::CENTER_CENTER, w, f, ink);
    };
    match id {
        "text.bold" => letter("B", theme::semibold(15.0)),
        "text.italic" => letter("I", theme::italic(15.0)),
        "text.underline" => {
            letter("U", FontId::proportional(14.0));
            line((-5.0, 8.5), (5.0, 8.5));
        }
        "text.strike" => {
            letter("S", FontId::proportional(15.0));
            line((-6.0, 0.5), (6.0, 0.5));
        }
        "text.code" => {
            for d in [-1.0, 1.0] {
                line((3.0 * d, -4.5), (7.0 * d, 0.0));
                line((7.0 * d, 0.0), (3.0 * d, 4.5));
            }
        }
        "text.highlight" => {
            p.rect_filled(Rect::from_center_size(c, vec2(17.0, 15.0)), 3.0, t.highlight);
            letter("A", FontId::proportional(13.0));
        }
        "text.link" => {
            for x in [-3.5, 3.5] {
                p.rect_stroke(Rect::from_center_size(pos2(c.x + x, c.y), vec2(9.0, 6.5)), 3.2, s, StrokeKind::Middle);
            }
        }
        "text.clear" => {
            letter("T", FontId::proportional(15.0));
            line((-6.0, 6.0), (6.0, -6.0));
        }
        _ => {
            p.circle_stroke(c - Vec2::splat(1.5), 4.6, s);
            line((2.0, 2.0), (6.0, 6.0));
        }
    }
}
