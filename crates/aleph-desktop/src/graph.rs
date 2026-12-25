//! The nodes and the links between them, laid out by springs: all of them, or
//! those around one. What is close pushes one by one, what is far as a group
//! (Barnes and Hut), so thousands of nodes settle while you watch.

use crate::app::{Aleph, Page};
use crate::theme::{self, Theme};
use aleph_core::{Key, Workspace, dates, search};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use std::collections::{HashMap, HashSet};

/// More links than this and a node isn't walked through: everything meets there.
const BUSY: usize = 50;

#[derive(Clone, PartialEq)]
pub struct Shows {
    pub tags: bool,
    pub options: bool,
    pub untagged: bool,
    pub days: bool,
    /// Only what is around the node chosen, this many links away.
    pub local: Option<usize>,
}

impl Default for Shows {
    fn default() -> Self {
        Self { tags: true, options: false, untagged: true, days: true, local: None }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Node,
    Tag,
    Option,
    Day,
}

struct Dot {
    key: Key,
    name: String,
    at: Pos2,
    speed: Vec2,
    links: usize,
    kind: Kind,
    color: Option<Color32>,
}

pub struct Graph {
    dots: Vec<Dot>,
    links: Vec<(usize, usize)>,
    near: Vec<Vec<usize>>,
    pan: Vec2,
    zoom: f32,
    heat: f32,
    held: Option<usize>,
    shows: Shows,
    around: Option<Key>,
    /// Frames until it is brought into view, once it has spread.
    fit: u32,
}

/// The node a row's links are counted for: its page, its day, or itself when it is tagged.
fn owner(ws: &Workspace, from: Key) -> Key {
    let path = ws.path_to(from);
    let own = path.iter().rev().chain([&from]).copied().find(|k| !ws.block(*k).tags.is_empty());
    let own = if ws.block(from).tags.is_empty() { own } else { Some(from) };
    ws.shown(own.unwrap_or_else(|| path.get(1).copied().unwrap_or(from)))
}

impl Graph {
    fn new(app: &Aleph) -> Self {
        let ws = &app.ws;
        let shows = app.graph_shows.clone();
        let tags = ws.root("tags.org");
        let fields = ws.root("properties.org");
        let kind = |k: Key| {
            let root = ws.root_of(k);
            if Some(root) == tags {
                Kind::Tag
            } else if Some(root) == fields {
                Kind::Option
            } else if dates::read_day(&ws.block(k).content).is_some_and(|d| ws.day(d) == Some(k)) {
                Kind::Day
            } else {
                Kind::Node
            }
        };
        let mut pairs: Vec<(Key, Key)> = vec![];
        for to in ws.keys().filter(|k| ws.id(*k).is_some() && !ws.is_file(*k)) {
            pairs.extend(ws.mentions(to).into_iter().chain(ws.places(to)).map(|from| (owner(ws, from), to)));
            if shows.tags {
                pairs.extend(ws.block(to).tags.iter().filter_map(|t| Some((to, ws.tag_node(t)?))));
            }
        }
        let shown = |k: Key| {
            if ws.is_file(k) || ws.block(k).content.trim().is_empty() {
                return false;
            }
            match kind(k) {
                Kind::Tag => shows.tags,
                Kind::Option => shows.options,
                Kind::Day => shows.days,
                Kind::Node => shows.untagged || !ws.block(k).tags.is_empty(),
            }
        };
        pairs.retain(|(a, b)| a != b && shown(*a) && shown(*b));
        pairs.iter_mut().for_each(|p| *p = (p.0.min(p.1), p.0.max(p.1)));
        pairs.sort();
        pairs.dedup();
        let mut near: HashMap<Key, Vec<Key>> = HashMap::new();
        for (a, b) in &pairs {
            near.entry(*a).or_default().push(*b);
            near.entry(*b).or_default().push(*a);
        }
        let mut keys: Vec<Key> = near.keys().copied().collect();
        let around = app.graph_on;
        if let (Some(depth), Some(focus)) = (shows.local, around) {
            let mut found = HashSet::from([focus]);
            let mut edge = vec![focus];
            for _ in 0..depth {
                let walk = |k: &Key| near.get(k).filter(|n| *k == focus || n.len() <= BUSY).cloned().unwrap_or_default();
                edge = edge.iter().flat_map(walk).filter(|k| found.insert(*k)).collect();
            }
            keys = found.into_iter().filter(|k| near.contains_key(k)).collect();
        }
        keys.sort_by_key(|k| (std::cmp::Reverse(near[k].len()), *k));
        let index: HashMap<Key, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        let links: Vec<(usize, usize)> = pairs.iter().filter_map(|(a, b)| Some((*index.get(a)?, *index.get(b)?))).collect();
        let color = |k: Key| {
            let b = ws.block(k);
            let tag = if kind(k) == Kind::Tag { Some(&b.content) } else { b.tags.first() };
            tag.map(|t| app.theme.tag(t, ws.tag_color(t).as_deref()))
        };
        let dots = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                // A sunflower's spiral: spread evenly, and the same each time.
                let (r, a) = (26.0 * (i as f32 + 0.5).sqrt(), i as f32 * 2.399_963);
                let mut name: String = ws.title(*key).chars().take(80).collect();
                if kind(*key) == Kind::Tag {
                    name = format!("#{}", name.replace('_', " "));
                }
                Dot { key: *key, name, at: pos2(r * a.cos(), r * a.sin()), speed: Vec2::ZERO, links: near[key].len(), kind: kind(*key), color: color(*key) }
            })
            .collect::<Vec<_>>();
        let mut beside = vec![vec![]; dots.len()];
        for (a, b) in &links {
            beside[*a].push(*b);
            beside[*b].push(*a);
        }
        Self { dots, links, near: beside, pan: Vec2::ZERO, zoom: 1.0, heat: 1.0, held: None, shows, around, fit: 90 }
    }

    fn step(&mut self) {
        let tree = Tree::new(&self.dots);
        let push = |i: usize| {
            let at = self.dots[i].at;
            tree.push(at) - at.to_vec2() * 0.012
        };
        let n = self.dots.len();
        let mut force = vec![Vec2::ZERO; n];
        let threads = if n > 1500 { std::thread::available_parallelism().map_or(1, |p| p.get().min(4)) } else { 1 };
        std::thread::scope(|s| {
            for (c, part) in force.chunks_mut(n.div_ceil(threads).max(1)).enumerate() {
                let push = &push;
                let mut work = move || part.iter_mut().enumerate().for_each(|(i, f)| *f = push(c * n.div_ceil(threads) + i));
                if threads == 1 { work() } else { drop(s.spawn(work)) }
            }
        });
        for (a, b) in &self.links {
            let d = self.dots[*b].at - self.dots[*a].at;
            // A busy node's many links pull each of its own, and it hardly at all.
            let (la, lb) = (self.near[*a].len() as f32, self.near[*b].len() as f32);
            let f = d.normalized() * (d.length() - 70.0) * 0.16 / la.min(lb).max(1.0);
            force[*a] += f * (lb / (la + lb)) * 2.0;
            force[*b] -= f * (la / (la + lb)) * 2.0;
        }
        for (i, dot) in self.dots.iter_mut().enumerate() {
            dot.speed = (dot.speed + force[i] * self.heat) * 0.72;
            if self.held != Some(i) {
                dot.at += dot.speed.clamp(Vec2::splat(-24.0), Vec2::splat(24.0));
            }
        }
        self.heat *= 0.985;
    }

    fn zoom_to_fit(&mut self, room: Vec2) {
        let mut all = Rect::NOTHING;
        self.dots.iter().for_each(|d| all.extend_with(d.at));
        if all.is_positive() {
            let space = room - vec2(120.0, 120.0);
            self.zoom = (space.x / all.width()).min(space.y / all.height()).clamp(0.05, 1.4);
            self.pan = -all.center().to_vec2() * self.zoom;
        }
    }
}

