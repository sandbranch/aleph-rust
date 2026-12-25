//! A page as a list of items, and each item drawn. Only the items on screen
//! are laid out; the others stand by the height they had, or a guess.

use crate::app::{Aleph, Offer, Page, Part, Row, Side};
use crate::text::{self, Look};
use crate::theme::{self, SMALL};
use aleph_core::inline::Target;
use aleph_core::org::Task;
use aleph_core::{Key, Workspace, dates};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, Align2, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

const INDENT: f32 = 24.0;
const COLUMN: f32 = 660.0;

pub enum Item {
    Title,
    Fields(Key, usize, u64),
    Row(Row),
    /// Where a new last row starts.
    Add(Option<Key>, u64),
    DayHead(NaiveDate, Key),
    Heading(String),
    Say(String, usize),
    TagLine(String, usize),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Drop {
    Before,
    After,
    Inside,
}

/// A node's own fields: its drawer's, and those its Properties outline holds.
pub fn fields(ws: &Workspace, node: Key) -> Vec<(String, String)> {
    let named = |key: &str| {
        let id = key.strip_prefix("prop@");
        id.and_then(|id| ws.find(id)).map_or_else(|| id.map_or(key, |_| "property").to_string(), |k| ws.title(k))
    };
    let mut out: Vec<(String, String)> = ws.block(node).properties.iter().map(|(k, v)| (named(k), v.clone())).collect();
    for outline in ws.node(node).children.iter().filter(|k| ws.block(**k).kind.as_deref() == Some("properties")) {
        for field in &ws.node(*outline).children {
            for value in &ws.node(*field).children {
                out.push((ws.title(*field), ws.block(*value).content.clone()));
            }
        }
    }
    out
}

pub fn items(app: &Aleph) -> Vec<Item> {
    let ws = &app.ws;
    let mut out = vec![Item::Title];
    let rows = |out: &mut Vec<Item>, key: Key, up: u64| {
        let mut list = vec![];
        app.push_rows(&mut list, key, up, 0, &mut vec![key]);
        with_fields(app, out, list);
    };
    match &app.page {
        Page::Node(key) => {
            let up = app.uid(0, *key);
            if !fields(ws, *key).is_empty() {
                out.push(Item::Fields(*key, 0, up));
            }
            rows(&mut out, *key, up);
            out.push(Item::Add(Some(*key), up));
            if ws.block(*key).is_search() {
                match app.results(*key) {
                    Ok(hits) => found(app, &mut out, &format!("{} found", hits.len()), hits),
                    Err(what) => out.push(Item::Say(unbuilt(&what), 0)),
                }
            }
            found(app, &mut out, "Mentions", ws.mentions(*key));
        }
        Page::Day(date) => {
            let day = ws.day(*date);
            let up = day.map_or(0, |k| app.uid(0, k));
            if let Some(k) = day {
                rows(&mut out, k, up);
            }
            out.push(Item::Add(day, up));
            if let Some(k) = day {
                found(app, &mut out, "Mentions", ws.mentions(k));
            }
        }
        Page::Calendar => {
            for (date, key) in ws.days() {
                out.push(Item::DayHead(date, key));
                rows(&mut out, key, app.uid(0, key));
            }
        }
        Page::Library => {
            let pages = ws.library();
            let mut list = vec![];
            pages.into_iter().for_each(|k| app.push_row(&mut list, k, 1, 0, true, &mut vec![]));
            with_fields(app, &mut out, list);
        }
        Page::Tags => out.extend(ws.tags().map(|(t, n)| Item::TagLine(t.to_string(), n))),
        Page::Tag(tag) => {
            let mut list = vec![];
            ws.tagged(tag).into_iter().for_each(|k| app.push_row(&mut list, k, 2, 0, true, &mut vec![]));
            with_fields(app, &mut out, list);
        }
        Page::Graph => {}
    }
    out
}

fn unbuilt(what: &str) -> String {
    format!("This search uses {what}, which this demo doesn't run, so nothing is shown.")
}

fn with_fields(app: &Aleph, out: &mut Vec<Item>, list: Vec<Row>) {
    for row in list {
        let open = app.open.contains(&row.uid).then(|| (row.node, row.depth + 1, row.uid));
        out.push(Item::Row(row));
        if let Some((node, depth, uid)) = open {
            if !fields(&app.ws, node).is_empty() {
                out.push(Item::Fields(node, depth, uid));
            }
            if app.ws.block(node).is_search() && let Err(what) = app.results(node) {
                out.push(Item::Say(unbuilt(&what), depth));
            }
        }
    }
}

fn found(app: &Aleph, out: &mut Vec<Item>, name: &str, keys: Vec<Key>) {
    if keys.is_empty() {
        return;
    }
    out.push(Item::Heading(name.to_string()));
    let mut list = vec![];
    keys.into_iter().for_each(|k| app.push_row(&mut list, k, 3, 0, true, &mut vec![]));
    with_fields(app, out, list);
}

/// Where the pointer let go or pressed, kept until the list is drawn whole.
#[derive(Default)]
struct Acts {
    toggle: Option<u64>,
    open: Option<Key>,
    page: Option<Page>,
    follow: Option<Target>,
    edit: Option<(Row, Part, usize)>,
    tick: Option<Key>,
    drop: Option<(Row, Drop)>,
    add: Option<(Option<Key>, u64)>,
    in_editor: bool,
}

impl Aleph {
    pub fn outline(&mut self, ui: &mut Ui) {
        let items = items(self);
        self.rows = items.iter().filter_map(|i| if let Item::Row(r) = i { Some(r.clone()) } else { None }).collect();
        self.caret_at = None;
        let mut acts = Acts::default();
        let mut area = egui::ScrollArea::vertical().auto_shrink(false).id_salt("page");
        if std::mem::take(&mut self.scroll_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show_viewport(ui, |ui, view| {
            let full = ui.max_rect();
            let width = COLUMN.min(full.width() - 64.0).max(160.0);
            let left = full.left() + ((full.width() - width) / 2.0).max(32.0);
            let top = full.top();
            let mut y = 40.0;
            for (n, item) in items.iter().enumerate() {
                let id = (item_id(item, n), width as u32);
                let guess = match item {
                    Item::Title => 60.0,
                    Item::DayHead(..) | Item::Heading(_) => 50.0,
                    _ => 27.5,
                };
                let known = self.heights.get(&id).copied();
                let h = known.unwrap_or(guess);
                let editing = matches!((item, &self.edit), (Item::Row(r), Some(e)) if e.row.uid == r.uid && e.scroll);
                if editing || (y + h >= view.top() - 100.0 && y <= view.bottom() + 100.0) {
                    let real = self.item(ui, item, pos2(left, top + y), width, &mut acts);
                    if known != Some(real) {
                        self.heights.insert(id, real);
                        ui.ctx().request_repaint();
                    }
                    y += real;
                } else {
                    y += h;
                }
            }
            ui.allocate_rect(Rect::from_min_size(full.min, vec2(full.width(), y + 200.0)), Sense::hover());
        });
        let pressed = ui.input(|i| i.pointer.primary_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| ui.max_rect().contains(p));
        self.act(ui, acts, pressed);
    }

    fn act(&mut self, ui: &Ui, acts: Acts, pressed: bool) {
        if let Some((row, part, caret)) = acts.edit {
            self.edit_row(&row, part, caret);
        } else if pressed && !acts.in_editor && self.offers().is_none() {
            self.end_edit();
        }
        if let Some(uid) = acts.toggle {
            self.toggle(uid);
        }
        if let Some(node) = acts.tick {
            self.tick_task(node, false);
        }
        if let Some((parent, up)) = acts.add {
            let parent = match (parent, &self.page) {
                (Some(k), _) => k,
                (None, Page::Day(d)) => {
                    let d = *d;
                    self.ws.ensure_day(d)
                }
                _ => return,
            };
            let new = self.ws.insert(parent, usize::MAX, "");
            self.done(None);
            let up = if up == 0 { self.uid(0, parent) } else { up };
            let uid = self.uid(up, new);
            self.edit_row(&Row { uid, key: new, node: new, depth: 0, up, found: false }, Part::Text, 0);
        }
        if let Some((row, place)) = acts.drop {
            self.drop_row(&row, place);
        }
        if ui.input(|i| i.pointer.any_released()) {
            self.drag = None;
        }
        if let Some(target) = acts.follow {
            self.follow(&target, ui.ctx());
        }
        if let Some(key) = acts.open {
            self.go_node(key);
        }
        if let Some(page) = acts.page {
            self.go(page);
        }
    }

    fn item(&mut self, ui: &mut Ui, item: &Item, at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = self.theme.clone();
        match item {
            Item::Title => self.title(ui, at, width, acts),
            Item::Row(row) => self.draw_row(ui, row, at, width, acts),
            Item::Fields(node, depth, _) => {
                let x = at.x + *depth as f32 * INDENT + if *depth > 0 { 0.0 } else { 2.0 };
                let mut y = at.y + 2.0;
                for (name, value) in fields(&self.ws, *node) {
                    ui.painter().text(pos2(x, y + 2.0), Align2::LEFT_TOP, &name, FontId::proportional(13.0), t.faint);
                    let look = Look { color: t.ink, ..Look::small(&t) };
                    let read = text::read(ui, &t, &value, look, (at.x + width - x - 130.0).max(80.0), &|id| self.ws.find(id).map(|k| self.ws.title(k)));
                    let origin = pos2(x + 130.0, y);
                    let r = ui.interact(Rect::from_min_size(origin, read.galley.size()), Id::new(("field", item_id(item, 0), y as i32)), Sense::click());
                    link_click(ui, &read, &r, origin, acts);
                    y += read.galley.size().y.max(19.0) + 3.0;
                    ui.painter().galley(origin, read.galley, t.ink);
                }
                y - at.y + 6.0
            }
            Item::Add(parent, up) => {
                let rect = Rect::from_min_size(at, vec2(width, 27.5));
                let r = ui.interact(rect, Id::new(("add", up)), Sense::click()).on_hover_cursor(CursorIcon::Text);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New node"));
                let c = at + vec2(10.0, 13.75);
                let s = Stroke::new(1.3, if r.hovered() { t.accent } else { t.ghost });
                ui.painter().line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], s);
                ui.painter().line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 4.0)], s);
                if r.clicked() {
                    acts.add = Some((*parent, *up));
                }
                27.5
            }
            Item::DayHead(date, key) => {
                let r = ui.painter().text(at + vec2(0.0, 20.0), Align2::LEFT_TOP, dates::day_label(*date), theme::title(21.0), t.ink);
                let r = ui.interact(r, Id::new(("day", key)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, dates::day_label(*date)));
                if r.clicked() {
                    acts.page = Some(Page::Day(*date));
                }
                54.0
            }
            Item::Heading(name) => {
                ui.painter().line_segment([at + vec2(0.0, 24.0), at + vec2(width, 24.0)], Stroke::new(1.0, t.rule));
                ui.painter().text(at + vec2(0.0, 36.0), Align2::LEFT_TOP, name, theme::semibold(13.0), t.muted);
                60.0
            }
            Item::Say(what, depth) => {
                let x = *depth as f32 * INDENT;
                let g = ui.painter().layout(what.clone(), FontId::proportional(13.0), t.muted, width - x);
                let h = g.size().y;
                ui.painter().galley(at + vec2(x, 4.0), g, t.muted);
                h + 12.0
            }
            Item::TagLine(tag, count) => {
                let rect = self.pill(ui, tag, at + vec2(0.0, 5.0), acts);
                ui.painter().text(pos2(rect.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, count.to_string(), FontId::proportional(SMALL), t.faint);
                32.0
            }
        }
    }

    fn title(&mut self, ui: &mut Ui, at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = self.theme.clone();
        let mut y = at.y;
        let mut own = None;
        let name = match &self.page {
            Page::Node(k) => {
                if *k != self.ws.home() {
                    let crumbs: Vec<(String, Page)> = self.ws.path_to(*k).into_iter().filter(|p| !self.ws.title(*p).is_empty()).map(|p| (self.crumb(p), self.crumb_page(p))).collect();
                    y += self.crumbs(ui, pos2(at.x, y), width, crumbs, acts);
                    own = Some(*k);
                }
                self.ws.title(*k)
            }
            Page::Day(d) => {
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Calendar".into(), Page::Calendar), (d.year().to_string(), Page::Calendar)], acts);
                dates::day_label(*d)
            }
            Page::Calendar => "Calendar".into(),
            Page::Library => "Library".into(),
            Page::Tags => "Tags".into(),
            Page::Tag(tag) => {
                let tag = tag.replace('_', " ");
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Tags".into(), Page::Tags)], acts);
                tag
            }
            Page::Graph => "Graph".into(),
        };
        let mut h = 42.0;
        match own.filter(|k| !self.ws.is_file(*k) && !self.ws.block(*k).is_code()) {
            Some(k) => {
                let uid = self.uid(0, k);
                let row = Row { uid, key: k, node: k, depth: 0, up: 0, found: true };
                let b = self.ws.block(k).clone();
                h = self.words(ui, &row, Part::Title, &b.content, Look { size: 29.0, leading: 40.0, serif: true, ..Look::body(&t) }, pos2(at.x, y), width, acts).y;
                let (mut x, mut line) = (at.x, 0.0);
                for tag in &b.tags {
                    let r = self.pill(ui, tag, pos2(x, y + h + 4.0), acts);
                    x = r.right() + 6.0;
                    line = 30.0;
                }
                h += line;
                if !b.note.is_empty() || self.is_editing(uid, Part::Note) {
                    h += 4.0 + self.words(ui, &row, Part::Note, &b.note, Look::small(&t), pos2(at.x, y + h + 4.0), width, acts).y;
                }
            }
            None => {
                let g = ui.painter().layout(name.clone(), theme::title(29.0), t.ink, width);
                h = h.max(g.size().y);
                let r = ui.interact(Rect::from_min_size(pos2(at.x, y), g.size()), Id::new("title"), Sense::hover());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &name));
                let right = pos2(at.x + g.size().x + 12.0, y + 20.0);
                ui.painter().galley(pos2(at.x, y), g, t.ink);
                if let Page::Day(d) = self.page {
                    h += self.day_steps(ui, d, right, pos2(at.x, y + h + 6.0), acts);
                }
            }
        }
        y - at.y + h + 16.0
    }

    fn day_steps(&self, ui: &mut Ui, d: NaiveDate, beside: Pos2, at: Pos2, acts: &mut Acts) -> f32 {
        let t = &self.theme;
        if d == dates::today() {
            let g = ui.painter().layout_no_wrap("Today".into(), FontId::proportional(SMALL), t.accent);
            let r = Rect::from_min_size(beside - vec2(0.0, 9.0), g.size() + vec2(12.0, 4.0));
            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            ui.painter().galley(r.min + vec2(6.0, 2.0), g, t.accent);
        }
        let mut x = at.x;
        for (name, day) in [("Previous day", d.pred_opt()), ("Today", Some(dates::today())), ("Next day", d.succ_opt())] {
            let g = ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.0), t.ink);
            let rect = Rect::from_min_size(pos2(x, at.y), g.size() + vec2(24.0, 12.0));
            let r = ui.interact(rect, Id::new(("step", name)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
            ui.painter().rect(rect, 6.0, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            ui.painter().galley(rect.min + vec2(12.0, 6.0), g, t.ink);
            if r.clicked() {
                acts.page = day.map(Page::Day);
            }
            x = rect.right() + 8.0;
        }
        42.0
    }

    pub fn crumb(&self, key: Key) -> String {
        let path = self.ws.roots().into_iter().find(|(_, k)| *k == key).map(|r| r.0);
        match path {
            Some(p) if p.starts_with("library") => "Library".into(),
            Some(p) if p.starts_with("calendar") => "Calendar".into(),
            _ => self.ws.title(key),
        }
    }

    fn crumb_page(&self, key: Key) -> Page {
        match self.crumb(key).as_str() {
            "Library" if self.ws.is_file(key) => Page::Library,
            "Calendar" if self.ws.is_file(key) => Page::Calendar,
            "Tags" if self.ws.is_file(key) => Page::Tags,
            _ => Page::Node(key),
        }
    }

    fn crumbs(&self, ui: &mut Ui, at: Pos2, width: f32, list: Vec<(String, Page)>, acts: &mut Acts) -> f32 {
        let t = &self.theme;
        let mut x = at.x;
        let n = list.len();
        for (i, (name, page)) in list.into_iter().enumerate() {
            let short: String = if name.chars().count() > 28 { name.chars().take(27).chain(['…']).collect() } else { name };
            let g = ui.painter().layout_no_wrap(short, FontId::proportional(13.0), t.muted);
            if x + g.size().x > at.x + width {
                break;
            }
            let r = ui.interact(Rect::from_min_size(pos2(x, at.y), g.size()), Id::new(("crumb", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            x += g.size().x;
            ui.painter().galley(r.rect.min, g, t.muted);
            if r.clicked() {
                acts.page = Some(page);
            }
            if i + 1 < n {
                let c = pos2(x + 10.0, r.rect.center().y);
                let s = Stroke::new(1.2, t.faint);
                ui.painter().line_segment([c + vec2(-2.0, -3.5), c + vec2(1.5, 0.0)], s);
                ui.painter().line_segment([c + vec2(1.5, 0.0), c + vec2(-2.0, 3.5)], s);
                x += 20.0;
            }
        }
        26.0
    }

    /// A tag, drawn as Aleph draws one: its color's wash, its ink, and the label's shape.
    fn pill(&self, ui: &mut Ui, tag: &str, at: Pos2, acts: &mut Acts) -> Rect {
        let t = &self.theme;
        let ink = t.tag(tag, self.ws.tag_color(tag).as_deref());
        let g = ui.painter().layout_no_wrap(tag.replace('_', " "), FontId::proportional(12.0), ink);
        let rect = Rect::from_min_size(at, vec2(g.size().x + 26.0, 19.0));
        let r = ui.interact(rect, Id::new(("tag", tag, at.x as i32, at.y as i32)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, format!("#{tag}")));
        ui.painter().rect_filled(rect, 4.0, ink.gamma_multiply(if r.hovered() { 0.18 } else { 0.10 }));
        let c = rect.left_center() + vec2(11.0, 0.0);
        let s = Stroke::new(1.1, ink);
        let shape = [vec2(0.0, -5.0), vec2(4.5, -4.5), vec2(5.0, 0.0), vec2(-0.5, 5.0), vec2(-5.0, 0.5)].map(|v| c + v).to_vec();
        ui.painter().add(egui::Shape::closed_line(shape, s));
        ui.painter().circle_filled(c + vec2(2.2, -2.2), 0.9, ink);
        let y = rect.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(rect.left() + 20.0, y), g, ink);
        if r.clicked() {
            acts.page = Some(Page::Tag(tag.to_string()));
        }
        rect
    }

    fn is_editing(&self, uid: u64, part: Part) -> bool {
        self.edit.as_ref().is_some_and(|e| e.row.uid == uid && e.part == part)
    }

    fn draw_row(&mut self, ui: &mut Ui, row: &Row, at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = self.theme.clone();
        let b = self.ws.block(row.node).clone();
        let x = at.x + row.depth as f32 * INDENT;
        let mut text_x = x + INDENT;
        let line = at.y + 2.5;
        let middle = line + theme::LEADING / 2.0;
        let done = b.task == Some(Task::Done);
        if b.task.is_some() {
            let r = Rect::from_center_size(pos2(text_x + 9.0, middle), Vec2::splat(14.0));
            let hit = ui.interact(r.expand(3.0), Id::new(("task", row.uid)), Sense::click());
            hit.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, done, self.ws.title(row.node)));
            if done {
                ui.painter().rect_filled(r, 3.0, t.accent);
                let s = Stroke::new(1.6, t.accent_on);
                ui.painter().line_segment([r.center() + vec2(-3.5, 0.2), r.center() + vec2(-1.0, 2.8)], s);
                ui.painter().line_segment([r.center() + vec2(-1.0, 2.8), r.center() + vec2(3.8, -2.8)], s);
            } else {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.2, if hit.hovered() { t.accent } else { t.muted }), StrokeKind::Inside);
            }
            if hit.clicked() {
                acts.tick = Some(row.node);
            }
            text_x += 22.0;
        }
        let room = at.x + width - text_x - 34.0;
        let mut look = Look::body(&t);
        if done {
            look.color = t.muted;
            look.strike = true;
        }
        let mut origin = pos2(text_x, line);
        let mut wide = room;
        if b.is_code() {
            look = Look { size: 14.5, leading: 21.0, mono: true, ..look };
            origin += vec2(8.0, 5.0);
            wide -= 16.0;
        } else if b.is_quote() {
            ui.painter().rect_filled(Rect::from_min_size(pos2(text_x, line), vec2(2.5, 22.0)), 1.0, t.ghost);
            origin.x += 10.0;
            wide -= 10.0;
        }
        let under = ui.painter().add(egui::Shape::Noop);
        let size = self.words(ui, row, Part::Text, &b.content, look, origin, wide, acts);
        let mut y = line + size.y;
        if b.is_code() {
            let r = Rect::from_min_size(pos2(text_x, line), vec2(room, size.y + 10.0));
            ui.painter().set(under, egui::Shape::rect_filled(r, 5.0, t.sunken));
            y += 12.0;
        }
        // The tags after the words, or under them when the line has no room.
        let (mut tag_x, mut tag_y) = (origin.x + size.x + 6.0, y - theme::LEADING + 1.75);
        if b.is_code() {
            (tag_x, tag_y) = (text_x, y);
        }
        for tag in &b.tags {
            let w = ui.painter().layout_no_wrap(tag.replace('_', " "), FontId::proportional(12.0), t.ink).size().x + 26.0;
            if tag_x + w > text_x + room && tag_x > text_x {
                (tag_x, tag_y) = (text_x, tag_y + 23.0);
            }
            let r = self.pill(ui, tag, pos2(tag_x, tag_y), acts);
            tag_x = r.right() + 5.0;
            y = y.max(r.bottom() + 1.75);
        }
        if !b.note.is_empty() || self.is_editing(row.uid, Part::Note) {
            y += self.words(ui, row, Part::Note, &b.note, Look::small(&t), pos2(text_x, y), room, acts).y + 2.0;
        }
        let count = self.ws.mentions(row.node).len();
        if count > 0 {
            let r = ui.painter().text(pos2(at.x + width, middle), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(SMALL), t.faint);
            if ui.interact(r.expand(4.0), Id::new(("count", row.uid)), Sense::click()).on_hover_text("Mentions").clicked() {
                acts.open = Some(row.node);
            }
        }
        let height = y + 2.5 - at.y;
        self.bullet(ui, row, pos2(x + 10.0, middle), acts);
        self.dropping(ui, row, Rect::from_min_size(pos2(x, at.y), vec2(at.x + width - x, height)), acts);
        height
    }

    fn bullet(&mut self, ui: &mut Ui, row: &Row, c: Pos2, acts: &mut Acts) {
        let t = &self.theme;
        let b = self.ws.block(row.node);
        let r = ui.interact(Rect::from_center_size(c, vec2(20.0, 24.0)), Id::new(("bullet", row.uid)), Sense::click_and_drag());
        let name = self.ws.title(row.node);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, format!("Bullet of {name}")));
        let tint = b.tags.first().map(|tag| t.tag(tag, self.ws.tag_color(tag).as_deref()));
        let dot = tint.map_or(t.faint, |c| c.gamma_multiply(0.75));
        let has = self.has_rows(row.node);
        let open = self.open.contains(&row.uid);
        if has && !open {
            ui.painter().circle_filled(c, 8.0, tint.map_or(t.rule, |c| c.gamma_multiply(0.18)));
        } else if r.hovered() {
            ui.painter().circle_filled(c, 8.0, t.hover);
        }
        if b.is_search() {
            let s = Stroke::new(1.3, t.muted);
            ui.painter().circle_stroke(c - Vec2::splat(0.8), 3.2, s);
            ui.painter().line_segment([c + Vec2::splat(1.6), c + Vec2::splat(4.0)], s);
        } else if self.ws.in_many_places(row.node) {
            let d = [vec2(0.0, -4.2), vec2(4.2, 0.0), vec2(0.0, 4.2), vec2(-4.2, 0.0)].map(|v| c + v).to_vec();
            ui.painter().add(egui::Shape::convex_polygon(d, dot, Stroke::NONE));
        } else {
            ui.painter().circle_filled(c, 3.0, dot);
        }
        if r.double_clicked() || (r.clicked() && !has) {
            acts.open = Some(row.node);
        } else if r.clicked() {
            acts.toggle = Some(row.uid);
        }
        if r.drag_started() && !row.found {
            self.drag = Some(row.clone());
        }
        r.on_hover_cursor(CursorIcon::PointingHand);
    }

    /// The line that shows where a dragged row would land, and the landing.
    fn dropping(&self, ui: &Ui, row: &Row, rect: Rect, acts: &mut Acts) {
        let Some(drag) = &self.drag else { return };
        let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { return };
        if row.found || drag.uid == row.uid || p.y < rect.top() || p.y >= rect.bottom() {
            return;
        }
        let place = if p.y < rect.center().y {
            Drop::Before
        } else if p.x > rect.left() + INDENT * 2.0 {
            Drop::Inside
        } else {
            Drop::After
        };
        let y = if place == Drop::Before { rect.top() } else { rect.bottom() };
        let x = rect.left() + if place == Drop::Inside { INDENT } else { 0.0 };
        ui.painter().line_segment([pos2(x + 4.0, y), pos2(rect.right(), y)], Stroke::new(2.0, self.theme.accent));
        if ui.input(|i| i.pointer.primary_released()) {
            acts.drop = Some((row.clone(), place));
        }
    }

    /// A node's words: read, or with the caret in them. Returns their size.
    #[allow(clippy::too_many_arguments)]
    fn words(&mut self, ui: &mut Ui, row: &Row, part: Part, raw: &str, look: Look, at: Pos2, width: f32, acts: &mut Acts) -> Vec2 {
        let t = self.theme.clone();
        if self.is_editing(row.uid, part) {
            return self.editor(ui, look, at, width, acts);
        }
        let read = text::read(ui, &t, raw, look, width, &|id| self.ws.find(id).map(|k| self.ws.title(k)));
        let size = read.galley.size();
        let id = Id::new(("words", row.uid, part as u8));
        let rect = Rect::from_min_size(at, vec2(width, size.y));
        let r = ui.interact(rect, id, Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, read.galley.text()));
        // A link's own text opens it; the words around it take the caret.
        let on_link = r.hover_pos().and_then(|p| read.link_at(p - at)).is_some();
        if on_link {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            if let Some(target) = read.link_at(p - at) {
                acts.follow = Some(target.clone());
            } else {
                let line = aleph_core::line::Line::new(raw);
                let laid = text::write(ui, &t, &line, "", look, width, look.mono || part == Part::Note);
                acts.edit = Some((row.clone(), part, laid.atom_at(p - at)));
            }
        }
        ui.painter().galley(at, read.galley, look.color);
        size
    }

    fn editor(&mut self, ui: &mut Ui, look: Look, at: Pos2, width: f32, acts: &mut Acts) -> Vec2 {
        let t = self.theme.clone();
        let id = Id::new("editor");
        let Some(e) = &mut self.edit else { return Vec2::ZERO };
        let plain = look.mono || e.part == Part::Note;
        let laid = text::write(ui, &t, &e.line, &e.preedit, look, width, plain);
        if let Some(side) = e.enter.take() {
            let y = if side == Side::Top { 2.0 } else { laid.galley.size().y - 2.0 };
            e.line.place(laid.atom_at(vec2(e.goal.unwrap_or(0.0), y)), false);
        }
        let size = laid.galley.size();
        let rect = Rect::from_min_size(at, vec2(width, size.y.max(look.leading)));
        let r = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Text);
        r.widget_info(|| WidgetInfo::text_edit(true, "", laid.galley.text(), "Editor"));
        if let Some(p) = r.interact_pointer_pos() {
            let atom = laid.atom_at(p - at);
            let extend = ui.input(|i| i.modifiers.shift);
            if r.double_clicked() {
                e.line.move_by(false, true, false);
                e.line.move_by(true, true, true);
            } else if ui.input(|i| i.pointer.primary_pressed()) {
                e.line.place(atom, extend);
            } else if r.dragged() {
                e.line.place(atom, true);
            }
            e.goal = None;
            e.since = ui.input(|i| i.time);
        }
        acts.in_editor |= ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p));
        for band in laid.bands(e.line.selection()) {
            ui.painter().rect_filled(band.translate(at.to_vec2()), 0.0, t.selection);
        }
        ui.painter().galley(at, laid.galley.clone(), look.color);
        let caret = laid.caret(e.line.caret).translate(at.to_vec2());
        // The composed text is drawn before the caret it belongs to.
        let time = ui.input(|i| i.time) - e.since;
        if time % 1.06 < 0.53 {
            let tall = look.size * 1.25;
            let c = caret.center();
            ui.painter().rect_filled(Rect::from_center_size(c, vec2(1.6, tall)), CornerRadius::same(1), t.accent);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.53 - time % 0.53 + 0.01));
        if self.palette.is_none() {
            ui.memory_mut(|m| {
                if !m.has_focus(id) {
                    m.request_focus(id);
                }
                m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true });
            });
            ui.ctx().output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput { rect, cursor_rect: caret, should_interrupt_composition: false });
            });
        }
        if std::mem::take(&mut e.scroll) {
            ui.scroll_to_rect(caret.expand2(vec2(0.0, 40.0)), None);
        }
        e.laid = Some(laid);
        self.caret_at = Some(caret.left_bottom());
        size
    }

    /// The list `@` and `#` open under the caret.
    pub fn offer_list(&mut self, ui: &Ui) {
        let Some((from, list)) = self.offers() else { return };
        let Some(at) = self.caret_at else { return };
        let t = self.theme.clone();
        let picked = self.edit.as_ref().map_or(0, |e| e.pick).min(list.len() - 1);
        let mut take = None;
        egui::Area::new(Id::new("offers")).fixed_pos(at + vec2(-10.0, 6.0)).order(egui::Order::Foreground).constrain(true).show(ui.ctx(), |ui| {
            crate::chrome::card(&t).show(ui, |ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, offer) in list.iter().enumerate() {
                    let (name, hint) = match offer {
                        Offer::Node(k) => (self.ws.title(*k), self.ws.node(*k).parent.map_or(String::new(), |p| self.crumb(p))),
                        Offer::Day(d) => (dates::day_label(*d), "Day".into()),
                        Offer::NewPage(name) => (format!("New node “{name}”"), String::new()),
                        Offer::Tag(tag) => (format!("#{}", tag.replace('_', " ")), String::new()),
                    };
                    if crate::chrome::choice(ui, &t, &name, &hint, i == picked).clicked() {
                        take = Some(offer.clone());
                    }
                }
            });
        });
        if let Some(offer) = take {
            self.take(from, offer);
        }
    }
}

fn link_click(ui: &Ui, read: &text::Read, r: &egui::Response, at: Pos2, acts: &mut Acts) {
    if let Some(target) = r.hover_pos().and_then(|p| read.link_at(p - at)) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if r.clicked() {
            acts.follow = Some(target.clone());
        }
    }
}

fn item_id(item: &Item, n: usize) -> u64 {
    match item {
        Item::Row(r) => r.uid,
        Item::Fields(_, _, uid) => uid ^ 0x5bd1_e995,
        _ => n as u64,
    }
}
