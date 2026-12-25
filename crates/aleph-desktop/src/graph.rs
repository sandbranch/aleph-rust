//! The nodes and the links between them, laid out by springs.

use crate::app::Aleph;
use aleph_core::Key;
use eframe::egui::{Align2, CursorIcon, FontId, Id, Pos2, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;

/// More than this and the picture says nothing: the most linked are shown.
const MOST: usize = 600;

struct Dot {
    key: Key,
    name: String,
    at: Pos2,
    speed: Vec2,
    links: usize,
}

pub struct Graph {
    dots: Vec<Dot>,
    links: Vec<(usize, usize)>,
    pan: Vec2,
    zoom: f32,
    heat: f32,
    held: Option<usize>,
}

impl Graph {
    fn new(app: &Aleph) -> Self {
        let ws = &app.ws;
        // A row belongs to its page or its day; the link drawn is between those and what is linked.
        let mut pairs: Vec<(Key, Key)> = vec![];
        for to in ws.keys().filter(|k| ws.id(*k).is_some()) {
            for from in ws.mentions(to) {
                let page = ws.path_to(from).get(1).copied().unwrap_or(from);
                if page != to {
                    pairs.push((page, to));
                }
            }
        }
        pairs.sort();
        pairs.dedup();
        let mut count: HashMap<Key, usize> = HashMap::new();
        pairs.iter().for_each(|(a, b)| {
            *count.entry(*a).or_default() += 1;
            *count.entry(*b).or_default() += 1;
        });
        let mut keys: Vec<(Key, usize)> = count.into_iter().collect();
        keys.sort_by_key(|(k, n)| (std::cmp::Reverse(*n), *k));
        keys.truncate(MOST);
        let index: HashMap<Key, usize> = keys.iter().enumerate().map(|(i, (k, _))| (*k, i)).collect();
        let dots = keys
            .iter()
            .enumerate()
            .map(|(i, (key, links))| {
                // A sunflower's spiral: spread evenly, and the same each time.
                let (r, a) = (26.0 * (i as f32 + 0.5).sqrt(), i as f32 * 2.399_963);
                let name: String = ws.title(*key).chars().take(28).collect();
                Dot { key: *key, name, at: pos2(r * a.cos(), r * a.sin()), speed: Vec2::ZERO, links: *links }
            })
            .collect();
        let links = pairs.iter().filter_map(|(a, b)| Some((*index.get(a)?, *index.get(b)?))).collect();
        Self { dots, links, pan: Vec2::ZERO, zoom: 1.0, heat: 1.0, held: None }
    }

    fn step(&mut self) {
        let n = self.dots.len();
        let mut push = vec![Vec2::ZERO; n];
        for i in 0..n {
            for j in i + 1..n {
                let d = self.dots[i].at - self.dots[j].at;
                let f = d * (9000.0 / d.length_sq().max(60.0)) / d.length().max(1.0);
                push[i] += f;
                push[j] -= f;
            }
            push[i] -= self.dots[i].at.to_vec2() * 0.012;
        }
        for (a, b) in &self.links {
            let d = self.dots[*b].at - self.dots[*a].at;
            let f = d.normalized() * (d.length() - 130.0) * 0.04;
            push[*a] += f;
            push[*b] -= f;
        }
        for (i, dot) in self.dots.iter_mut().enumerate() {
            dot.speed = (dot.speed + push[i] * self.heat) * 0.72;
            if self.held != Some(i) {
                dot.at += dot.speed.clamp(Vec2::splat(-24.0), Vec2::splat(24.0));
            }
        }
        self.heat *= 0.985;
    }
}

impl Aleph {
    pub fn graph_page(&mut self, ui: &mut Ui) {
        let mut g = self.graph.take().unwrap_or_else(|| Graph::new(self));
        let t = self.theme.clone();
        let (rect, back) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if g.dots.is_empty() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No node links to another yet. Type @ in a row to link one.", FontId::proportional(14.0), t.muted);
        }
        if g.heat > 0.02 {
            g.step();
            ui.ctx().request_repaint();
        }
        if let Some(p) = back.hover_pos() {
            let zoom = ui.input(|i| i.zoom_delta() * (1.0 + i.smooth_scroll_delta().y * 0.003));
            let from = p - rect.center() - g.pan;
            g.pan -= from * (zoom - 1.0);
            g.zoom = (g.zoom * zoom).clamp(0.15, 5.0);
        }
        let (pan, zoom) = (g.pan, g.zoom);
        let place = |p: Pos2| rect.center() + pan + p.to_vec2() * zoom;
        let size = |links: usize| (3.0 + (links as f32).sqrt() * 1.5) * zoom.sqrt();
        let over = back.hover_pos().and_then(|p| g.dots.iter().position(|d| place(d.at).distance(p) < size(d.links) + 4.0));
        // The node it was opened on stays lit until the pointer is on another.
        let over = over.or_else(|| self.graph_on.and_then(|k| g.dots.iter().position(|d| d.key == k)));
        if back.drag_started() {
            g.held = over;
        }
        match g.held {
            Some(i) if back.dragged() => {
                g.dots[i].at += back.drag_delta() / zoom;
                g.heat = g.heat.max(0.3);
            }
            _ if back.dragged() => g.pan += back.drag_delta(),
            _ => g.held = None,
        }
        let near = |i: usize| over.is_none_or(|o| o == i || g.links.contains(&(o, i)) || g.links.contains(&(i, o)));
        let p = ui.painter().with_clip_rect(rect);
        for (a, b) in &g.links {
            let lit = over.is_some_and(|o| o == *a || o == *b);
            p.line_segment([place(g.dots[*a].at), place(g.dots[*b].at)], Stroke::new(1.0, if lit { t.accent } else { t.rule }));
        }
        for (i, d) in g.dots.iter().enumerate() {
            let c = place(d.at);
            let color = if over == Some(i) { t.accent } else if near(i) { t.muted } else { t.ghost };
            p.circle_filled(c, size(d.links), color);
            if (zoom > 0.6 && d.links > 1) || zoom > 1.2 || (over.is_some() && near(i)) {
                p.text(c + vec2(0.0, size(d.links) + 3.0), Align2::CENTER_TOP, &d.name, FontId::proportional(12.0), if near(i) { t.ink } else { t.ghost });
            }
        }
        if over.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let clicked = back.clicked().then_some(over).flatten().map(|i| g.dots[i].key);
        self.graph = Some(g);
        ui.interact(rect, Id::new("graph"), Sense::hover());
        if let Some(key) = clicked {
            self.go_node(key);
        }
    }
}
