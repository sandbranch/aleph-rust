//! The sidebar's lists, Pinned and Recent: each node a row whose bullet opens
//! its rows, with its own menu, and pins that drag to a new place
//! (`SidebarPinnedTree.tsx`). What is open is kept between runs.

use crate::app::{Aleph, Row};
use crate::ask::Ask;
use crate::emoji::Label;
use crate::theme;
use aleph_core::Key;
use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Rect, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

const LINE: f32 = 29.0;
const HEAD: f32 = 26.0;
const STEP: f32 = 16.0;
/// The list a menu's row is from, where a page's row has the row above it.
pub(crate) const PIN: u64 = 1;
pub(crate) const IN_TREE: u64 = 2;
/// What a row's text or place on a page is needed for.
const ON_A_PAGE: [&str; 2] = ["row.note", "row.new-child"];

type Found = (Option<f64>, Vec<Key>);

#[derive(Default)]
pub struct Tree {
    /// The rows open and the lists folded, each by the ids down to it.
    pub open: BTreeSet<String>,
    /// The pin or the list dragged: its place in the list, and how far the pointer took it.
    held: Option<(Held, f32)>,
    /// When a drag last ended, for the rows still on their way.
    let_go: f64,
    /// The rows a search finds, and the change they were found after.
    found: RefCell<HashMap<Key, Found>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Pin(Key),
    List(usize),
}

struct Line {
    node: Key,
    path: String,
    depth: usize,
    has: bool,
    open: bool,
}

enum Do {
    Go(Key),
    Tab(Key),
    Side(Key),
    Fold(String),
    Menu(Row, egui::Pos2),
}

impl Tree {
    pub(crate) fn forget_found(&self) {
        self.found.borrow_mut().clear();
    }
}

impl Aleph {
    pub(crate) fn fits_the_tree(r: &Row, action: &str) -> bool {
        !(matches!(r.up, PIN | IN_TREE) && ON_A_PAGE.contains(&action) || r.up == PIN && action == "row.delete")
    }

    /// The rows under a node in the sidebar: its own, or what a search finds.
    fn tree_rows(&self, node: Key) -> Vec<Key> {
        if !self.ws.block(node).is_search() {
            return self.ws.rows(node).map(|k| self.ws.shown(k)).filter(|k| !self.ws.is_trashed(*k)).collect();
        }
        let mut found = self.tree.found.borrow_mut();
        // Typing rests before a search reads the folder again.
        let resting = self.unlinked_old.is_none_or(|at| self.now - at > 0.6);
        match found.get(&node) {
            Some((at, all)) if *at == self.unlinked_old || !resting => all.iter().copied().filter(|k| self.ws.get(*k).is_some() && !self.ws.is_trashed(*k)).collect(),
            _ => found.entry(node).insert_entry((self.unlinked_old, self.results(node).unwrap_or_default())).get().1.clone(),
        }
    }

    fn tree_lines(&self, node: Key, path: String, above: &mut Vec<Key>, out: &mut Vec<Line>) {
        let has = !above.contains(&node) && (self.ws.block(node).is_search() || self.ws.rows(node).next().is_some());
        let open = has && self.tree.open.contains(&path);
        out.push(Line { node, path: path.clone(), depth: above.len(), has, open });
        if open {
            above.push(node);
            for k in self.tree_rows(node) {
                let id = self.ws.id(k).unwrap_or_default();
                self.tree_lines(k, format!("{path}/{id}"), above, out);
            }
            above.pop();
        }
    }

