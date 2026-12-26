//! A page as a list of items, and each item drawn. Only the items on screen
//! are laid out; the others stand by the height they had, or a guess.

use crate::app::{Aleph, Offer, Page, Part, Row, Side};
use crate::ask::{Act, Ask, kind_name, rules, say_rule};
use crate::emoji::Label;
use crate::text::{self, Look};
use crate::theme::{self, SMALL};
use aleph_core::clippings::{files_in, is_pdf};
use aleph_core::built::Build as Built;
use aleph_core::inline::Target;
use aleph_core::org::Task;
use aleph_core::fields::{Field, ValuesMode};
use aleph_core::when::{Repeat, When};
use aleph_core::view::{Layout, View};
use aleph_core::line::Atom;
use aleph_core::{Key, Workspace, dates, formula, inline};
use chrono::{Datelike, NaiveDate};
use eframe::egui::text::LayoutJob;
use std::hash::{DefaultHasher, Hash, Hasher};
use eframe::egui::{self, Align2, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

const INDENT: f32 = 24.0;

pub enum Item {
    Title,
    /// The last says whether a formula, or the node itself, sets it.
    Field(Key, usize, u64, Field, bool, Ends),
    Row(Row),
    /// Where a new last row starts.
    Add(Option<Key>, u64, usize),
    DayHead(NaiveDate, Option<Key>),
    /// Where a day's first row is made.
    AddDay(NaiveDate),
    Heading(String),
    /// Over all that names the page's node.
    References,
    /// A group that folds, how many it has, and whether it stands open.
    Fold(String, Option<usize>, u64, bool),
    /// Where the row under it is.
    Path(u64, Vec<(String, Page)>, bool),
    /// A dashed button to add something with.
    More(&'static str, Act),
    /// The rows after it have this value of the field the list is grouped by.
    Group(String, usize),
    Say(String, usize),
    /// A stop of a path, as the row that would keep it.
    Stop(String, usize),
    TagLine(String, usize),
    FieldLine(Key, String, &'static str),
    /// Small buttons: what a page or a list is set to.
    Chips(Vec<(String, Act)>),
    Tabs(u64, usize, Vec<(u64, String)>, u64),
    Cards(usize, Vec<Row>),
    /// The twelve months of a year.
    Year(i32),
    Trashed(Key),
}

/// Whether a field is the first and the last of its box.
#[derive(Clone, Copy)]
pub struct Ends(bool, bool);

#[derive(Clone, Copy, PartialEq)]
pub enum Drop {
    Before,
    After,
    Inside,
}

/// Writes a page's items: its rows as each list's own view has them.
struct Build<'a> {
    app: &'a Aleph,
    ws: &'a Workspace,
    out: Vec<Item>,
}

impl Build<'_> {
    fn fields(&mut self, node: Key, depth: usize, uid: u64) {
        if self.app.has_fields(node) {
            let all = self.ws.shown_fields(node);
            // A page's own can be folded away, and added to.
            if depth == 0 && self.app.page_node() == Some(node) && !all.is_empty() {
                if !self.fold("Properties", None, uid, true) {
                    return;
                }
                self.out.push(Item::More("+ Add field", Act::Ask(Ask::Field(node))));
            }
            let n = all.len();
            self.out.extend(all.into_iter().enumerate().map(|(i, (f, set))| Item::Field(node, depth, uid, f, set, Ends(i == 0, i + 1 == n))));
        }
    }

    /// Starts a group that folds, and says whether it stands open.
    fn fold(&mut self, name: &str, count: Option<usize>, uid: u64, open: bool) -> bool {
        let mut h = DefaultHasher::new();
        ("fold", name, uid).hash(&mut h);
        let id = h.finish();
        let open = self.app.open.contains(&id) != open;
        self.out.push(Item::Fold(name.to_string(), count, id, open));
        open
    }

    /// Rows found elsewhere, each under the way to it.
    fn entries(&mut self, name: &str, keys: Vec<Key>, key: Key, up: u64, open: bool, link: bool) {
        if keys.is_empty() || !self.fold(name, Some(keys.len()), self.app.uid(0, key), open) {
            return;
        }
        for (i, k) in keys.into_iter().take(200).enumerate() {
            let way: Vec<(String, Page)> = self.ws.path_to(k).into_iter().filter(|p| !self.ws.title(*p).is_empty()).map(|p| (self.app.named(p), self.app.crumb_page(p))).collect();
            let row = self.line(k, up, 0, true, &View::default());
            if !way.is_empty() {
                self.out.push(Item::Path(row.uid, way, i > 0));
            }
            self.row(row, &mut vec![]);
            if link {
                self.out.push(Item::Chips(vec![("Link".into(), Act::LinkMention(k, key))]));
            }
        }
    }

    /// A node's own rows.
    fn list(&mut self, parent: Key, up: u64, depth: usize, above: &mut Vec<Key>) {
        let view = self.ws.view(parent);
        self.viewed(parent, self.ws.rows(parent).collect(), &view, up, depth, false, above);
    }

    #[allow(clippy::too_many_arguments)]
    fn viewed(&mut self, list: Key, rows: Vec<Key>, view: &View, up: u64, depth: usize, found: bool, above: &mut Vec<Key>) {
        let groups = match self.ws.in_view(list, rows.clone(), view) {
            Ok(g) => g,
            Err(what) => {
                self.cannot(&what, depth);
                vec![(None, rows)]
            }
        };
        match view.layout {
            Layout::Tabs => {
                let all: Vec<(u64, Key)> = groups.into_iter().flat_map(|g| g.1).map(|k| (self.app.uid(up, k), k)).collect();
                let Some(first) = all.first() else { return };
                let (uid, key) = *all.iter().find(|t| self.app.chosen.get(&up) == Some(&t.0)).unwrap_or(first);
                self.out.push(Item::Tabs(up, depth, all.iter().map(|(u, k)| (*u, self.ws.title(*k))).collect(), uid));
                let node = self.ws.shown(key);
                if !above.contains(&node) {
                    above.push(node);
                    self.fields(node, depth, uid);
                    self.list(node, uid, depth, above);
                    self.out.push(Item::Add(Some(node), uid, depth));
                    above.pop();
                }
            }
            Layout::Cards => {
                for (label, rows) in groups {
                    self.out.extend(label.map(|l| Item::Group(l, depth)));
                    let cards = rows.into_iter().map(|k| self.line(k, up, depth, found, view)).collect();
                    self.out.push(Item::Cards(depth, cards));
                }
            }
            Layout::Outline | Layout::Document => {
                let mut seen = vec![];
                for (label, rows) in groups {
                    self.out.extend(label.map(|l| Item::Group(l, depth)));
                    for k in rows {
                        let mut row = self.line(k, up, depth, found, view);
                        // A node named twice in one list is two rows.
                        while seen.contains(&row.uid) {
                            row.uid = row.uid.wrapping_add(1);
                        }
                        seen.push(row.uid);
                        self.row(row, above);
                    }
                }
            }
        }
    }

    fn line(&self, key: Key, up: u64, depth: usize, found: bool, view: &View) -> Row {
        let ws = self.ws;
        let node = ws.shown(key);
        let mut beside = String::new();
        let shown = view.shown_fields();
        if !shown.is_empty() {
            let held = ws.shown_fields(node);
            for id in &shown {
                for v in held.iter().filter(|(f, _)| f.def.as_ref() == Some(id)).flat_map(|(f, _)| &f.values) {
                    beside += &format!("{}{}", if beside.is_empty() { "" } else { "  ·  " }, ws.value_label(v));
                }
            }
        }
        if view.show_path {
            let path: Vec<String> = ws.path_to(key).into_iter().map(|k| self.app.crumb(k)).collect();
            beside += &format!("{}{}", if beside.is_empty() { "" } else { "  ·  " }, path.join(" / "));
        }
        Row { uid: self.app.uid(up, key), key, node, depth, up, found, doc: view.layout == Layout::Document, beside }
    }

    fn row(&mut self, row: Row, above: &mut Vec<Key>) {
        let (node, uid, depth) = (row.node, row.uid, row.depth + 1);
        // A document reads whole: its rows are open but for the ones closed by hand.
        let open = self.app.open.contains(&uid) != row.doc;
        self.out.push(Item::Row(row));
        // A node placed inside itself opens once.
        if !open || above.contains(&node) || above.len() > 60 {
            return;
        }
        above.push(node);
        self.fields(node, depth, uid);
        if self.ws.block(node).is_search() {
            self.search(node, uid, depth, above);
        }
        self.list(node, uid, depth, above);
        self.items_of(node, uid, depth, above);
        above.pop();
    }

    /// The items of the list a formula comes to: its nodes as rows, its values as they read.
    fn items_of(&mut self, node: Key, uid: u64, depth: usize, above: &mut Vec<Key>) {
        const MOST: usize = 50;
        let Some(list) = self.app.formula_list(node) else { return };
        match &list.nodes {
            Some(nodes) => {
                for k in nodes.iter().take(MOST) {
                    let row = self.line(*k, uid ^ 2, depth, true, &View::default());
                    self.row(row, above);
                }
            }
            None => self.out.extend(list.items.iter().take(MOST).map(|v| Item::Say(v.show(), depth))),
        }
        if list.items.len() > MOST {
            self.out.push(Item::Say(format!("And {} more.", list.items.len() - MOST), depth));
        }
    }

    /// What a search node finds, as its view has it.
    fn search(&mut self, node: Key, uid: u64, depth: usize, above: &mut Vec<Key>) {
        match self.app.results(node) {
            Ok(hits) => {
                let view = self.ws.view(node);
                self.viewed(node, hits, &view, uid ^ 1, depth, true, above);
            }
            Err(what) => self.cannot(&what, depth),
        }
    }

    /// Says why a search shows nothing: its model isn't here yet, or is still answering.
    fn cannot(&mut self, what: &str, depth: usize) {
        if what != "a search by meaning" {
            return self.out.push(Item::Say(format!("This uses {what}, which isn't built here yet, so nothing is shown for it."), depth));
        }
        match &self.app.index {
            Some(i) if i.is_there() => self.out.push(Item::Say("Looking for what is near in meaning…".into(), depth)),
            Some(_) => {
                self.out.push(Item::Say(format!("A search by meaning needs a model on this computer. It is {} MB, and nothing you write leaves the computer.", crate::meaning::SIZE / 1_000_000), depth));
                self.out.push(Item::Chips(vec![("Get the model".into(), Act::FetchModel)]));
            }
            None => self.out.push(Item::Say("Search by meaning isn't running.".into(), depth)),
        }
    }

    fn found(&mut self, name: &str, keys: Vec<Key>) {
        if !keys.is_empty() {
            self.out.push(Item::Heading(name.to_string()));
            self.flat(keys, 3);
        }
    }

    /// What names the node of a page: by a field, in a text, or with no link yet.
    fn referring(&mut self, key: Key) {
        let (named, mentions) = self.ws.referring(key);
        let mut unlinked = self.app.unlinked(key);
        unlinked.truncate(50);
        if named.is_empty() && mentions.is_empty() && unlinked.is_empty() {
            return;
        }
        self.out.push(Item::References);
        for (name, keys) in named {
            self.entries(&name, keys, key, 3, true, false);
        }
        self.entries("Mentioned in", mentions, key, 3, true, false);
        self.entries("Unlinked mentions", unlinked, key, 5, false, true);
    }

    /// The ways between two nodes, each a group of rows with what to do with it. `trail` is the kept one asked again.
    fn answer(&mut self, trail: Option<Key>) {
        let Some(q) = &self.app.trail else { return };
        if let Some(note) = &q.note {
            self.out.push(Item::Say(note.clone(), 0));
        }
        let Some(paths) = &q.paths else {
            return self.out.push(Item::Say("Finding the ways…".into(), 0));
        };
        let kept = trail.and_then(|k| self.ws.trail(k)).map(|t| t.stops);
        for p in paths {
            self.way(p, trail, kept.as_deref(), 0);
            if p.alike.is_empty() {
                continue;
            }
            let open = q.unfolded.contains(&p.stops);
            self.out.push(Item::Chips(vec![(if open { "Fold those like it".into() } else { format!("And {} more like it", p.alike.len()) }, Act::TrailFold(p.stops.clone()))]));
            if open {
                p.alike.iter().for_each(|a| self.way(a, trail, kept.as_deref(), 1));
            }
        }
    }

    fn way(&mut self, p: &aleph_core::trails::Path, trail: Option<Key>, kept: Option<&[Key]>, depth: usize) {
        if p.stops.iter().any(|k| self.ws.get(*k).is_none()) {
            return;
        }
        let q = self.app.trail.as_ref();
        let is_kept = kept == Some(&p.stops);
        let by = match p.by_meaning() {
            0 => String::new(),
            n => format!(" · {n} by meaning"),
        };
        self.out.push(Item::Group(format!("{} stops{by}{}", p.stops.len(), if is_kept { " · kept" } else { "" }), depth));
        self.out.extend(self.ws.trail_rows(p).into_iter().map(|r| Item::Stop(r, depth)));
        let away = ("Dismiss".to_string(), Act::TrailAway(p.stops.clone()));
        let keep = ("Keep".to_string(), Act::TrailKeep(p.stops.clone(), trail));
        match q.filter(|_| trail.is_none()).and_then(|q| self.ws.kept_trail(&q.from, &q.to, &p.stops)) {
            _ if is_kept => {}
            Some(k) => self.out.push(Item::Chips(vec![("Kept: open it".into(), Act::Node(k))])),
            None => self.out.push(Item::Chips(vec![keep, away])),
        }
    }

    fn flat(&mut self, keys: Vec<Key>, up: u64) {
        for k in keys {
            let row = self.line(k, up, 0, true, &View::default());
            self.row(row, &mut vec![]);
        }
    }

    /// What the list of `key` is set to, when it is set to anything.
    fn view_chips(&mut self, key: Key) {
        let v = self.ws.view(key);
        let mut chips = vec![];
        let is_search = self.ws.block(key).is_search();
        let (any, list) = rules(self.app.filter(key).as_ref());
        let with = |rest: Vec<serde_json::Value>, any: bool| Act::Filter(key, crate::ask::filter_with(any, rest));
        for (i, r) in list.iter().enumerate() {
            let mut rest = list.clone();
            rest.remove(i);
            chips.push((format!("{}  ×", say_rule(self.ws, r)), with(rest, any)));
        }
        if list.len() > 1 {
            chips.push((if any { "Any of these" } else { "All of these" }.into(), with(list.clone(), !any)));
        }
        if is_search || !list.is_empty() {
            chips.push(("+ Rule".into(), Act::Ask(Ask::Rule(key))));
        }
        if let Some((by, desc)) = &v.sort {
            chips.push((format!("By {}", self.app.sort_name(by, *desc)), Act::Ask(Ask::Sort(key))));
        }
        if let Some(d) = v.group.as_ref().and_then(|g| self.ws.definition(g)) {
            chips.push((format!("Grouped by {}", d.name), Act::Ask(Ask::Group(key))));
        }
        if v.hide_done {
            chips.push(("Done is hidden  ×".into(), Act::View(key, View { hide_done: false, ..v.clone() })));
        }
        if v != View::default() || is_search {
            chips.push(("View…".into(), Act::Ask(Ask::View(key))));
        }
        if !chips.is_empty() {
            self.out.push(Item::Chips(chips));
        }
    }

    fn tag_page(&mut self, tag: &str) {
        let ws = self.ws;
        let key = ws.tag_node(tag);
        if let Some(k) = key {
            let tasks = ws.setting(k, "TASK").as_deref() == Some("on");
            let extends = ws.setting(k, "EXTENDS").map_or("Extends nothing".into(), |e| format!("Extends #{e}"));
            self.out.push(Item::Chips(vec![
                (format!("Color: {}", ws.tag_color(tag).unwrap_or_else(|| "by its name".into())), Act::Ask(Ask::TagColor(tag.into()))),
                (extends, Act::Ask(Ask::TagExtends(tag.into()))),
                (ws.setting(k, "CHILDREN").map_or("Children take no tag".into(), |c| format!("Children take #{c}")), Act::Ask(Ask::TagChildren(tag.into()))),
                (if tasks { "Makes tasks" } else { "Makes no tasks" }.into(), Act::TagTask(tag.into())),
                ("Template".into(), Act::Template(tag.into())),
                (if ws.setting(k, "TEXT_BY").as_deref() == Some("formula") { "Text: by a formula" } else { "Text: as typed" }.into(), Act::TagText(tag.into())),
                ("Rename…".into(), Act::Ask(Ask::TagName(tag.into()))),
                ("Replace…".into(), Act::Ask(Ask::TagInstead(tag.into()))),
                ("View…".into(), Act::Ask(Ask::View(k))),
            ]));
            let own = ws.own_tag_fields(tag);
            let mut chips: Vec<(String, Act)> = ws.tag_fields(tag).into_iter().filter_map(|id| Some((id.clone(), ws.definition(&id)?))).map(|(id, d)| (if own.contains(&id) { d.name } else { format!("{} (from what it extends)", d.name) }, Act::Node(d.key))).collect();
            chips.push(("+ Field".into(), Act::Ask(Ask::TagField(tag.into()))));
            self.out.push(Item::Chips(chips));
            if ws.setting(k, "TEXT_BY").as_deref() == Some("formula")
                && let Some(f) = ws.tag_formula(k)
            {
                let row = self.line(f, 6, 0, false, &View::default());
                self.row(row, &mut vec![]);
            }
        }
        let mut all: Vec<Key> = ws.extended_by(tag).iter().flat_map(|t| ws.tagged(t)).collect();
        all.sort();
        all.dedup();
        match key {
            Some(k) => self.viewed(k, all, &ws.view(k), 2, 0, true, &mut vec![]),
            None => self.flat(all, 2),
        }
    }

    fn node_page(&mut self, key: Key) {
        let ws = self.ws;
        let up = self.app.uid(0, key);
        if let Some(d) = ws.id(key).and_then(|id| ws.definition(id)) {
            let multi = if d.multi { "nil" } else { "true" };
            self.out.push(Item::Chips(vec![
                (format!("Holds: {}", if kind_name(&d.kind, d.values).is_empty() { "anything" } else { kind_name(&d.kind, d.values) }), Act::Ask(Ask::Kind(key))),
                (if d.multi { "Several values" } else { "One value" }.into(), Act::Setting(key, "MULTI", Some(multi.replace("nil", "false")))),
                (if d.part_of { "What holds it is part of its value" } else { "Not a part-of field" }.into(), Act::Setting(key, "PART_OF", (!d.part_of).then(|| "t".into()))),
            ]));
            if let Some(list) = ws.node(key).children.iter().copied().find(|k| ws.block(*k).kind.as_deref() == Some("options")) {
                self.out.push(Item::Heading("Options".into()));
                self.list(list, self.app.uid(up, list), 0, &mut vec![key]);
                self.out.push(Item::Add(Some(list), self.app.uid(up, list), 0));
            }
            let holders = ws.keys().filter(|k| ws.own_fields(*k).iter().any(|f| f.def.as_ref() == Some(&d.id))).take(200).collect();
            return self.found("Set on", holders);
        }
        self.fields(key, 0, up);
        self.view_chips(key);
        if ws.block(key).is_search() {
            self.search(key, up, 0, &mut vec![key]);
        }
        self.list(key, up, 0, &mut vec![key]);
        self.items_of(key, up, 0, &mut vec![key]);
        if ws.view(key).layout != Layout::Tabs || ws.rows(key).next().is_none() {
            self.out.push(Item::Add(Some(key), up, 0));
        }
        if ws.trail(key).is_some() {
            let again = self.app.trail_again == Some(key);
            self.out.push(Item::Chips(vec![(if again { "Hide the other ways" } else { "Answer again" }.into(), Act::TrailAgain(key))]));
            if again {
                self.answer(Some(key));
            }
        }
        self.referring(key);
        // What is near is known of the nodes as they are now.
        if let Some(near) = ws.id(key).filter(|_| !self.app.looking).and_then(|id| self.app.near.get(id)) {
            self.found("Related", ws.related(key, near));
        }
    }
}

pub fn items(app: &Aleph) -> Vec<Item> {
    let ws = &app.ws;
    let mut b = Build { app, ws, out: vec![Item::Title] };
    match &app.page {
        Page::Node(key) => b.node_page(*key),
        Page::Day(date) => {
            let day = ws.day(*date);
            let up = day.map_or(0, |k| app.uid(0, k));
            if let Some(k) = day {
                b.fields(k, 0, up);
                b.view_chips(k);
                b.list(k, up, 0, &mut vec![k]);
            }
            b.out.push(Item::Add(day, up, 0));
            if let Some(k) = day {
                b.referring(k);
            }
        }
        Page::Calendar => {
            let mut days: Vec<(NaiveDate, Option<Key>)> = ws.days().into_iter().map(|(d, k)| (d, Some(k))).collect();
            if app.continuous {
                let asked = app.to_day.map(|d| d.0);
                for d in dates::today().iter_days().take(8).chain(asked) {
                    if !days.iter().any(|x| x.0 == d) {
                        days.push((d, None));
                    }
                }
                days.sort_by_key(|d| std::cmp::Reverse(d.0));
            }
            for (date, key) in days {
                b.out.push(Item::DayHead(date, key));
                if let Some(key) = key {
                    b.fields(key, 0, app.uid(0, key));
                    b.list(key, app.uid(0, key), 0, &mut vec![key]);
                }
                if app.continuous {
                    b.out.push(Item::AddDay(date));
                }
            }
        }
        Page::Month(m) => {
            if let Some(k) = app.page_node() {
                b.fields(k, 0, app.uid(0, k));
            }
            for (date, key) in ws.days().into_iter().rev().filter(|(d, _)| (d.year(), d.month()) == (m.year(), m.month())) {
                b.out.push(Item::DayHead(date, Some(key)));
                b.fields(key, 0, app.uid(0, key));
                b.list(key, app.uid(0, key), 0, &mut vec![key]);
            }
            if b.out.len() == 1 {
                b.out.push(Item::Say("No day of this month holds anything yet.".into(), 0));
            }
        }
        Page::Year(y) => {
            if let Some(k) = app.page_node() {
                b.fields(k, 0, app.uid(0, k));
            }
            b.out.push(Item::Year(*y));
        }
        Page::Library => b.flat(ws.library(), 1),
        Page::Tags => b.out.extend(app.all_tags().into_iter().map(|t| Item::TagLine(t.clone(), ws.tagged(&t).len()))),
        Page::Tag(tag) => b.tag_page(tag),
        Page::Fields => b.out.extend(ws.definitions().into_iter().map(|d| Item::FieldLine(d.key, d.name, kind_name(&d.kind, d.values)))),
        Page::Trash => {
            let all = ws.trash();
            if all.is_empty() {
                b.out.push(Item::Say("Nothing is in the Trash.".into(), 0));
            } else {
                b.out.push(Item::Chips(vec![("Empty the Trash".into(), Act::EmptyTrash)]));
                b.out.extend(all.into_iter().map(Item::Trashed));
            }
        }
        Page::Connect(from, _) => {
            if let Some(k) = ws.find(from) {
                b.out.push(Item::Chips(vec![("Connect to another…".into(), Act::Ask(Ask::Connect(k)))]));
            }
            b.answer(None);
        }
        Page::Graph | Page::Map => {}
    }
    b.out
}

/// Where the pointer let go or pressed, kept until the list is drawn whole.
#[derive(Default)]
struct Acts {
    toggle: Option<u64>,
    open: Option<Key>,
    page: Option<Page>,
    follow: Option<Target>,
    edit: Option<(Row, Part, (usize, bool))>,
    tick: Option<Key>,
    drop: Option<(Row, Drop)>,
    add: Option<(Option<Key>, u64, usize)>,
    day: Option<NaiveDate>,
    act: Option<(Act, Pos2)>,
    menu: Option<(Row, Pos2)>,
    /// The link the menu was asked on.
    on_link: Option<usize>,
    picture: Option<std::path::PathBuf>,
    /// A PDF to read: the row it is in, its path, and the clipping to open it at.
    pdf: Option<(Key, String, Option<Key>)>,
    choose: Option<(u64, bool)>,
    tab: Option<(u64, u64)>,
    in_editor: bool,
    dragging: bool,
    style: Option<&'static str>,
}

impl Aleph {
    /// The draft's one row, as any row is drawn, with what leads elsewhere left out. Its height.
    pub fn draft_row(&mut self, ui: &mut Ui, row: &Row, at: Pos2, width: f32) -> f32 {
        let mut acts = Acts::default();
        let h = self.draw_row(ui, row, at, width, &mut acts);
        let acts = Acts { open: None, page: None, follow: None, picture: None, pdf: None, toggle: None, drop: None, choose: None, ..acts };
        self.act(ui, acts, false);
        self.drag = None;
        h
    }

    pub fn outline(&mut self, ui: &mut Ui) {
        let items = items(self);
        self.rows = items.iter().filter_map(|i| if let Item::Row(r) = i { Some(r.clone()) } else { None }).collect();
        self.caret_at = None;
        let mut acts = Acts::default();
        let mut area = egui::ScrollArea::vertical().auto_shrink(false).id_salt(("page", self.at_side));
        if std::mem::take(&mut self.scroll_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        let to = self.scroll_to.take();
        area.show_viewport(ui, |ui, view| {
            let full = ui.max_rect();
            let width = self.column.min(full.width() - 64.0).max(160.0);
            let left = full.left() + ((full.width() - width) / 2.0).max(32.0);
            let top = full.top();
            // Room for the first line and the last to stand in the middle.
            let room = if self.writing { view.height() * 0.45 } else { 20.0 };
            let under = if self.continuous && self.page == Page::Calendar { view.height() - 60.0 } else { room.max(80.0) };
            let mut y = room;
            for (n, item) in items.iter().enumerate() {
                let id = (item_id(item, n) ^ u64::from(self.at_side) << 63, width as u32);
                let guess = match item {
                    Item::Title => 48.0,
                    Item::DayHead(..) | Item::Heading(_) => 50.0,
                    Item::Cards(..) => 260.0,
                    _ => 27.5,
                };
                let known = self.heights.get(&id).copied();
                let h = known.unwrap_or(guess);
                if to.is_some() && matches!(item, Item::Row(r) if Some(r.uid) == to) {
                    ui.scroll_to_rect(Rect::from_min_size(pos2(left, top + y), vec2(width, h)), None);
                }
                if matches!((item, self.to_day), (Item::DayHead(d, _), Some((to, _))) if *d == to) {
                    let r = Rect::from_min_size(pos2(left, top + y), vec2(width, h));
                    ui.scroll_to_rect_animation(r, Some(egui::Align::Min), egui::style::ScrollAnimation::none());
                }
                let editing = matches!((item, &self.edit), (Item::Row(r), Some(e)) if e.row.uid == r.uid && e.scroll);
                if editing || (y + h >= view.top() - 100.0 && y <= view.bottom() + 100.0) {
                    let ink = ui.opacity();
                    let lit = match (item, &self.edit) {
                        (_, None) => true,
                        (Item::Row(r), Some(e)) => e.row.uid == r.uid,
                        (Item::Title, Some(e)) => self.title_key().is_some_and(|k| e.row.node == k),
                        _ => false,
                    };
                    // Writing mode keeps the caret's row in full ink and the others back.
                    if self.writing && !lit && self.drag.is_none() {
                        ui.set_opacity(ink * 0.35);
                    }
                    let real = self.item(ui, item, pos2(left, top + y), width, &mut acts);
                    ui.set_opacity(ink);
                    if known != Some(real) {
                        self.heights.insert(id, real);
                        ui.ctx().request_repaint();
                    }
                    y += real;
                } else {
                    y += h;
                }
            }
            ui.allocate_rect(Rect::from_min_size(full.min, vec2(full.width(), y + under)), Sense::hover());
        });
        if let Some((d, n)) = self.to_day {
            self.to_day = (n > 1).then_some((d, n - 1));
            ui.ctx().request_repaint();
        }
        let pressed = ui.input(|i| i.pointer.primary_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| ui.max_rect().contains(p));
        self.act(ui, acts, pressed);
    }

    fn act(&mut self, ui: &Ui, acts: Acts, pressed: bool) {
        if self.looking {
            // A version is only looked at: its rows open and shut, and a link leads to the node as it is now.
            if let Some((list, uid)) = acts.tab {
                self.chosen.insert(list, uid);
            }
            if let Some(uid) = acts.toggle {
                self.toggle(uid);
            }
            let to = match (acts.open, acts.follow) {
                (Some(k), _) => self.ws.id(k).map(str::to_string),
                (_, Some(Target::Node(id))) => Some(id),
                (_, Some(other)) => return self.follow(&other, ui.ctx()),
                _ => None,
            };
            self.went = to;
            return;
        }
        if let Some((row, part, (caret, upstream))) = acts.edit {
            self.edit_row(&row, part, caret);
            if let Some(e) = &mut self.edit {
                e.upstream = upstream.then_some(e.line.caret);
                e.dragging = acts.dragging;
            }
        } else if pressed && !acts.in_editor && !self.spell.is_offering() && self.offers().is_none() && self.asking.is_none() {
            self.end_edit();
            if acts.choose.is_none() && self.drag.is_none() {
                self.selected.clear();
            }
        }
        if let Some((uid, extend)) = acts.choose {
            self.end_edit();
            if extend {
                self.select(uid, true);
            } else if let Some(i) = self.selected.iter().position(|u| *u == uid) {
                self.selected.remove(i);
            } else {
                self.selected.push(uid);
                (self.anchor, self.head) = (Some(uid), Some(uid));
            }
        }
        if let Some(id) = acts.style {
            self.run(id, ui.ctx());
        }
        if let Some((list, uid)) = acts.tab {
            self.chosen.insert(list, uid);
        }
        if let Some((row, at)) = acts.menu {
            // The menu of one of several chosen is all of theirs.
            self.menu = (!self.selected.contains(&row.uid)).then_some(row);
            self.asking_at = Some(at);
            self.asked_now = true;
            self.on_link = acts.on_link;
            self.ask(Ask::Menu);
        }
        if let Some((act, at)) = acts.act {
            self.asking_at = Some(at);
            self.asked_now = matches!(act, Act::Ask(_));
            self.act_on(act, ui.ctx());
        }
        if let Some((host, path, at)) = acts.pdf {
            self.read_pdf(host, &path, at, ui.ctx());
        }
        if let Some(path) = acts.picture {
            self.view_picture(ui.ctx(), path);
        }
        if let Some(uid) = acts.toggle {
            self.toggle(uid);
        }
        if let Some(node) = acts.tick {
            self.tick_task(node, false);
        }
        if let Some((parent, up, depth)) = acts.add {
            let parent = match (parent, &self.page) {
                (Some(k), _) => k,
                (None, _) if acts.day.is_some() => self.ws.ensure_day(acts.day.unwrap_or_default()),
                (None, Page::Day(d)) => {
                    let d = *d;
                    self.ws.ensure_day(d)
                }
                _ => return,
            };
            let new = self.ws.new_row(parent, usize::MAX, "");
            self.done(None);
            let up = if up == 0 || acts.day.is_some() { self.uid(0, parent) } else { up };
            let uid = self.uid(up, new);
            self.edit_row(&Row { uid, key: new, node: new, depth, up, found: false, doc: false, beside: String::new() }, Part::Text, 0);
        }
        if let Some((row, place)) = acts.drop {
            self.drop_row(&row, place, ui.input(|i| i.modifiers.alt));
        }
        // A link opens in the other pane with Shift, and in a new tab with Ctrl.
        let m = ui.input(|i| i.modifiers);
        if let Some(Target::Node(id)) = &acts.follow
            && (m.shift || m.command)
            && let Some(k) = self.ws.find(id)
        {
            let page = self.page_of(k);
            return match (m.shift, self.at_side) {
                (false, _) => self.new_tab(page),
                (true, true) => self.open_in_main(page),
                (true, false) => self.open_to_side(page),
            };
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
            Item::Field(node, depth, uid, field, set, ends) => self.field(ui, *node, *uid, (field, *set), *ends, at + vec2(*depth as f32 * INDENT + 6.0, 0.0), at.x + width + 13.0, acts),
            Item::References => {
                ui.painter().line_segment([at + vec2(0.0, 32.0), at + vec2(width + 13.0, 32.0)], Stroke::new(1.0, t.rule));
                let f = egui::TextFormat { extra_letter_spacing: 0.4, ..egui::TextFormat::simple(theme::semibold(12.0), t.muted) };
                let g = ui.painter().layout_job(egui::text::LayoutJob::single_section("REFERENCES".into(), f));
                ui.painter().galley(at + vec2(0.0, 57.0 - g.size().y / 2.0), g, t.muted);
                77.0
            }
            Item::Fold(name, count, uid, open) => {
                let c = at + vec2(10.0, 17.0);
                let g = ui.painter().layout_no_wrap(name.clone(), theme::semibold(12.0), t.muted);
                let n = count.map(|n| ui.painter().layout_no_wrap(format!("({n})"), FontId::proportional(12.0), t.rule_strong));
                let r = ui.interact(Rect::from_min_size(pos2(at.x, at.y + 5.0), vec2(26.0 + g.size().x + n.as_ref().map_or(0.0, |n| n.size().x + 5.0), 24.0)), Id::new(("fold", uid)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, name));
                let sign = if *open { crate::icons::CHEVRON_DOWN_12 } else { crate::icons::CHEVRON_RIGHT_12 };
                crate::icons::paint(ui.painter(), sign, c, 12.0, if r.hovered() { t.muted } else { t.faint });
                let x = at.x + 21.0;
                let end = x + g.size().x + 5.0;
                ui.painter().galley(pos2(x, c.y - g.size().y / 2.0), g, t.muted);
                if let Some(n) = n {
                    ui.painter().galley(pos2(end, c.y - n.size().y / 2.0), n, t.rule_strong);
                }
                if r.clicked() {
                    acts.toggle = Some(*uid);
                }
                31.0
            }
            Item::Path(uid, way, gap) => {
                let top = if *gap { 6.0 } else { 0.0 };
                self.crumbs(ui, at + vec2(INDENT, top - 3.0), width - INDENT, way.clone(), (*uid, SMALL), acts);
                top + 18.0
            }
            Item::More(name, act) => {
                let g = ui.painter().layout_no_wrap((*name).into(), FontId::proportional(12.0), t.muted);
                let rect = Rect::from_min_size(at + vec2(6.5, 0.5), vec2(g.size().x + 22.0, 21.0));
                let r = ui.interact(rect, Id::new(("more", name, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, *name));
                let ink = if r.hovered() { t.accent } else { t.muted };
                // Its outline is a stadium, walked round for the dashes.
                let (a, b, k) = (rect.left_center() + vec2(10.5, 0.0), rect.right_center() - vec2(10.5, 0.0), 10.5);
                let arc = |c: Pos2, from: f32| (0..=12).map(move |i| c + k * Vec2::angled(from + i as f32 / 12.0 * std::f32::consts::PI));
                let mut way: Vec<Pos2> = arc(b, -std::f32::consts::FRAC_PI_2).chain(arc(a, std::f32::consts::FRAC_PI_2)).collect();
                way.push(way[0]);
                ui.painter().extend(egui::Shape::dashed_line(&way, Stroke::new(1.0, if r.hovered() { t.accent } else { t.rule_strong }), 3.0, 2.5));
                ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
                if r.clicked() {
                    acts.act = Some((act.clone(), rect.left_bottom()));
                }
                30.0
            }
            Item::Add(parent, up, depth) => {
                let at = at + vec2(*depth as f32 * INDENT, 0.0);
                let rect = Rect::from_min_size(at, vec2(width - *depth as f32 * INDENT, 27.5));
                let r = ui.interact(rect, Id::new(("add", up, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::Text);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New node"));
                let c = at + vec2(10.0, 13.75);
                let s = Stroke::new(1.3, if r.hovered() { t.accent } else { t.ghost });
                ui.painter().line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], s);
                ui.painter().line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 4.0)], s);
                if r.clicked() {
                    acts.add = Some((*parent, *up, *depth));
                }
                27.5
            }
            Item::Group(name, depth) => {
                ui.painter().text(at + vec2(*depth as f32 * INDENT + 6.0, 12.0), Align2::LEFT_TOP, name, theme::semibold(13.0), t.muted);
                34.0
            }
            Item::Chips(chips) => self.chips(ui, chips, at + vec2(0.0, 2.0), width, acts) + 10.0,
            Item::FieldLine(key, name, kind) => {
                let rect = Rect::from_min_size(at, vec2(width, 27.5));
                let r = ui.interact(rect, Id::new(("field line", key, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, name));
                if r.hovered() {
                    ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 5.0, t.hover);
                }
                self.field_mark(ui, Some(key), rect.left_center() + vec2(10.0, 0.0));
                ui.painter().text(rect.left_center() + vec2(INDENT, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(theme::BODY), t.ink);
                ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, *kind, FontId::proportional(SMALL), t.faint);
                if r.clicked() {
                    acts.open = Some(*key);
                }
                27.5
            }
            Item::Year(y) => {
                let (h, to) = self.year(ui, *y, at + vec2(0.0, 8.0), width);
                acts.page = to.or(acts.page.take());
                h
            }
            Item::Tabs(list, depth, tabs, on) => {
                let (left, mut x, mut y) = (at.x + *depth as f32 * INDENT, at.x + *depth as f32 * INDENT, at.y + 2.0);
                for (uid, name) in tabs {
                    let short: String = if name.chars().count() > 30 { name.chars().take(29).chain(['…']).collect() } else { name.clone() };
                    let on = uid == on;
                    let g = ui.painter().layout_no_wrap(short, if on { theme::semibold(14.0) } else { FontId::proportional(14.0) }, if on { t.ink } else { t.muted });
                    if x + g.size().x + 20.0 > at.x + width && x > left {
                        (x, y) = (left, y + 32.0);
                    }
                    let rect = Rect::from_min_size(pos2(x, y), vec2(g.size().x + 20.0, 30.0));
                    let r = ui.interact(rect, Id::new(("tab", list, uid, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name));
                    let line = if on { t.accent } else if r.hovered() { t.ghost } else { t.rule };
                    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(if on { 2.0 } else { 1.0 }, line));
                    ui.painter().galley(rect.min + vec2(10.0, 6.0), g, t.ink);
                    if r.clicked() {
                        acts.tab = Some((*list, *uid));
                    }
                    x = rect.right();
                }
                y - at.y + 40.0
            }
            Item::Cards(depth, rows) => self.cards(ui, rows, at + vec2(*depth as f32 * INDENT, 4.0), width - *depth as f32 * INDENT, acts) + 8.0,
            Item::Trashed(key) => {
                let name = Some(self.ws.title(*key)).filter(|n| !n.is_empty()).unwrap_or_else(|| "A node with no text".into());
                let g = ui.painter().layout(name, FontId::proportional(theme::BODY), t.ink, width - 210.0);
                let h = g.size().y;
                ui.painter().galley(at + vec2(0.0, 4.0), g, t.ink);
                let from: Vec<String> = self.ws.repeated(*key, "TRASHED_FROM").iter().map(|l| inline::plain(l)).collect();
                let when = self.ws.setting(*key, "TRASHED").and_then(|w| dates::read_moment(&dates::created_order(Some(&w), None))).map_or(String::new(), |w| dates::day_label(w.date()));
                let g = ui.painter().layout(format!("From {}  ·  {when}", from.join(", ")), FontId::proportional(SMALL), t.faint, width - 210.0);
                let h = h + g.size().y;
                ui.painter().galley(at + vec2(0.0, h - g.size().y + 6.0), g, t.faint);
                self.chips(ui, &[("Put back".into(), Act::Restore(*key)), ("Delete for good".into(), Act::Gone(*key))], at + vec2(width - 200.0, 4.0), 210.0, acts);
                h + 16.0
            }
            Item::AddDay(d) => {
                let up = self.ws.day(*d).map_or(d.to_epoch_days() as u64, |k| self.uid(0, k));
                let had = acts.add.is_some();
                let h = self.item(ui, &Item::Add(self.ws.day(*d), up, 0), at, width, acts);
                if !had && acts.add.is_some() {
                    acts.day = Some(*d);
                }
                h
            }
            Item::DayHead(date, _) => {
                let r = ui.painter().text(at + vec2(0.0, 20.0), Align2::LEFT_TOP, dates::day_label(*date), theme::title(21.0), t.ink);
                let r = ui.interact(r, Id::new(("day", date, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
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
            Item::Stop(raw, depth) => {
                let at = at + vec2(*depth as f32 * INDENT, 0.0);
                let look = Look::body(&t);
                ui.painter().circle_filled(at + vec2(10.0, 13.75), 2.0, t.ghost);
                let origin = at + vec2(22.0, 3.0);
                let read = text::read(ui, &t, raw, look, width - *depth as f32 * INDENT - 22.0, &|id| self.link_names(id));
                let size = read.galley.size();
                let r = ui.interact(Rect::from_min_size(origin, size), Id::new(("stop", raw, at.y as i32, self.at_side)), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, read.galley.text()));
                if r.hover_pos().and_then(|p| read.link_at(p - origin)).is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if r.clicked() {
                    acts.follow = r.interact_pointer_pos().and_then(|p| read.link_at(p - origin)).cloned();
                }
                read.paint(ui, origin, look.color);
                size.y + 6.0
            }
            Item::TagLine(tag, count) => {
                let rect = Rect::from_min_size(at, vec2(width, 27.5));
                let r = ui.interact(rect, Id::new(("tag line", tag, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, format!("#{tag}")));
                if r.hovered() {
                    ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 5.0, t.hover);
                }
                let c = rect.left_center() + vec2(10.0, 0.0);
                let (own, ink) = t.tag_colors(tag, self.ws.tag_color(tag).as_deref());
                ui.painter().circle_filled(c, 8.0, own.gamma_multiply(0.25));
                crate::icons::paint(ui.painter(), crate::icons::TAG_16, c, 10.0, ink);
                ui.painter().text(rect.left_center() + vec2(INDENT, 0.0), Align2::LEFT_CENTER, tag.replace('_', " "), FontId::proportional(theme::BODY), t.ink);
                ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(SMALL), t.faint);
                if r.clicked() {
                    acts.page = Some(Page::Tag(tag.clone()));
                }
                27.5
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
                    let crumbs: Vec<(String, Page)> = self.ws.path_to(*k).into_iter().filter(|p| !self.ws.title(*p).is_empty()).map(|p| (self.named(p), self.crumb_page(p))).collect();
                    // What lies in the Library alone needs no way to it.
                    if crumbs.len() > 1 || crumbs.first().is_some_and(|c| c.1 != Page::Library) {
                        y += self.crumbs(ui, pos2(at.x, y), width, crumbs, (0, 13.0), acts);
                    }
                    own = Some(*k);
                }
                self.ws.title(*k)
            }
            Page::Day(d) => {
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Calendar".into(), Page::Calendar), (d.year().to_string(), Page::Year(d.year())), (d.format("%B").to_string(), Page::Month(d.with_day(1).unwrap_or(*d)))], (0, 13.0), acts);
                dates::day_label(*d)
            }
            Page::Month(d) => {
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Calendar".into(), Page::Calendar), (d.year().to_string(), Page::Year(d.year()))], (0, 13.0), acts);
                d.format("%B %Y").to_string()
            }
            Page::Year(d) => {
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Calendar".into(), Page::Calendar)], (0, 13.0), acts);
                d.to_string()
            }
            Page::Calendar => "Calendar".into(),
            Page::Library => "Library".into(),
            Page::Tags => "Tags".into(),
            Page::Tag(tag) => {
                let tag = tag.replace('_', " ");
                y += self.crumbs(ui, pos2(at.x, y), width, vec![("Tags".into(), Page::Tags)], (0, 13.0), acts);
                tag
            }
            Page::Fields => "Properties".into(),
            Page::Trash => "Trash".into(),
            Page::Graph => "Graph".into(),
            Page::Map => "Map".into(),
            p @ Page::Connect(..) => self.page_name(p),
        };
        let mut h = 40.0;
        match own.filter(|k| !self.ws.is_file(*k) && !self.ws.block(*k).is_code()) {
            Some(k) => {
                let row = self.title_row(k);
                let uid = row.uid;
                let at = at + vec2(self.shake(ui, uid), 0.0);
                let b = self.ws.block(k).clone();
                let mut x = at.x;
                if let Some(i) = self.ws.setting(k, "ICON") {
                    let r = ui.interact(Rect::from_min_size(pos2(x, y), Vec2::splat(38.0)), Id::new(("icon", self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Icon"));
                    crate::emoji::one(ui.painter(), &i, r.rect.center() + vec2(-5.0, 1.0), 30.0, t.ink);
                    if r.clicked() {
                        acts.act = Some((Act::Ask(Ask::Icon(k)), r.rect.left_bottom()));
                    }
                    x += 34.0;
                }
                let said = self.words(ui, &row, Part::Title, &b.content, Look { size: 29.0, leading: 40.0, serif: true, ..Look::body(&t) }, pos2(x, y), width - (x - at.x), acts);
                h = said.y;
                if let Some(n) = self.tasks_done(k).filter(|_| h < 60.0 && x + said.x + 40.0 < at.x + width) {
                    ui.painter().text(pos2(x + said.x + 7.0, y + 26.0), Align2::LEFT_CENTER, n, FontId::proportional(13.0), t.muted);
                }
                if !b.note.is_empty() || self.is_editing(uid, Part::Note) {
                    h += 8.0 + self.words(ui, &row, Part::Note, &b.note, Look { color: t.muted, ..Look::body(&t) }, pos2(at.x, y + h + 7.0), width, acts).y - 3.0;
                }
                let (mut x, mut line) = (at.x, 0.0);
                for tag in &b.tags {
                    let r = self.pill(ui, tag, pos2(x, y + h + 4.0), acts);
                    x = r.right() + 6.0;
                    line = 25.0;
                }
                h += line;
            }
            None => {
                let g = ui.painter().layout(name.clone(), theme::title(29.0), t.ink, width);
                h = h.max(g.size().y);
                let r = ui.interact(Rect::from_min_size(pos2(at.x, y), g.size()), Id::new(("title", self.at_side)), Sense::hover());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &name));
                let right = pos2(at.x + g.size().x + 12.0, y + 20.0);
                ui.painter().galley(pos2(at.x, y), g, t.ink);
                if let Some(steps) = crate::tools::beside(&self.page) {
                    h += self.day_steps(ui, steps, right, pos2(at.x, y + h + 8.0), acts);
                }
            }
        }
        self.view_button(ui, Rect::from_min_max(pos2(at.x, y), pos2(at.x + width, y + h.max(40.0))), acts);
        y - at.y + h + 9.0
    }

    /// The list's View, at the title's right end: while the pointer is on the title, and while the list has one.
    fn view_button(&mut self, ui: &Ui, title: Rect, acts: &mut Acts) {
        let Some(key) = self.page_node() else { return };
        let c = pos2(title.right() - 16.0, title.top() + 20.0);
        let set = self.ws.view(key) != View::default();
        if !set && !ui.rect_contains_pointer(title) {
            return;
        }
        if crate::chrome::tool(ui, &self.theme, c, crate::icons::OPTIONS_20, 20.0, "View", true) {
            acts.act = Some((Act::Ask(Ask::View(key)), c + vec2(-16.0, 16.0)));
        }
        if set {
            ui.painter().circle_filled(c + vec2(9.0, -9.0), 3.0, self.theme.accent);
        }
    }

    fn day_steps(&self, ui: &mut Ui, steps: [(&'static str, Page); 3], beside: Pos2, at: Pos2, acts: &mut Acts) -> f32 {
        let t = &self.theme;
        if self.page == Page::Day(dates::today()) {
            let g = ui.painter().layout_no_wrap("Today".into(), theme::medium(SMALL), t.accent);
            let r = Rect::from_min_size(beside - vec2(4.0, 8.5), vec2(g.size().x + 14.0, 19.0));
            ui.painter().rect_stroke(r, 5.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            ui.painter().galley(r.center() - g.size() / 2.0, g, t.accent);
        }
        let mut x = at.x;
        for (name, to) in steps {
            // Where you are already is nowhere to go.
            let can = to != self.page;
            let ink = if can { t.ink } else { t.ghost };
            let g = ui.painter().layout_no_wrap(name.into(), theme::medium(SMALL), ink);
            let rect = Rect::from_min_size(pos2(x, at.y), vec2(g.size().x + 26.0, 28.0));
            let r = ui.interact(rect, Id::new(("step", name, self.at_side)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
            ui.painter().rect(rect, 6.0, if can && r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
            if r.clicked() && can {
                acts.page = Some(to);
            }
            x = rect.right() + 8.0;
        }
        // The month, to pick another day from.
        if let Page::Day(d) = &self.page {
            let rect = Rect::from_min_size(pos2(x, at.y), vec2(41.0, 28.0));
            let r = ui.interact(rect, Id::new(("month of the day", self.at_side)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Month"));
            ui.painter().rect(rect, 6.0, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            crate::icons::paint(ui.painter(), crate::icons::CALENDAR_LTR_16, rect.center(), 16.0, t.ink);
            if r.on_hover_text("The whole month").clicked() {
                acts.page = Some(Page::Month(d.with_day(1).unwrap_or(*d)));
            }
        }
        43.0
    }

    pub fn crumb(&self, key: Key) -> String {
        let path = self.ws.roots().into_iter().find(|(_, k)| *k == key).map(|r| r.0);
        match path {
            Some(p) if p.starts_with("library") => "Library".into(),
            Some(p) if p.starts_with("calendar") => "Calendar".into(),
            _ => self.ws.title(key),
        }
    }

    pub(crate) fn crumb_page(&self, key: Key) -> Page {
        match self.crumb(key).as_str() {
            "Library" if self.ws.is_file(key) => Page::Library,
            "Calendar" if self.ws.is_file(key) => Page::Calendar,
            "Tags" if self.ws.is_file(key) => Page::Tags,
            "Properties" if self.ws.is_file(key) => Page::Fields,
            _ => self.page_of(key),
        }
    }

    fn crumbs(&self, ui: &mut Ui, at: Pos2, width: f32, list: Vec<(String, Page)>, (whose, small): (u64, f32), acts: &mut Acts) -> f32 {
        let t = &self.theme;
        let mut x = at.x;
        let n = list.len();
        for (i, (name, page)) in list.into_iter().enumerate() {
            let short: String = if name.chars().count() > 28 { name.chars().take(27).chain(['…']).collect() } else { name };
            let g = Label::new(ui.painter(), &short, FontId::proportional(small), t.muted, f32::INFINITY);
            if x + g.size().x > at.x + width {
                break;
            }
            // The Calendar and the Notebook are known by their icons here.
            let sign = match &page {
                Page::Calendar if i == 0 => Some(crate::icons::CALENDAR_LTR_16),
                Page::Node(k) if i == 0 && *k == self.ws.home() => Some(crate::icons::NOTEBOOK_16),
                _ => None,
            };
            let size = if sign.is_some() { vec2(16.0, 16.0) } else { g.size() };
            let r = ui.interact(Rect::from_min_size(pos2(x, at.y + 14.0 - size.y / 2.0), size), Id::new(("crumb", i, whose, self.at_side)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, &short));
            x += size.x;
            match sign {
                Some(sign) => crate::icons::paint(ui.painter(), sign, r.rect.center(), 15.0, t.muted),
                None => g.paint(ui.painter(), r.rect.min),
            }
            if r.clicked() {
                acts.page = Some(page);
            }
            if i + 1 < n {
                crate::icons::paint(ui.painter(), crate::icons::CHEVRON_RIGHT_12, pos2(x + 12.0, r.rect.center().y), 12.0, t.muted);
                x += 24.0;
            }
        }
        28.0
    }

    /// A tag, drawn as Aleph draws one: its color's wash, its ink, and the label's shape.
    fn pill(&self, ui: &mut Ui, tag: &str, at: Pos2, acts: &mut Acts) -> Rect {
        let t = &self.theme;
        let (own, ink) = t.tag_colors(tag, self.ws.tag_color(tag).as_deref());
        let g = ui.painter().layout_no_wrap(tag.replace('_', " "), theme::medium(12.0), ink);
        let rect = Rect::from_min_size(at, vec2(g.size().x + 26.0, 19.0));
        let r = ui.interact(rect, Id::new(("tag", tag, at.x as i32, at.y as i32)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, format!("#{tag}")));
        ui.painter().rect_filled(rect, 5.0, own.gamma_multiply(if r.hovered() { 0.18 } else if t.dark { 0.14 } else { 0.10 }));
        crate::icons::paint(ui.painter(), crate::icons::TAG_16, rect.left_center() + vec2(11.0, 0.0), 13.0, ink);
        let y = rect.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(rect.left() + 20.0, y), g, ink);
        if r.clicked() {
            acts.page = Some(Page::Tag(tag.to_string()));
        }
        rect
    }

    /// The word a code block's header names its language by.
    pub(crate) fn language(&self, node: Key) -> Option<String> {
        let b = self.ws.block(node);
        b.is_code().then(|| b.code_header.as_deref().and_then(|h| h.split_whitespace().next()).unwrap_or("").to_string())
    }

    fn is_editing(&self, uid: u64, part: Part) -> bool {
        self.edit.as_ref().is_some_and(|e| e.row.uid == uid && e.part == part)
    }

    fn draw_row(&mut self, ui: &mut Ui, row: &Row, at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = self.theme.clone();
        let b = self.ws.block(row.node).clone();
        let at = at + vec2(self.shake(ui, row.uid), 0.0);
        let x = at.x + row.depth as f32 * INDENT;
        // A document's row with rows under it is a heading, by how deep it is.
        let heading = row.doc && !b.is_code() && b.task.is_none() && self.ws.rows(row.node).next().is_some();
        let (size, leading) = if heading { [(23.0, 32.0), (19.0, 28.0), (16.5, 25.0)][row.depth.min(2)] } else { (theme::BODY, theme::LEADING) };
        let x = if row.doc { at.x } else { x };
        let mut text_x = if row.doc { x } else { x + INDENT };
        let line = at.y + if heading { 14.0 } else if b.is_code() { 0.5 } else { 2.5 };
        let middle = line + leading / 2.0;
        let done = b.task == Some(Task::Done);
        if b.task.is_some() {
            let r = Rect::from_center_size(pos2(text_x + 9.0, middle), Vec2::splat(14.0));
            let hit = ui.interact(r.expand(3.0), Id::new(("task", row.uid)), Sense::click());
            hit.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, done, self.ws.title(row.node)));
            if done {
                ui.painter().rect_filled(r, 3.5, t.accent);
                let s = Stroke::new(1.3, t.accent_on);
                ui.painter().line_segment([r.center() + vec2(-3.5, 0.2), r.center() + vec2(-1.0, 2.8)], s);
                ui.painter().line_segment([r.center() + vec2(-1.0, 2.8), r.center() + vec2(3.8, -2.8)], s);
            } else {
                ui.painter().rect_stroke(r, 3.5, Stroke::new(1.0, if hit.hovered() { t.accent } else { t.faint }), StrokeKind::Inside);
            }
            if hit.clicked() {
                acts.tick = Some(row.node);
            }
            text_x += 22.0;
        }
        if let Some(i) = self.ws.setting(row.node, "ICON").filter(|_| !b.is_code()) {
            crate::emoji::one(ui.painter(), &i, pos2(text_x + size * 0.62, middle), size * 1.12, t.ink);
            text_x += size * 1.55;
        }
        let mut room = at.x + width - text_x - 17.0;
        let tag_wide = |ui: &Ui, tag: &str| ui.painter().layout_no_wrap(tag.replace('_', " "), theme::medium(12.0), t.ink).size().x + 26.0;
        // Code leaves its tags room beside it.
        let whole_room = room;
        let beside: f32 = b.tags.iter().map(|tag| tag_wide(ui, tag) + 5.0).sum();
        let tags_beside = b.is_code() && beside > 0.0 && beside < room * 0.4;
        if tags_beside {
            room -= beside;
        }
        let mut look = Look { size, leading, serif: heading, ..Look::body(&t) };
        if done {
            look.color = t.muted;
            look.strike = true;
        }
        let mut origin = pos2(text_x, line);
        let mut wide = room;
        if b.is_code() {
            look = Look { size: 15.0, leading: 20.7, mono: true, ..look };
            origin += vec2(8.0, 6.0);
            wide -= 16.0;
        } else if b.is_quote() {
            origin.x += 10.0;
            wide -= 10.0;
        }
        let chosen = ui.painter().add(egui::Shape::Noop);
        let under = ui.painter().add(egui::Shape::Noop);
        let size = self.words(ui, row, Part::Text, &b.content, look, origin, wide, acts);
        // egui rounds a line's height to whole pixels; the lines are set to Aleph's.
        let lines = (size.y / look.leading).round();
        let tall = if (lines * look.leading - size.y).abs() <= lines * 0.5 { lines * look.leading } else { size.y };
        let size = vec2(size.x, tall);
        let mut y = line + size.y;
        if b.is_quote() && !b.is_code() {
            ui.painter().set(under, egui::Shape::rect_filled(Rect::from_min_size(pos2(text_x, line), vec2(2.5, size.y)), 1.0, t.ghost));
        }
        if b.is_code() {
            let r = Rect::from_min_size(pos2(text_x, line), vec2(room, size.y + 12.0));
            ui.painter().set(under, egui::Shape::rect_filled(r, 8.0, t.ink.gamma_multiply(0.07)));
            y += 13.0;
            if ui.rect_contains_pointer(r) {
                let g = ui.painter().layout_no_wrap("Copy".into(), FontId::proportional(12.0), t.muted);
                let at = Rect::from_min_size(pos2(r.right() - g.size().x - 18.0, r.top() + 4.0), g.size() + vec2(12.0, 5.0));
                let hit = ui.interact(at, Id::new(("copy code", row.uid)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Copy the code"));
                ui.painter().rect(at, 4.0, if hit.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
                ui.painter().galley(at.min + vec2(6.0, 2.5), g, t.muted);
                if hit.clicked() {
                    ui.ctx().copy_text(b.content.clone());
                    self.say("The code is copied.");
                }
            }
        }
        // The tags after the words, or under them when the line has no room.
        let (mut tag_x, mut tag_y) = (origin.x + size.x + 4.0, y - theme::LEADING + 1.75);
        if b.is_code() {
            (tag_x, tag_y) = if tags_beside { (text_x + room + 5.0, line + 6.0) } else { (text_x, y) };
        }
        // How many of the tasks under it are done.
        if let Some(said) = self.tasks_done(row.node).filter(|_| !b.is_code()) {
            let g = ui.painter().layout_no_wrap(said, FontId::proportional(12.0), t.muted);
            let end = tag_x + g.size().x + 7.0;
            if end < text_x + room {
                ui.painter().galley(pos2(tag_x + 3.0, tag_y + 9.5 - g.size().y / 2.0), g, t.muted);
                tag_x = end;
            }
        }
        if let Some(Built::Failed(f)) = self.ws.build_of(row.node) {
            let g = ui.painter().layout(format!("{} {}", f.code(), f.words()), FontId::proportional(13.0), t.muted, room);
            let h = g.size().y;
            ui.painter().galley(pos2(text_x, y), g, t.muted);
            y += h + 3.0;
        }
        if self.is_formula(row.node) {
            let editing = self.is_editing(row.uid, Part::Text);
            let wrong = self.ws.formula_error(row.node);
            let said = match wrong {
                _ if self.ws.is_for_nodes(row.node) => Some(match self.ws.build_shown(row.node) {
                    Some(Built::Text { raw, .. }) => format!("= {}", inline::plain(&raw)),
                    Some(Built::Failed(f)) => format!("{} {}", f.code(), f.words()),
                    None if self.ws.is_tag_formula(row.node) => "This builds the text of each node with the tag. THIS is what was typed.".into(),
                    None => "Worked out for each node that has the property.".into(),
                }),
                Some(w) => Some(w.to_string()),
                None if editing => Some(format!("= {}", self.ws.value_of(row.node).show())),
                None => None,
            };
            if let Some(s) = said {
                let g = ui.painter().layout(s, FontId::proportional(13.0), t.muted, room);
                let h = g.size().y;
                ui.painter().galley(pos2(text_x, y), g, t.muted);
                y += h + 3.0;
            }
        }
        for tag in &b.tags {
            let w = tag_wide(ui, tag);
            if tag_x + w > text_x + whole_room && tag_x > text_x && !tags_beside {
                (tag_x, tag_y) = (text_x, tag_y + 23.0);
            }
            let r = self.pill(ui, tag, pos2(tag_x, tag_y), acts);
            tag_x = r.right() + 5.0;
            y = y.max(r.bottom() + 1.75);
        }
        // What its list shows of it, at the row's end, or under it where that has no room.
        if !row.beside.is_empty() {
            let g = ui.painter().layout(row.beside.clone(), FontId::proportional(13.0), t.muted, room);
            if tag_x + 10.0 + g.size().x <= text_x + room {
                ui.painter().galley(pos2(text_x + room - g.size().x, tag_y + 9.5 - g.size().y / 2.0), g, t.muted);
            } else {
                let h = g.size().y;
                ui.painter().galley(pos2(text_x, y), g, t.muted);
                y += h + 2.0;
            }
        }
        if !b.note.is_empty() || self.is_editing(row.uid, Part::Note) {
            y += self.words(ui, row, Part::Note, &b.note, Look::small(&t), pos2(text_x, y + 1.5), room, acts).y + 2.0;
        }
        y += self.link_cards(ui, row, &b.content, pos2(text_x, y), room);
        if let Some(tex) = self.picture_in(ui.ctx(), &b.content) {
            let size = tex.size_vec2();
            let size = size * (room / size.x).min(420.0 / size.y).min(1.0);
            let rect = Rect::from_min_size(pos2(text_x, y + 4.0), size);
            egui::Image::new(&tex).corner_radius(5.0).paint_at(ui, rect);
            let r = ui.interact(rect, Id::new(("picture", row.uid)), Sense::click()).on_hover_cursor(CursorIcon::ZoomIn);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, format!("Picture of {}", self.ws.title(row.node))));
            if r.clicked() {
                match self.picture_path(&b.content) {
                    Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) => acts.pdf = files_in(&b.content).find(|f| is_pdf(f)).filter(|_| !self.looking).map(|f| (row.node, f.to_string(), None)),
                    p => acts.picture = p,
                }
            }
            y = rect.bottom() + 6.0;
        }
        let mut right = at.x + width;
        if let Some(place) = self.ws.clip_place(row.node).filter(|_| !self.looking) {
            // A clipping leads back to its place in its PDF.
            let r = ui.painter().text(pos2(right, middle), Align2::RIGHT_CENTER, format!("p. {} ↗", place.page), FontId::proportional(SMALL), t.faint);
            right = r.left() - 10.0;
            let press = ui.interact(r.expand(4.0), Id::new(("clipping", row.uid)), Sense::click()).on_hover_text("Open the PDF there").on_hover_cursor(CursorIcon::PointingHand);
            press.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Open the PDF at page {}", place.page)));
            if press.clicked() {
                match self.ws.clip_source(row.key) {
                    Some((host, path)) => acts.pdf = Some((host, path, Some(row.node))),
                    None => self.say("There is no link to a PDF above this quote."),
                }
            }
        }
        let count = self.ws.mentions(row.node).len();
        if count > 0 && !row.doc {
            let r = ui.painter().text(pos2(right, middle), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(SMALL), t.faint);
            if ui.interact(r.expand(4.0), Id::new(("count", row.uid)), Sense::click()).on_hover_text("Mentions").clicked() {
                acts.open = Some(row.node);
            }
        }
        let height = y + 2.5 - at.y;
        let whole = Rect::from_min_size(pos2(x, at.y), vec2(at.x + width - x, height));
        if self.selected.contains(&row.uid) {
            ui.painter().set(chosen, egui::Shape::rect_filled(whole.expand2(vec2(4.0, 0.0)), 4.0, t.selection));
        } else if let Some(k) = self.glow(ui, row.uid) {
            ui.painter().set(chosen, egui::Shape::rect_filled(whole.expand2(vec2(4.0, 0.0)), 4.0, t.accent.gamma_multiply(0.16 * k)));
        }
        self.bullet(ui, row, if row.doc { pos2(at.x - 14.0, middle) } else { pos2(x + 10.0, if b.is_code() { middle + 5.0 } else { middle }) }, acts);
        self.dropping(ui, row, Rect::from_min_size(pos2(x, at.y), vec2(at.x + width - x, height)), acts);
        height
    }

    /// How many of the tasks a node lists are done, as `1/3`.
    fn tasks_done(&self, node: Key) -> Option<String> {
        let under: Vec<Key> = if self.ws.block(node).is_search() { self.tree_rows(node) } else { self.ws.rows(node).map(|k| self.ws.shown(k)).collect() };
        let tasks: Vec<bool> = under.into_iter().filter_map(|k| self.ws.block(k).task).map(|t| t == Task::Done).collect();
        (!tasks.is_empty()).then(|| format!("{}/{}", tasks.iter().filter(|d| **d).count(), tasks.len()))
    }

    fn bullet(&mut self, ui: &mut Ui, row: &Row, c: Pos2, acts: &mut Acts) {
        let t = &self.theme;
        let b = self.ws.block(row.node);
        let r = ui.interact(Rect::from_center_size(c, vec2(20.0, 24.0)), Id::new(("bullet", row.uid)), Sense::click_and_drag());
        let name = self.ws.title(row.node);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, format!("Bullet of {name}")));
        let tint = b.tags.first().map(|tag| t.tag_colors(tag, self.ws.tag_color(tag).as_deref()).0);
        let formula = self.is_formula(row.node);
        let dot = t.bullet(tint, b.is_search() || formula);
        let has = self.has_rows(row.node);
        let open = self.open.contains(&row.uid) != row.doc;
        let quiet = row.doc && !r.hovered();
        if has && !open {
            ui.painter().circle_filled(c, 8.0, t.bullet(tint, false).gamma_multiply(0.3));
        } else if r.hovered() {
            ui.painter().circle_filled(c, 8.0, t.hover);
        }
        if quiet {
        } else if b.is_search() {
            crate::icons::paint(ui.painter(), crate::icons::SEARCH_16, c, 11.0, dot);
        } else if formula {
            ui.painter().text(c, Align2::CENTER_CENTER, "fx", theme::italic(10.0), dot);
        } else if self.ws.in_many_places(row.node) {
            let d = [vec2(0.0, -4.2), vec2(4.2, 0.0), vec2(0.0, 4.2), vec2(-4.2, 0.0)].map(|v| c + v).to_vec();
            ui.painter().add(egui::Shape::convex_polygon(d, dot, Stroke::NONE));
        } else {
            ui.painter().circle_filled(c, 3.0, dot);
        }
        let m = ui.input(|i| i.modifiers);
        if r.secondary_clicked() {
            acts.menu = Some((row.clone(), c + vec2(0.0, 10.0)));
        } else if r.clicked() && (m.command || m.shift) {
            acts.choose = Some((row.uid, m.shift));
        } else if r.double_clicked() || (r.clicked() && !has) {
            acts.open = Some(row.node);
        } else if r.clicked() {
            acts.toggle = Some(row.uid);
        }
        if r.drag_started() && !row.found {
            self.drag = Some(row.clone());
        }
        let r = r.on_hover_cursor(CursorIcon::PointingHand);
        if r.hovered()
            && let Some(at) = self.ws.made_in(row.node).first()
        {
            r.on_hover_text(format!("Made in {}", self.ws.title(*at)));
        }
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
        } else if p.x > rect.left() + INDENT * 2.0 || (self.open.contains(&row.uid) && self.has_rows(row.node)) {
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

    fn link_names(&self, to: &Target) -> (Option<String>, Option<String>) {
        let id = match to {
            Target::Node(id) => id,
            Target::Web(url) => return (None, self.web.sign(url)),
            Target::File(_) => return (None, None),
        };
        let k = self.ws.find(id);
        (k.map(|k| self.ws.title(k)), k.and_then(|k| self.ws.setting(k, "ICON")))
    }

    /// A node's name with its icon before it, for the window's own lines.
    pub fn named(&self, key: Key) -> String {
        let name = self.crumb(key);
        self.ws.setting(self.ws.shown(key), "ICON").map_or(name.clone(), |i| format!("{i} {name}"))
    }

    /// A node's words: read, or with the caret in them. Returns their size.
    #[allow(clippy::too_many_arguments)]
    fn words(&mut self, ui: &mut Ui, row: &Row, part: Part, raw: &str, look: Look, at: Pos2, width: f32, acts: &mut Acts) -> Vec2 {
        let t = self.theme.clone();
        if self.is_editing(row.uid, part) {
            return self.editor(ui, look, at, width, acts);
        }
        let language = self.language(row.node).filter(|_| look.mono);
        // Its formulas read as what they come to.
        let shown = if matches!(part, Part::Text | Part::Title) && language.is_none() && !self.ws.is_file(row.node) { self.ws.shown_text(row.node).into_owned() } else { raw.to_string() };
        let read = match &language {
            Some(l) => text::read_code(ui, &t, raw, look, width, l),
            None => text::read(ui, &t, &shown, look, width, &|id| self.link_names(id)),
        };
        let size = read.galley.size();
        let id = Id::new(("words", row.uid, part as u8));
        let rect = Rect::from_min_size(at, vec2(width, size.y));
        let r = ui.interact(rect, id, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, read.galley.text()));
        if r.secondary_clicked() && part == Part::Text {
            acts.menu = r.interact_pointer_pos().map(|p| (row.clone(), p));
            let line = self.line_of(row.node, part);
            let laid = text::write(ui, &t, &line, "", look, width, None, &|id| self.link_names(id));
            acts.on_link = r.interact_pointer_pos().and_then(|p| laid.over(p - at)).filter(|i| line.atoms().get(*i).is_some_and(|a| a.is_pill()));
        }
        // A link's own text opens it; the words around it take the caret.
        let on_link = r.hover_pos().and_then(|p| read.link_at(p - at)).is_some();
        if on_link {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        // Drawn over words, the pointer chooses them, from where it was pressed.
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let laid = text::write(ui, &t, &self.line_of(row.node, part), "", look, width, None, &|id| self.link_names(id));
            acts.edit = Some((row.clone(), part, laid.atom_at(p - at)));
            acts.dragging = true;
        }
        if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            if let Some(target) = read.link_at(p - at) {
                match target {
                    Target::File(f) if is_pdf(f) && self.ws.dir.join(f).exists() && !self.looking => acts.pdf = Some((row.node, f.clone(), None)),
                    _ => acts.follow = Some(target.clone()),
                }
            } else {
                let laid = text::write(ui, &t, &self.line_of(row.node, part), "", look, width, None, &|id| self.link_names(id));
                acts.edit = Some((row.clone(), part, laid.atom_at(p - at)));
            }
        }
        read.paint(ui, at, look.color);
        size
    }

    fn editor(&mut self, ui: &mut Ui, look: Look, at: Pos2, width: f32, acts: &mut Acts) -> Vec2 {
        let t = self.theme.clone();
        let id = Id::new("editor");
        let language = self.edit.as_ref().and_then(|e| self.language(e.row.node)).filter(|_| look.mono);
        let Some(e) = &self.edit else { return Vec2::ZERO };
        // What its tag's formula puts beside the typed text stands there, faint, while it fits.
        let beside = if e.part == Part::Note { None } else { self.ws.build_of(e.row.node) };
        let (left, right) = match beside {
            Some(Built::Text { around: Some((a, b)), .. }) => (a, b),
            Some(Built::Text { around: None, raw, .. }) => (String::new(), format!("   = {}", aleph_core::inline::plain(&raw))),
            _ => Default::default(),
        };
        let lay = |s: &str| ui.painter().layout_no_wrap(s.to_string(), look.font(), t.faint);
        let (before, after) = (lay(&left), lay(&right));
        let origin = at;
        let shift = if before.size().x < width / 2.0 { before.size().x } else { 0.0 };
        let (at, width) = (at + vec2(shift, 0.0), width - shift);
        let laid = text::write(ui, &t, &e.line, &e.preedit, look, width, language.as_deref(), &|id| self.link_names(id));
        if shift > 0.0 {
            ui.painter().galley(origin, before, t.faint);
        }
        let end = laid.caret(e.line.len(), false);
        let mut wrong_word = false;
        // What follows the words, their tags, stands after all of it.
        let mut wide = laid.galley.size().x;
        if end.right() + after.size().x <= width {
            wide = wide.max(end.right() + after.size().x);
            ui.painter().galley(at + vec2(end.right() + 1.0, end.center().y - after.size().y / 2.0), after, t.faint);
        }
        let spells = self.spells() && !look.mono;
        let area = Rect::from_min_size(at, vec2(width, laid.galley.size().y));
        if spells
            && r_secondary(ui, area)
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            && laid.over(p - at).is_some_and(|i| self.offer_words(i, p))
        {
            acts.in_editor = true;
            wrong_word = true;
        }
        let Some(e) = &mut self.edit else { return Vec2::ZERO };
        if !wrong_word && r_secondary(ui, Rect::from_min_size(at, vec2(width, laid.galley.size().y))) && e.part == Part::Text {
            let p = ui.input(|i| i.pointer.interact_pos());
            acts.menu = p.map(|p| (e.row.clone(), p));
            acts.on_link = p.and_then(|p| laid.over(p - at)).filter(|i| e.line.atoms().get(*i).is_some_and(|a| a.is_pill()));
        }
        if let Some(side) = e.enter.take() {
            let y = if side == Side::Top { 2.0 } else { laid.galley.size().y - 2.0 };
            let (atom, upstream) = laid.atom_at(vec2(e.goal.unwrap_or(0.0), y));
            e.line.place(atom, false);
            e.upstream = upstream.then_some(atom);
        }
        let size = laid.galley.size();
        let rect = Rect::from_min_size(at, vec2(width, size.y.max(look.leading)));
        let r = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Text);
        r.widget_info(|| WidgetInfo::text_edit(true, "", laid.galley.text(), "Editor"));
        if let Some(p) = r.interact_pointer_pos() {
            let (atom, upstream) = laid.atom_at(p - at);
            let extend = ui.input(|i| i.modifiers.shift);
            if r.triple_clicked() {
                e.line.select_all();
            } else if r.double_clicked() {
                e.line.move_by(false, true, false);
                e.line.move_by(true, true, true);
            } else if ui.input(|i| i.pointer.primary_pressed()) {
                e.line.place(atom, extend);
                e.upstream = upstream.then_some(atom);
                self.ws.end_typing();
            } else if r.dragged() {
                e.line.place(atom, true);
                e.upstream = upstream.then_some(atom);
            }
            e.goal = None;
            e.since = ui.input(|i| i.time);
        }
        let mut let_go = false;
        if e.dragging {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let (atom, upstream) = laid.atom_at(p - at);
                e.line.place(atom, true);
                e.upstream = upstream.then_some(atom);
            }
            let_go = !ui.input(|i| i.pointer.primary_down());
            e.dragging = !let_go;
        }
        if let_go || r.drag_stopped() || r.double_clicked() || r.triple_clicked() {
            e.tools = !e.line.selection().is_empty() && e.line.kind() == aleph_core::line::Kind::Rich;
        } else if ui.input(|i| i.pointer.primary_pressed()) && r.is_pointer_button_down_on() {
            e.tools = false;
        }
        acts.in_editor |= ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p));
        for band in laid.bands(e.line.selection()) {
            ui.painter().rect_filled(band.translate(at.to_vec2()), 0.0, t.selection);
        }
        laid.paint(ui, at, look.color);
        if spells {
            for band in self.spell.wrong(&e.line).into_iter().flat_map(|r| laid.bands(r)) {
                wave(ui, band.translate(at.to_vec2()), look, t.danger);
            }
        }
        let caret = laid.caret(e.line.caret, e.is_upstream()).translate(at.to_vec2());
        // The composed text is drawn before the caret it belongs to.
        let time = ui.input(|i| i.time) - e.since;
        if time % 1.06 < 0.53 {
            let tall = look.size * 1.25;
            let c = caret.center();
            ui.painter().rect_filled(Rect::from_center_size(c, vec2(1.6, tall)), CornerRadius::same(1), t.accent);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.53 - time % 0.53 + 0.01));
        if self.asking.is_none() {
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
            let held = self.writing.then_some(egui::Align::Center);
            ui.scroll_to_rect(caret.expand2(vec2(0.0, 40.0)), held);
        }
        let over = laid.bands(e.line.selection()).first().map(|b| b.translate(at.to_vec2()).center_top());
        let tools = e.tools && !e.line.selection().is_empty();
        e.tools = tools;
        let title = e.part == Part::Title;
        e.laid = Some(laid);
        self.caret_at = Some(caret.left_bottom());
        if let (true, None, Some(over), Some(e)) = (tools, &self.asking, over, &self.edit) {
            let (pressed, rect) = self.toolbar(ui, &e.line, title, over);
            acts.in_editor |= ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p));
            acts.style = pressed;
        }
        vec2(shift + wide, size.y)
    }

    /// Over a formula being written: the function the caret is in, and what goes there.
    fn signature(&self, ui: &Ui) {
        let (Some(e), Some(at)) = (&self.edit, self.caret_at) else { return };
        if e.part == Part::Note || !self.is_formula(e.row.node) {
            return;
        }
        let before: String = e.line.atoms()[..e.line.caret].iter().map(|a| if let Atom::Char(c, _) = a { *c } else { '\u{fffc}' }).collect();
        let Some((name, i)) = formula::parse::call_at(&before) else { return };
        let Some(s) = formula::functions::signature(&name) else { return };
        let t = &self.theme;
        let now = formula::functions::argument(s, i).map(|a| a.name);
        let between = formula::marks().between;
        let mut job = LayoutJob::default();
        let mut put = |text: &str, on: bool| {
            let font = if on { theme::semibold(12.5) } else { FontId::proportional(12.5) };
            job.append(text, 0.0, egui::TextFormat::simple(font, if on { t.ink } else { t.muted }));
        };
        put(&format!("{name}("), false);
        for (n, a) in s.args.iter().enumerate() {
            put(&if n > 0 { format!("{between} ") } else { String::new() }, false);
            put(a.name, now == Some(a.name));
        }
        put(&if s.args.iter().any(|a| a.repeat) { format!("{between} …)") } else { ")".into() }, false);
        egui::Area::new(Id::new("signature")).fixed_pos(at - vec2(0.0, 26.0)).pivot(Align2::LEFT_BOTTOM).order(egui::Order::Foreground).interactable(false).show(ui.ctx(), |ui| {
            crate::chrome::card(t).show(ui, |ui| ui.label(job));
        });
    }

    /// The list `@` and `#` open under the caret.
    pub fn offer_list(&mut self, ui: &Ui) {
        self.signature(ui);
        let Some((from, list)) = self.offers() else { return };
        let Some(at) = self.caret_at else { return };
        let t = self.theme.clone();
        let picked = self.picked(list.len());
        let mut take = None;
        // Over the row where there is no room under it, so the words typed stay in sight.
        let tall = list.len() as f32 * 30.0 + 14.0;
        let above = at.y + 6.0 + tall > ui.ctx().content_rect().bottom() && at.y - 30.0 > tall;
        let corner = if above { egui::Align2::LEFT_BOTTOM } else { egui::Align2::LEFT_TOP };
        let at = at + vec2(-10.0, if above { -30.0 } else { 6.0 });
        egui::Area::new(Id::new("offers")).fixed_pos(at).pivot(corner).order(egui::Order::Foreground).constrain(true).show(ui.ctx(), |ui| {
            crate::chrome::card(&t).show(ui, |ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, offer) in list.iter().enumerate() {
                    let (name, hint) = match offer {
                        Offer::Node(k) if self.edit.as_ref().is_some_and(|e| self.is_formula(e.row.node)) => {
                            let (name, value) = (self.named(*k), self.ws.value_of(*k).show());
                            let hint = if value == self.ws.title(*k) { String::new() } else { value };
                            (name, hint)
                        }
                        Offer::Node(k) => (self.named(*k), self.ws.node(*k).parent.map_or(String::new(), |p| self.crumb(p))),
                        Offer::Day(d) => (dates::day_label(*d), "Day".into()),
                        Offer::NewPage(name) => (format!("New node “{name}”"), String::new()),
                        Offer::Field(k) => (self.ws.title(*k), "Property".into()),
                        Offer::Call(name, words) => (name.to_string(), words.to_string()),
                        Offer::Run(_, name, keys) => (name.to_string(), crate::actions::keys_here(keys)),
                        Offer::Tag(tag) => (format!("#{}", tag.replace('_', " ")), String::new()),
                    };
                    if crate::chrome::choice(ui, &t, &name, &hint, Some(i) == picked).clicked() {
                        take = Some(offer.clone());
                    }
                }
            });
        });
        if let Some(offer) = take {
            self.take(from, offer, ui.ctx());
        }
    }
}