/// A square of the plane, what is in it as one weight at its middle.
struct Cell {
    mid: Vec2,
    weight: f32,
    side: f32,
    /// The first of its four quarters, or 0.
    parts: usize,
}

struct Tree(Vec<Cell>);

impl Tree {
    fn new(dots: &[Dot]) -> Self {
        let mut all = Rect::from_min_size(pos2(-1.0, -1.0), Vec2::splat(2.0));
        dots.iter().for_each(|d| all.extend_with(d.at));
        let side = all.width().max(all.height()) + 1.0;
        let mut t = Self(vec![Cell { mid: Vec2::ZERO, weight: 0.0, side, parts: 0 }]);
        for d in dots {
            t.put(all.min, d.at);
        }
        for c in &mut t.0 {
            c.mid /= c.weight.max(1.0);
        }
        t
    }

    fn put(&mut self, corner: Pos2, at: Pos2) {
        let (mut i, mut corner) = (0, corner);
        loop {
            let side = self.0[i].side;
            let was = self.0[i].weight;
            let held = self.0[i].mid;
            self.0[i].weight += 1.0;
            self.0[i].mid += at.to_vec2();
            // Two on one spot stay together rather than split the plane forever.
            if was == 0.0 || side < 1.0 {
                return;
            }
            let half = side / 2.0;
            let quarter = |p: Vec2| usize::from(p.x >= corner.x + half) + 2 * usize::from(p.y >= corner.y + half);
            if self.0[i].parts == 0 {
                self.0[i].parts = self.0.len();
                self.0.extend((0..4).map(|_| Cell { mid: Vec2::ZERO, weight: 0.0, side: half, parts: 0 }));
                let own = self.0[i].parts + quarter(held);
                self.0[own].mid = held;
                self.0[own].weight = 1.0;
            }
            let q = quarter(at.to_vec2());
            corner += vec2((q % 2) as f32 * half, (q / 2) as f32 * half);
            i = self.0[i].parts + q;
        }
    }