    pub(crate) fn sidebar_lists(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (count, mut lists) = self.ws.settings.sidebar();
        let mut acts: Vec<Do> = vec![];
        let mut heads: Vec<(usize, f32)> = vec![];
        let favorites = self.ws.root("favorites.org");
        for (n, (id, shown)) in lists.iter().enumerate() {
            let pinned = id == "pinned";
            // A pin is its line in the favorites; a recent node is itself.
            let keys: Vec<Key> = match (shown, pinned) {
                (false, _) => vec![],
                (_, true) => favorites.map_or(vec![], |k| self.ws.rows(k).filter(|k| !self.ws.is_trashed(self.ws.shown(*k))).collect()),
                _ => self.recent_ids().iter().filter_map(|i| self.ws.find(i)).filter(|k| !self.ws.is_trashed(*k)).take(count).collect(),
            };
            if keys.is_empty() {
                continue;
            }
            let name = if pinned { "Pinned" } else { "Recent" };
            ui.add_space(12.0);
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::click_and_drag());
            let folded = self.tree.open.contains(&format!("folded:{id}"));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, name));
            let off = self.drag_of(&r, Held::List(n)).unwrap_or(0.0);
            ui.painter().text(rect.left_center() + vec2(10.0, off), Align2::LEFT_CENTER, name, theme::semibold(12.0), t.faint);
            if folded || r.hovered() {
                let c = rect.right_center() + vec2(-14.0, off);
                let v = if folded { [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)] } else { [vec2(-3.5, -1.5), vec2(0.0, 2.0), vec2(3.5, -1.5)] };
                ui.painter().add(Shape::line(v.map(|v| c + v).to_vec(), Stroke::new(1.3, t.faint)));
            }
            heads.push((n, rect.center().y));
            if r.clicked() {
                acts.push(Do::Fold(format!("folded:{id}")));
            }
            r.on_hover_cursor(CursorIcon::PointingHand);
            if !folded {
                self.tree_list(ui, id, &keys, pinned.then_some(favorites).flatten(), &mut acts);
            }
        }
        // A list let go past the middle of the other's head takes its place.
        if let Some((Held::List(n), by)) = self.tree.held
            && ui.input(|i| !i.pointer.primary_down())
        {
            self.tree.held = None;
            let from = heads.iter().find(|h| h.0 == n).map(|h| h.1);
            if let Some(from) = from
                && let Some(to) = heads.iter().filter(|h| h.0 != n).find(|h| (h.1 < from && from + by < h.1) || (h.1 > from && from + by > h.1)).map(|h| h.0)
            {
                lists.swap(n, to);
                let wrote = self.ws.settings.set_sidebar(count, &lists);
                self.set_kept(wrote);
            }
        }
        for act in acts {
            match act {
                Do::Go(k) => self.go_node(k),
                Do::Tab(k) => self.new_tab(self.page_of(k)),
                Do::Side(k) => self.open_to_side(self.page_of(k)),
                Do::Fold(path) => {
                    if !self.tree.open.remove(&path) {
                        self.tree.open.insert(path);
                    }
                    self.keep_settings();
                }
                Do::Menu(row, at) => {
                    self.menu = Some(row);
                    self.asking_at = Some(at);
                    self.asked_now = true;
                    self.on_link = None;
                    self.ask(Ask::Menu);
                }
            }
        }
    }

    /// How far something is dragged, begun by this press or by one before.
    fn drag_of(&mut self, r: &egui::Response, what: Held) -> Option<f32> {
        if r.drag_started_by(egui::PointerButton::Primary) {
            self.tree.held = Some((what, 0.0));
        }
        let by = r.total_drag_delta().map(|d| d.y);
        match &mut self.tree.held {
            Some((h, off)) if *h == what => {
                *off = by.unwrap_or(*off);
                Some(*off)
            }
            _ => None,
        }
    }

    /// One list, laid out by hand so that a pin on the move can pass the others.
    fn tree_list(&mut self, ui: &mut Ui, id: &str, keys: &[Key], favorites: Option<Key>, acts: &mut Vec<Do>) {
        let mut tops: Vec<(Key, Vec<Line>)> = keys
            .iter()
            .map(|k| {
                let node = self.ws.shown(*k);
                let mut lines = vec![];
                self.tree_lines(node, format!("{id}/{}", self.ws.id(node).unwrap_or_default()), &mut vec![], &mut lines);
                (*k, lines)
            })
            .collect();
        let tall = |l: &[Line]| l.len() as f32 * LINE;
        let all: f32 = tops.iter().map(|x| tall(&x.1)).sum();
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), all), Sense::hover());
        let mut lifted = None;
        if favorites.is_some()
            && let Some((Held::Pin(k), by)) = self.tree.held
            && let Some(from) = tops.iter().position(|x| x.0 == k)
        {
            // Held inside the list; the others make room as its middle passes theirs.
            let was: f32 = tops[..from].iter().map(|x| tall(&x.1)).sum();
            let own = tops.remove(from);
            let top = (was + by).clamp(0.0, all - tall(&own.1));
            let middle = top + tall(&own.1) / 2.0;
            let mut y = 0.0;
            let mut to = 0;
            for (i, x) in tops.iter().enumerate() {
                let h = tall(&x.1);
                // Where it stands now: above the one dragged, or moved down by it.
                let here = if i < from { y } else { y + tall(&own.1) };
                if here + h / 2.0 < middle {
                    to = i + 1;
                }
                y += h;
            }
            lifted = Some((k, top));
            tops.insert(to, own);
            if ui.input(|i| !i.pointer.primary_down()) {
                self.tree.held = None;
                self.tree.let_go = self.now;
                lifted = None;
                if to != from {
                    self.drop_pin(k, tops.get(to + 1).map(|x| x.0));
                }
            }
        }
        let moving = lifted.is_some() || self.now - self.tree.let_go < 0.3;
        let mut y = 0.0;
        let mut spots = vec![];
        for (k, lines) in tops {
            let at = match lifted {
                Some((l, top)) if l == k => top,
                _ => ui.ctx().animate_value_with_time(Id::new(("pin", id, k)), y, if moving { 0.12 } else { 0.0 }),
            };
            y += tall(&lines);
            spots.push((k, at, lines));
        }
        // The one held is drawn over the others.
        spots.sort_by_key(|s| lifted.is_some_and(|l| l.0 == s.0));
        for (key, at, lines) in spots {
            let own = Rect::from_min_size(area.min + vec2(0.0, at), vec2(area.width(), tall(&lines)));
            if lifted.is_some_and(|l| l.0 == key) {
                ui.painter().rect_filled(own, 7.0, self.theme.surface);
            }
            for (i, line) in lines.iter().enumerate() {
                let rect = Rect::from_min_size(own.min + vec2(0.0, i as f32 * LINE), vec2(own.width(), LINE));
                self.tree_line(ui, line, rect, (favorites.is_some() && i == 0).then_some(key), acts);
            }
        }
    }

    fn drop_pin(&mut self, pin: Key, before: Option<Key>) {
        let Some(root) = self.ws.root("favorites.org") else { return };
        let at = before.and_then(|k| self.ws.place(k)).map_or(usize::MAX, |p| p.1);
        self.ws.end_typing();
        let at = at.min(self.ws.get(root).map_or(0, |n| n.children.len()));
        if self.ws.move_to(pin, root, at) {
            self.done(None);
        }
    }

    fn tree_line(&mut self, ui: &mut Ui, line: &Line, rect: Rect, pin: Option<Key>, acts: &mut Vec<Do>) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let t = self.theme.clone();
        let name = self.ws.title(line.node);
        let on = self.page == self.page_of(line.node);
        let r = ui.interact(rect, Id::new(("tree", &line.path)), if pin.is_some() { Sense::click_and_drag() } else { Sense::click() });
        r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, &name));
        let c = pos2(rect.left() + 18.0 + line.depth as f32 * STEP, rect.center().y);
        let b = ui.interact(Rect::from_center_size(c, vec2(22.0, LINE)), Id::new(("tree bullet", &line.path)), Sense::click());
        b.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, format!("{} {name} in the sidebar", if line.open { "Fold" } else { "Unfold" })));
        if on || r.hovered() || b.hovered() {
            ui.painter().rect_filled(rect, 7.0, t.ink.gamma_multiply(if on { 0.10 } else { 0.05 }));
        }
        let block = self.ws.block(line.node);
        let tint = block.tags.first().map(|tag| t.tag(tag, self.ws.tag_color(tag).as_deref()));
        let dot = tint.map_or(t.faint, |c| c.gamma_multiply(0.75));
        let p = ui.painter();
        if b.hovered() && line.has {
            p.circle_filled(c, 8.0, t.hover);
        } else if line.has && !line.open {
            p.circle_filled(c, 8.0, tint.map_or(t.rule, |c| c.gamma_multiply(0.18)));
        }
        if let Some(e) = self.ws.setting(line.node, "ICON") {
            crate::emoji::one(p, &e, c, 15.0, t.ink);
        } else if block.is_search() {
            let s = Stroke::new(1.3, t.muted);
            p.circle_stroke(c - Vec2::splat(0.8), 3.2, s);
            p.line_segment([c + Vec2::splat(1.6), c + Vec2::splat(4.0)], s);
        } else {
            p.circle_filled(c, 3.0, dot);
        }
        let font = if on { theme::semibold(14.5) } else { FontId::proportional(14.5) };
        let left = c.x + 17.0;
        let g = Label::new(p, &name, font, t.ink, rect.right() - left - 8.0);
        let y = rect.center().y - g.size().y / 2.0;
        g.paint(p, pos2(left, y));

        if let Some(k) = pin {
            self.drag_of(&r, Held::Pin(k));
        }
        if r.secondary_clicked() || b.secondary_clicked() {
            let up = if pin.is_some() { PIN } else { IN_TREE };
            // Its place on a page isn't this list's to change.
            let row = Row { uid: 0, key: line.node, node: line.node, depth: line.depth, up, found: true, doc: false, beside: String::new() };
            acts.push(Do::Menu(row, pos2(c.x, rect.bottom())));
        } else if b.clicked() && line.has {
            acts.push(Do::Fold(line.path.clone()));
        } else if r.clicked() || b.clicked() {
            let m = ui.input(|i| i.modifiers);
            acts.push(if m.command { Do::Tab(line.node) } else if m.shift { Do::Side(line.node) } else { Do::Go(line.node) });
        }
        b.on_hover_cursor(CursorIcon::PointingHand);
        r.on_hover_cursor(CursorIcon::PointingHand);
    }
}
