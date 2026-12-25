//! The picker for a date field's value: words typed at the top, a month to
//! press a day in, times, an end, and a repeat when the node is a task.

use crate::actions::Last;
use crate::app::Aleph;
use crate::chrome::card;
use crate::theme;
use aleph_core::when::{Point, Repeat, When, read_repeat, read_time, read_words};
use aleph_core::{Key, dates};
use chrono::{Datelike, Local, Months, NaiveDate};
use eframe::egui::{self, Align2, FontId, Id, Key as K, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

pub struct Picker {
    node: Key,
    field: String,
    /// The value it changes, or none for a new one.
    old: Option<String>,
    at: Pos2,
    typed: String,
    month: NaiveDate,
    when: Option<When>,
    cookies: String,
    from: String,
    to: String,
    /// The next day pressed is the end.
    ending: bool,
    fresh: bool,
}

fn first(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

impl Picker {
    fn show(&mut self, w: When) {
        self.month = first(w.start.day);
        self.from = w.start.time.map_or(String::new(), |t| t.format("%H:%M").to_string());
        self.to = w.end.and_then(|e| e.time).map_or(String::new(), |t| t.format("%H:%M").to_string());
        self.when = Some(w);
    }

    /// What is typed at the top, read: a date, a repeat, or both.
    fn guess(&self) -> Option<(When, Option<Repeat>)> {
        if self.typed.trim().is_empty() {
            return None;
        }
        let (rest, repeat) = read_repeat(&self.typed);
        let now = Local::now().naive_local();
        let when = if rest.is_empty() { repeat.map(|_| self.when.unwrap_or(When::day(now.date()))) } else { read_words(&rest, now) };
        Some((when?, repeat))
    }

    fn press(&mut self, d: NaiveDate) {
        let time = |t: &str| read_time(t).filter(|_| !t.trim().is_empty());
        let w = match (self.when, self.ending) {
            (Some(w), true) => When::new(w.start, Some(Point { day: d, time: time(&self.to) })),
            // The times stay, and an end on the same day goes along.
            (Some(w), false) => When::new(Point { day: d, ..w.start }, w.end.filter(|e| e.day == w.start.day).map(|e| Point { day: d, ..e })),
            _ => When::day(d),
        };
        self.ending = false;
        let month = self.month;
        self.show(w);
        self.month = month;
    }

    /// Takes the two time fields into the value.
    fn times(&mut self) {
        let Some(w) = self.when else { return };
        let read = |t: &str| if t.trim().is_empty() { None } else { read_time(t) };
        let (from, to) = (read(&self.from), read(&self.to));
        let last = w.end.map_or(w.start.day, |e| e.day);
        let end = match (from, to) {
            (Some(_), Some(t)) => Some(Point { day: last, time: Some(t) }),
            _ => (last != w.start.day).then_some(Point { day: last, time: to }),
        };
        self.show(When::new(Point { day: w.start.day, time: from }, end));
    }
}

impl Aleph {
    /// Opens the picker on a date field's value, or on none yet.
    pub fn pick_date(&mut self, node: Key, field: &str, old: Option<String>, at: Pos2) {
        let read = old.as_deref().and_then(When::read);
        let mut p = Picker {
            node,
            field: field.into(),
            old,
            at,
            typed: String::new(),
            month: first(dates::today()),
            when: None,
            cookies: String::new(),
            from: String::new(),
            to: String::new(),
            ending: false,
            fresh: true,
        };
        if let Some((w, cookies)) = read {
            p.show(w);
            p.cookies = cookies;
        }
        self.picking = Some(p);
    }

    /// Writes the value the picker holds, in its place among the others.
    fn put_date(&mut self, p: &Picker, new: Option<String>) {
        if new == p.old {
            return;
        }
        let multi = self.ws.definition(&p.field).is_none_or(|d| d.multi);
        let mut held: Vec<String> = self.ws.own_fields(p.node).into_iter().filter(|f| f.def.as_deref().unwrap_or(&f.name) == p.field).flat_map(|f| f.values).filter(|v| !v.is_empty()).collect();
        let at = held.iter().position(|v| Some(v) == p.old.as_ref());
        match (at, new) {
            (Some(i), Some(v)) => held[i] = v,
            (Some(i), None) => drop(held.remove(i)),
            (None, Some(v)) if multi => held.push(v),
            (None, Some(v)) => held = vec![v],
            (None, None) => return,
        }
        self.ws.end_typing();
        self.ws.set_field(p.node, &p.field, &held);
        self.done(None);
        self.last = (!held.is_empty()).then(|| Last::Field(p.field.clone(), held));
        self.refresh();
    }

    pub fn date_box(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.picking.take() else { return };
        let t = self.theme.clone();
        let task = self.ws.get(p.node).is_some_and(|n| n.block.task.is_some());
        let mut end: Option<Option<When>> = None;
        let mut leave = false;
        let shown = egui::Area::new(Id::new("date")).order(egui::Order::Foreground).constrain(true).fixed_pos(p.at + vec2(0.0, 4.0)).show(ctx, |ui| {
            card(&t).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(238.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                let r = ui.add(egui::TextEdit::singleline(&mut p.typed).id(Id::new("type a date")).hint_text("Type a date").desired_width(f32::INFINITY));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Type a date"));
                if p.fresh {
                    r.request_focus();
                }
                let guess = p.guess();
                if let Some((w, repeat)) = guess {
                    let says = match repeat {
                        Some(r) if task => format!("{}, {}", w.label(), r.words().to_lowercase()),
                        Some(r) => format!("{} ({}: tasks only)", w.label(), r.words().to_lowercase()),
                        None => w.label(),
                    };
                    ui.label(egui::RichText::new(says).size(12.0).color(t.accent));
                }
                self.month_grid(ui, &mut p, guess.map(|g| g.0));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Time").size(13.0).color(t.muted));
                    for (name, end) in [("Start time", false), ("End time", true)] {
                        if end {
                            ui.label(egui::RichText::new("to").size(13.0).color(t.muted));
                        }
                        let r = ui.add(egui::TextEdit::singleline(if end { &mut p.to } else { &mut p.from }).id(Id::new(name)).hint_text("14:00").desired_width(48.0));
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
                        if r.lost_focus() {
                            p.times();
                        }
                    }
                });
                let small = |s: &str| egui::Button::new(egui::RichText::new(s).size(12.5)).fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(6.0);
                let ends = p.when.is_some_and(|w| w.end.is_some_and(|e| e.day != w.start.day));
                ui.horizontal(|ui| {
                    if ends {
                        if ui.add(small("Remove the end day")).clicked() && let Some(w) = p.when {
                            p.show(When::new(w.start, None));
                        }
                    } else if p.when.is_some() && ui.add(small(if p.ending { "Press the last day" } else { "+ End day" })).clicked() {
                        p.ending = !p.ending;
                    }
                    if task && Repeat::of(&p.cookies).is_none() && ui.add(small("+ Repeat")).clicked() {
                        p.cookies = Repeat::put(&p.cookies, Some(Repeat { kind: "+", n: 1, unit: 'w' }));
                    }
                });
                if let Some(r) = Repeat::of(&p.cookies) {
                    repeat_row(ui, &t, &mut p, r);
                }
                ui.horizontal(|ui| {
                    if ui.add(small("Done")).clicked() {
                        leave = true;
                    }
                    if p.old.is_some() && ui.add(small("Clear")).clicked() {
                        end = Some(None);
                    }
                });
            });
        });
        let (enter, escape) = ctx.input(|i| (i.key_pressed(K::Enter), i.key_pressed(K::Escape)));
        if escape {
            return;
        }
        let rect = shown.response.rect;
        let outside = !p.fresh && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !rect.contains(at)));
        if enter || leave || outside {
            p.times();
            match p.guess() {
                Some((w, repeat)) => {
                    p.when = Some(w);
                    if let Some(r) = repeat.filter(|_| task) {
                        p.cookies = Repeat::put(&p.cookies, Some(r));
                    }
                    end = Some(p.when);
                }
                // Words that are no date yet are not thrown away by Enter.
                None if !p.typed.trim().is_empty() && !outside => {
                    self.picking = Some(p);
                    return;
                }
                None => end = Some(p.when),
            }
        }
        p.fresh = false;
        match end {
            None => self.picking = Some(p),
            Some(w) => {
                let new = w.map(|w| w.org(&p.cookies));
                self.put_date(&p, new);
            }
        }
    }

    fn month_grid(&self, ui: &mut Ui, p: &mut Picker, guess: Option<When>) {
        let t = &self.theme;
        let (head, _) = ui.allocate_exact_size(vec2(238.0, 24.0), Sense::hover());
        ui.painter().text(head.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, p.month.format("%B %Y").to_string(), theme::semibold(13.0), t.ink);
        for (name, x, d) in [("Previous month", 46.0, -1.0f32), ("Next month", 16.0, 1.0)] {
            let c = pos2(head.right() - x, head.center().y);
            let r = ui.interact(Rect::from_center_size(c, Vec2::splat(24.0)), Id::new(name), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
            if r.hovered() {
                ui.painter().rect_filled(r.rect, 5.0, t.hover);
            }
            let s = Stroke::new(1.4, t.muted);
            ui.painter().line_segment([c + vec2(-2.0 * d, -4.0), c + vec2(2.0 * d, 0.0)], s);
            ui.painter().line_segment([c + vec2(2.0 * d, 0.0), c + vec2(-2.0 * d, 4.0)], s);
            if r.clicked() {
                p.month = if d < 0.0 { p.month - Months::new(1) } else { p.month + Months::new(1) };
            }
        }
        let (rect, _) = ui.allocate_exact_size(vec2(238.0, 18.0 + 6.0 * 28.0), Sense::hover());
        for (i, n) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
            ui.painter().text(rect.min + vec2(34.0 * i as f32 + 17.0, 9.0), Align2::CENTER_CENTER, n, FontId::proportional(11.0), t.faint);
        }
        let shown = guess.or(p.when);
        let start = p.month - chrono::Days::new(u64::from(p.month.weekday().num_days_from_sunday()));
        for (i, d) in start.iter_days().take(42).enumerate() {
            let c = rect.min + vec2(34.0 * (i % 7) as f32 + 17.0, 18.0 + 28.0 * (i / 7) as f32 + 14.0);
            let cell = Rect::from_center_size(c, vec2(30.0, 26.0));
            let r = ui.interact(cell, Id::new(("pick day", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Pick {d}")));
            let edge = shown.is_some_and(|w| d == w.start.day || w.end.is_some_and(|e| d == e.day));
            let inside = shown.is_some_and(|w| w.end.is_some_and(|e| d > w.start.day && d < e.day));
            if edge {
                ui.painter().rect_filled(cell, 6.0, t.accent);
            } else if inside || r.hovered() {
                ui.painter().rect_filled(cell, 6.0, if inside { t.selection } else { t.hover });
            }
            if d == dates::today() && !edge {
                ui.painter().rect_stroke(cell, 6.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            }
            let ink = if edge { t.accent_on } else if d.month() == p.month.month() { t.ink } else { t.ghost };
            ui.painter().text(c, Align2::CENTER_CENTER, d.day(), FontId::proportional(13.0), ink);
            if r.clicked() {
                p.typed.clear();
                p.press(d);
            }
        }
    }
}

/// How often, for a repeat of the plain kind; another set in Emacs is shown as it is.
fn repeat_row(ui: &mut Ui, t: &theme::Theme, p: &mut Picker, r: Repeat) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut new = Some(r);
        let words = |s: String| egui::RichText::new(s).size(13.0).color(t.muted);
        if r.kind == "+" && r.unit != 'h' {
            ui.label(words("Every".into()));
            let mut n = r.n;
            let d = ui.add(egui::DragValue::new(&mut n).range(1..=99).speed(0.1));
            d.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, "Repeat every"));
            new = Some(Repeat { n, ..r });
            for (unit, name) in [('d', "day"), ('w', "week"), ('m', "month"), ('y', "year")] {
                let on = r.unit == unit;
                let b = ui.add(egui::Button::new(egui::RichText::new(name).size(12.0).color(if on { t.accent } else { t.muted })).fill(if on { t.sunken } else { t.surface }).corner_radius(5.0));
                b.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, format!("Repeat by {name}")));
                if b.clicked() {
                    new = Some(Repeat { n, unit, ..r });
                }
            }
        } else {
            ui.label(words(format!("{} ({})", r.words(), r.org())));
        }
        let (rect, x) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
        x.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove the repeat"));
        let (c, s) = (rect.center(), Stroke::new(1.3, if x.hovered() { t.ink } else { t.muted }));
        ui.painter().line_segment([c - Vec2::splat(3.0), c + Vec2::splat(3.0)], s);
        ui.painter().line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], s);
        if x.clicked() {
            new = None;
        }
        if new != Some(r) {
            p.cookies = Repeat::put(&p.cookies, new);
        }
    });
}