impl Aleph {
    /// How far a refused row is to the side of its place, for a third of a second.
    fn shake(&self, ui: &Ui, uid: u64) -> f32 {
        let since = ui.input(|i| i.time) - self.bell.filter(|b| b.0 == uid).map_or(f64::MIN, |b| b.1);
        if !(0.0..0.32).contains(&since) {
            return 0.0;
        }
        ui.ctx().request_repaint();
        let k = since / 0.32;
        ((k * std::f64::consts::TAU * 2.0).sin() * 4.0 * (1.0 - k)) as f32
    }

    /// How much of the wash is left on a row an undo changed.
    fn glow(&self, ui: &Ui, uid: u64) -> Option<f32> {
        let since = ui.input(|i| i.time) - self.changed.filter(|c| c.0 == uid)?.1;
        (since < 0.9).then(|| {
            ui.ctx().request_repaint();
            (1.0 - since / 0.9) as f32
        })
    }
}

fn r_secondary(ui: &Ui, rect: Rect) -> bool {
    ui.input(|i| i.pointer.secondary_pressed() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)))
}

impl Aleph {
    /// Small buttons, as many lines as they take. Returns their height.
    fn chips(&self, ui: &Ui, chips: &[(String, Act)], at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = &self.theme;
        let (mut x, mut y) = (at.x, at.y);
        for (i, (name, act)) in chips.iter().enumerate() {
            let g = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(12.5), t.muted);
            if x + g.size().x + 18.0 > at.x + width && x > at.x {
                (x, y) = (at.x, y + 28.0);
            }
            let rect = Rect::from_min_size(pos2(x, y), vec2(g.size().x + 18.0, 23.0));
            let r = ui.interact(rect, Id::new(("chip", at.y as i32, i, name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
            ui.painter().rect(rect, 11.5, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            ui.painter().galley(rect.min + vec2(9.0, 11.5 - g.size().y / 2.0), g, t.muted);
            if r.clicked() {
                acts.act = Some((act.clone(), rect.left_bottom()));
            }
            x = rect.right() + 6.0;
        }
        y - at.y + 23.0
    }

    /// What stands for a field, by what it holds.
    fn field_mark(&self, ui: &Ui, def: Option<&Key>, c: Pos2) {
        let t = &self.theme;
        let kind = def.and_then(|k| self.ws.id(*k)).and_then(|id| self.ws.definition(id)).map(|d| d.kind);
        ui.painter().circle_filled(c, 8.0, t.ghost.gamma_multiply(0.35));
        match kind.as_deref() {
            Some("number") => {
                ui.painter().text(c, Align2::CENTER_CENTER, "#", theme::medium(11.0), t.muted);
            }
            Some("date") => crate::icons::paint(ui.painter(), crate::icons::CALENDAR_LTR_16, c, 10.0, t.muted),
            _ => crate::icons::paint(ui.painter(), crate::icons::SQUARE_MULTIPLE_16, c, 10.0, t.muted),
        }
    }

    /// One field of a node: its name, and its values to follow or to change. A row of the box its node's fields share.
    #[allow(clippy::too_many_arguments)]
    fn field(&self, ui: &Ui, node: Key, uid: u64, (field, set): (&Field, bool), ends: Ends, at: Pos2, right: f32, acts: &mut Acts) -> f32 {
        let t = &self.theme;
        let id = field.def.clone().unwrap_or_else(|| field.name.clone());
        let top = at.y + if ends.0 { 4.0 } else { 0.0 };
        let wide = ((right - at.x) * 0.4).min(240.0);
        let line = top + 4.0;
        let middle = line + 14.5;
        let mut job = egui::text::LayoutJob::simple_singleline(field.name.clone(), FontId::proportional(theme::BODY), t.ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(wide - 36.0);
        let name = ui.painter().layout_job(job);
        let head = ui.interact(Rect::from_min_size(pos2(at.x, line), vec2(wide - 4.0, 29.0)), Id::new(("field name", uid, &id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let def_key = field.def.as_ref().and_then(|d| self.ws.find(d));
        self.field_mark(ui, def_key.as_ref(), pos2(at.x + 14.0, middle));
        ui.painter().galley(pos2(at.x + 28.0, middle - name.size().y / 2.0), name, t.ink);
        if head.clicked() {
            acts.open = def_key;
        }
        let x = at.x + wide + 28.0;
        let room = right - x - 8.0;
        let area = ui.interact(Rect::from_min_max(pos2(x - 24.0, line), pos2(right - 4.0, line + 29.0)), Id::new(("field", uid, &id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        area.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Value of {}", field.name)));
        if area.hovered() {
            ui.painter().rect_filled(area.rect, 5.0, t.hover);
        }
        let def = field.def.as_ref().and_then(|d| self.ws.definition(d));
        let options = def.as_ref().is_some_and(|d| d.values == ValuesMode::Fixed);
        let date = def.is_some_and(|d| d.kind == "date");
        let mut y = line;
        let look = Look::body(t);
        for v in field.values.iter().filter(|v| !v.is_empty()) {
            // A date reads as a day, a link as the name its node has now.
            let label = self.ws.value_label(v);
            let link = inline::node_ids(v).next().filter(|_| !options);
            let read = match &link {
                Some(id) => text::read(ui, t, &inline::node_link(id, &label), look, room, text::NO_NAMES),
                None if dates::read_org_date(v).is_some() || options => text::read(ui, t, &label.replace("[[", "[ ["), look, room, text::NO_NAMES),
                None => text::read(ui, t, v, look, room, text::NO_NAMES),
            };
            let origin = pos2(x, y + 4.5);
            ui.painter().circle_filled(pos2(x - 14.0, y + 14.5), 3.0, t.bullet(None, false));
            let r = ui.interact(Rect::from_min_size(origin, read.galley.size()), Id::new(("value", uid, &id, v)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if r.clicked() {
                match r.interact_pointer_pos().and_then(|p| read.link_at(p - origin)) {
                    Some(target) => acts.follow = Some(target.clone()),
                    None if set => {}
                    None if date => acts.act = Some((Act::Date(node, id.clone(), v.clone()), origin + vec2(0.0, 24.0))),
                    None => acts.act = Some((Act::Ask(Ask::Value(node, id.clone())), origin + vec2(0.0, 24.0))),
                }
            }
            if let Some(r) = When::read(v).and_then(|(_, cookies)| Repeat::of(&cookies)) {
                let at = origin + vec2(read.galley.size().x + 8.0, 11.5);
                ui.painter().text(at, Align2::LEFT_CENTER, r.words(), FontId::proportional(SMALL), t.faint);
            }
            y += read.galley.size().y.max(22.5) + 6.0;
            read.paint(ui, origin, t.ink);
        }
        if y == line {
            ui.painter().text(pos2(x, middle), Align2::LEFT_CENTER, if set { "Nothing yet" } else { "Empty" }, FontId::proportional(theme::BODY), t.ghost);
            y += 28.5;
        }
        if area.clicked() && !set {
            acts.act = Some((Act::Ask(Ask::Value(node, id)), pos2(x, y)));
        }
        let end = (y + 4.0).max(top + 37.0);
        let round = egui::CornerRadius { nw: if ends.0 { 12 } else { 0 }, ne: if ends.0 { 12 } else { 0 }, sw: if ends.1 { 12 } else { 0 }, se: if ends.1 { 12 } else { 0 } };
        // Each row's line below is the next one's above.
        ui.painter().rect_stroke(Rect::from_min_max(pos2(at.x, top), pos2(right, end + if ends.1 { 0.0 } else { 1.0 })), round, Stroke::new(1.0, t.rule), StrokeKind::Inside);
        end - at.y + if ends.1 { 4.0 } else { 0.0 }
    }

    /// Rows as cards: what each says, its picture, and the first of what is under it.
    fn cards(&mut self, ui: &Ui, rows: &[Row], at: Pos2, width: f32, acts: &mut Acts) -> f32 {
        let t = self.theme.clone();
        let gap = 12.0;
        let across = ((width + gap) / (200.0 + gap)).floor().max(1.0) as usize;
        let wide = (width + gap) / across as f32 - gap;
        let mut y = at.y;
        for line in rows.chunks(across) {
            let pictures: Vec<_> = line.iter().map(|r| self.card_picture(ui.ctx(), r.node)).collect();
            let top = if pictures.iter().any(Option::is_some) { 110.0 } else { 0.0 };
            let tall = top + 112.0;
            for (i, (row, tex)) in line.iter().zip(pictures).enumerate() {
                let rect = Rect::from_min_size(pos2(at.x + i as f32 * (wide + gap), y), vec2(wide, tall));
                let r = ui.interact(rect, Id::new(("card", row.uid)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let name = self.ws.title(row.node);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, format!("Card {name}")));
                ui.painter().rect(rect, 8.0, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
                if self.selected.contains(&row.uid) {
                    ui.painter().rect_filled(rect, 8.0, t.selection);
                }
                if let Some(tex) = tex {
                    // The picture fills its band, cut evenly on its longer side.
                    let band = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(wide - 2.0, top - 1.0));
                    let (s, b) = (tex.size_vec2(), band.size());
                    let k = (b.x / s.x).max(b.y / s.y);
                    let uv = Rect::from_center_size(pos2(0.5, 0.5), b / (s * k));
                    egui::Image::new(&tex).uv(uv).corner_radius(CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }).paint_at(ui, band);
                }
                let inner = rect.shrink(12.0);
                let clip = ui.painter().with_clip_rect(rect.shrink(4.0));
                let g = clip.layout(name, theme::semibold(14.0), t.ink, inner.width());
                let mut ty = rect.top() + top + 10.0;
                let h = g.size().y.min(38.0);
                clip.with_clip_rect(Rect::from_min_size(pos2(inner.left(), ty), vec2(inner.width(), h))).galley(pos2(inner.left(), ty), g, t.ink);
                ty += h + 4.0;
                let under = std::iter::once(row.beside.clone()).filter(|b| !b.is_empty()).chain(self.ws.rows(row.node).map(|k| self.ws.title(k)));
                for text in under.take_while(|_| true).take(3) {
                    if ty > rect.bottom() - 20.0 {
                        break;
                    }
                    let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(12.5), t.muted);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(inner.width());
                    clip.galley(pos2(inner.left(), ty), clip.layout_job(job), t.muted);
                    ty += 18.0;
                }
                if r.secondary_clicked() {
                    acts.menu = r.interact_pointer_pos().map(|p| (row.clone(), p));
                } else if r.clicked() {
                    acts.open = Some(row.node);
                }
            }
            y += tall + gap;
        }
        y - at.y
    }

    fn card_picture(&mut self, ctx: &egui::Context, node: Key) -> Option<egui::TextureHandle> {
        let texts: Vec<String> = std::iter::once(node).chain(self.ws.rows(node).map(|k| self.ws.shown(k))).map(|k| self.ws.block(k).content.clone()).collect();
        texts.iter().find_map(|c| self.picture_in(ctx, c))
    }

    fn picture_path(&self, text: &str) -> Option<std::path::PathBuf> {
        let path = text.split("[[file:").nth(1)?.split([']', '[']).next()?;
        let ext = path.rsplit('.').next()?.to_lowercase();
        matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "pdf").then(|| self.ws.dir.join(path))
    }

    /// The picture a text links to in the workspace, read once and kept small enough to draw.
    fn picture_in(&mut self, ctx: &egui::Context, text: &str) -> Option<egui::TextureHandle> {
        let at = self.picture_path(text)?;
        let path = at.display().to_string();
        if let Some(known) = self.images.get(&at) {
            return known.clone();
        }
        if is_pdf(&path) {
            // It comes in when it is drawn.
            self.images.insert(at.clone(), None);
            let (to, ctx) = (self.covers.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(page) = crate::pdf::first_page(&at, 1000, crate::pdf::side(&ctx)) {
                    let _ = to.send((at, page));
                    ctx.request_repaint();
                }
            });
            return None;
        }
        let read = image::ImageReader::open(&at).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()).map(|i| {
            let i = if i.width().max(i.height()) > 1600 { i.thumbnail(1600, 1600) } else { i }.to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            ctx.load_texture(path, egui::ColorImage::from_rgba_unmultiplied(size, &i), egui::TextureOptions::LINEAR)
        });
        self.images.insert(at, read.clone());
        read
    }
}

type Cover = (std::path::PathBuf, egui::ColorImage);

pub(crate) struct Covers(std::sync::mpsc::Sender<Cover>, std::sync::mpsc::Receiver<Cover>);

impl Default for Covers {
    fn default() -> Self {
        let (a, b) = std::sync::mpsc::channel();
        Self(a, b)
    }
}

impl Aleph {
    /// Takes in the first pages drawn since the last frame.
    pub(crate) fn tick_covers(&mut self, ctx: &egui::Context) {
        for (at, page) in self.covers.1.try_iter() {
            let tex = ctx.load_texture(at.display().to_string(), page, egui::TextureOptions::LINEAR);
            self.images.insert(at, Some(tex));
        }
    }
}

fn item_id(item: &Item, n: usize) -> u64 {
    match item {
        Item::Row(r) => r.uid,
        Item::Fold(_, _, uid, _) => *uid ^ 1,
        Item::Path(uid, ..) => *uid ^ 2,
        Item::Field(_, _, uid, f, ..) => {
            let mut h = DefaultHasher::new();
            (uid, &f.name, f.values.len()).hash(&mut h);
            h.finish()
        }
        _ => n as u64,
    }
}

/// The wave under a word no dictionary has.
fn wave(ui: &Ui, word: Rect, look: Look, color: egui::Color32) {
    let y = word.center().y + look.size * 0.62;
    let n = (word.width() / 2.0).ceil() as usize;
    let points = (0..=n).map(|i| pos2((word.left() + i as f32 * 2.0).min(word.right()), y + if i % 2 == 0 { 0.8 } else { -0.8 })).collect();
    ui.painter().add(egui::Shape::line(points, Stroke::new(1.0, color)));
}