    fn push(&self, at: Pos2) -> Vec2 {
        let mut out = Vec2::ZERO;
        let mut open = vec![0];
        while let Some(i) = open.pop() {
            let c = &self.0[i];
            if c.weight == 0.0 {
                continue;
            }
            let d = at.to_vec2() - c.mid;
            let far = d.length_sq();
            if c.parts == 0 || c.side * c.side < far * 0.8 {
                out += d * (c.weight * 9000.0 / far.max(60.0) / far.sqrt().max(1.0));
            } else {
                open.extend(c.parts..c.parts + 4);
            }
        }
        out
    }
}

impl Aleph {
    pub fn graph_page(&mut self, ui: &mut Ui) {
        let fresh = |g: &Graph| g.shows == self.graph_shows && (g.shows.local.is_none() || g.around == self.graph_on);
        let mut g = self.graph.take().filter(fresh).unwrap_or_else(|| Graph::new(self));
        let t = self.theme.clone();
        let (rect, back) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if g.dots.is_empty() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No node links to another yet. Type @ in a row to link one.", FontId::proportional(14.0), t.muted);
        }
        if g.heat > 0.02 {
            let start = std::time::Instant::now();
            // A small graph settles in a blink, a big one as fast as the screen draws.
            while g.heat > 0.02 && start.elapsed().as_millis() < 6 {
                g.step();
            }
            ui.ctx().request_repaint();
        }
        if g.fit > 0 {
            g.fit = if g.heat > 0.02 { g.fit - 1 } else { 0 };
            g.zoom_to_fit(rect.size());
        }
        let card = Rect::from_min_size(rect.right_top() + vec2(-216.0, 8.0), vec2(200.0, 262.0));
        let hover = back.hover_pos().filter(|p| !card.contains(*p));
        if let Some(p) = hover {
            let zoom = ui.input(|i| i.zoom_delta() * (1.0 + i.smooth_scroll_delta().y * 0.003));
            if zoom != 1.0 {
                g.fit = 0;
            }
            let from = p - rect.center() - g.pan;
            g.pan -= from * (zoom - 1.0);
            g.zoom = (g.zoom * zoom).clamp(0.05, 6.0);
        }
        let (pan, zoom) = (g.pan, g.zoom);
        let place = |p: Pos2| rect.center() + pan + p.to_vec2() * zoom;
        let size = |links: usize| (3.0 + (links as f32).sqrt() * 1.5) * zoom.sqrt();
        let under = hover.and_then(|p| g.dots.iter().position(|d| place(d.at).distance(p) < size(d.links) + 4.0));
        // The node it was opened on stays lit until the pointer is on another.
        let over = under.or_else(|| self.graph_on.and_then(|k| g.dots.iter().position(|d| d.key == k)));
        if back.drag_started() {
            g.held = under;
            g.fit = 0;
        }
        match g.held {
            Some(i) if back.dragged() => {
                g.dots[i].at += back.drag_delta() / zoom;
                g.heat = g.heat.max(0.3);
            }
            _ if back.dragged() => g.pan += back.drag_delta(),
            _ => g.held = None,
        }
        let sought = search::fold(self.graph_find.trim());
        let found = |d: &Dot| !sought.is_empty() && search::fold(&d.name).contains(&sought);
        let near: HashSet<usize> = over.map_or_else(HashSet::new, |o| g.near[o].iter().copied().chain([o]).collect());
        let lit = |i: usize| if sought.is_empty() { over.is_none() || near.contains(&i) } else { found(&g.dots[i]) || under.is_some_and(|_| near.contains(&i)) };
        let p = ui.painter().with_clip_rect(rect);
        for (a, b) in &g.links {
            let (pa, pb) = (place(g.dots[*a].at), place(g.dots[*b].at));
            if !rect.intersects(Rect::from_two_pos(pa, pb)) {
                continue;
            }
            let on = over.is_some_and(|o| o == *a || o == *b);
            p.line_segment([pa, pb], Stroke::new(if on { 1.4 } else { 1.0 }, if on { t.accent } else { t.rule }));
        }
        for (i, d) in g.dots.iter().enumerate() {
            let c = place(d.at);
            if !rect.expand(80.0).contains(c) {
                continue;
            }
            let on = lit(i);
            let own = d.color.unwrap_or(if d.kind == Kind::Day { t.faint } else { t.muted });
            let color = if !on { t.ghost } else if over == Some(i) || found(d) { t.accent } else { own };
            let r = size(d.links);
            match d.kind {
                Kind::Tag => {
                    p.circle(c, r, t.surface, Stroke::new(2.0, color));
                }
                Kind::Option => {
                    p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.7)), 2.0, color);
                }
                _ => {
                    p.circle_filled(c, r, color);
                }
            }
            // The names that fit: a busy node's first, all of them close up.
            let named = zoom > 1.2 || (d.links as f32) * zoom * zoom > 6.0 || (near.contains(&i) && over.is_some()) || found(d);
            if named && (on || zoom > 1.2) {
                let short: String = d.name.chars().take(28).collect();
                p.text(c + vec2(0.0, r + 3.0), Align2::CENTER_TOP, short, FontId::proportional(12.0), if on { t.ink } else { t.ghost });
            }
        }
        if under.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        // With the local graph on, a click looks around the node; opening it takes two.
        let hit = under.map(|i| g.dots[i].key);
        let local = g.shows.local.is_some();
        self.graph_card(ui, card, &t, &mut g);
        self.graph = Some(g);
        ui.interact(rect, Id::new("graph"), Sense::hover());
        if let Some(key) = hit {
            if back.double_clicked() || (back.clicked() && !local) {
                self.go_node(key);
            } else if back.clicked() {
                self.graph_on = Some(key);
            }
        }
    }

    /// What is shown of it: Aleph's card, in the corner.
    fn graph_card(&mut self, ui: &mut Ui, at: Rect, t: &Theme, g: &mut Graph) {
        ui.painter().rect(at, 10.0, t.surface, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
        let find = Rect::from_min_size(at.min + vec2(12.0, 10.0), vec2(176.0, 26.0));
        let edit = egui::TextEdit::singleline(&mut self.graph_find).hint_text("Find a node…").font(FontId::proportional(13.0));
        ui.put(find, edit);
        let mut y = find.bottom() + 8.0;
        let switch = |name: &str, on: bool, y: &mut f32| {
            let r = Rect::from_min_size(pos2(at.left() + 12.0, *y), vec2(176.0, 26.0));
            let hit = ui.interact(r, Id::new(("graph", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), t.ink);
            let track = Rect::from_min_size(pos2(r.right() - 28.0, r.center().y - 8.0), vec2(28.0, 16.0));
            ui.painter().rect_filled(track, 8.0, if on { t.accent } else { t.rule });
            ui.painter().circle_filled(pos2(if on { track.right() - 8.0 } else { track.left() + 8.0 }, track.center().y), 6.0, t.surface);
            *y += 28.0;
            hit.clicked()
        };
        let mut s = self.graph_shows.clone();
        if switch("Local graph", s.local.is_some(), &mut y) {
            s.local = if s.local.is_some() { None } else { Some(2) };
        }
        for (name, on) in [("Show tags", &mut s.tags), ("Show options", &mut s.options), ("Show untagged", &mut s.untagged), ("Show days", &mut s.days)] {
            if switch(name, *on, &mut y) {
                *on = !*on;
            }
        }
        let small = |ui: &Ui, x: f32, y: f32, name: &str, on: bool| {
            let laid = ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.0), if on { t.accent } else { t.muted });
            let r = Rect::from_min_size(pos2(x, y), laid.size() + vec2(16.0, 8.0));
            let hit = ui.interact(r, Id::new(("graph", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
            if hit.hovered() || on {
                ui.painter().rect_filled(r, 6.0, t.hover);
            }
            ui.painter().galley(r.min + vec2(8.0, 4.0), laid, t.ink);
            hit.clicked()
        };
        if small(ui, at.left() + 4.0, at.bottom() - 32.0, "Zoom to fit", false) {
            g.fit = 1;
        }
        match s.local {
            Some(depth) => {
                let said = match self.graph_on.and_then(|k| self.ws.get(k).map(|_| self.ws.title(k))) {
                    Some(name) => format!("Around {}", name.chars().take(20).collect::<String>()),
                    None => "Click a node to focus on it".into(),
                };
                ui.painter().text(pos2(at.left() + 12.0, y + 8.0), Align2::LEFT_CENTER, said, FontId::proportional(theme::SMALL), t.muted);
                for d in 1..=3 {
                    if small(ui, at.right() - 96.0 + d as f32 * 22.0, at.bottom() - 32.0, &d.to_string(), depth == d) {
                        s.local = Some(d);
                    }
                }
            }
            None => {
                ui.painter().text(pos2(at.left() + 12.0, y + 8.0), Align2::LEFT_CENTER, format!("{} nodes, {} links", g.dots.len(), g.links.len()), FontId::proportional(theme::SMALL), t.muted);
            }
        }
        self.graph_shows = s;
    }

    pub fn show_in_graph(&mut self, key: Key) {
        self.go(Page::Graph);
        self.graph_on = Some(key);
        self.graph_shows.local = Some(2);
    }
}
