//! The Map: every place of the workspace on the world. The world is Natural
//! Earth's outlines and the names of cities, built in, so nothing is asked of
//! the web and nobody learns where you look, unless you want its streets
//! (`streets.rs`).

use crate::app::Aleph;
use crate::streets::{Spot, Streets, View};
use crate::whereabouts::Found;
use crate::theme::{self, Theme};
use aleph_core::places::Pin;
use aleph_core::{Key, search};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use std::f64::consts::PI;
use std::sync::OnceLock;

/// The world is one square of this many points at no zoom.
const WORLD: f32 = 256.0;
const EARTH: f64 = 40_075_017.0;

struct Outline {
    around: Rect,
    /// Each ring on its own: the shore, then the holes.
    rings: Vec<Vec<Pos2>>,
    points: Vec<Pos2>,
    triangles: Vec<u32>,
}

struct Name {
    name: String,
    /// As it is looked for.
    folded: String,
    at: Pos2,
    lat: f32,
    lon: f32,
    /// The zoom it shows from.
    zoom: f32,
}

struct World {
    land: Vec<Outline>,
    lakes: Vec<Outline>,
    borders: Vec<(Rect, Vec<Pos2>)>,
    countries: Vec<Name>,
    cities: Vec<Name>,
}

/// A point on the square world, 0 to 1 across and down (Mercator's).
pub fn spot(lat: f64, lon: f64) -> Spot {
    let s = lat.clamp(-85.05, 85.05).to_radians().sin();
    Spot { x: (lon + 180.0) / 360.0, y: 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * PI) }
}

/// The same, as fine as the built-in world is drawn.
fn project(lat: f64, lon: f64) -> Pos2 {
    let s = spot(lat, lon);
    pos2(s.x as f32, s.y as f32)
}

pub fn unproject(p: Spot) -> (f64, f64) {
    ((PI * (1.0 - 2.0 * p.y)).sinh().atan().to_degrees(), p.x * 360.0 - 180.0)
}

/// Reads `world.bin` (`tools/pack_world.py`), a file of the program's own.
struct Reader(&'static [u8]);

impl Reader {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (a, rest) = self.0.split_first_chunk().expect("the built-in world is whole");
        self.0 = rest;
        *a
    }

    fn count(&mut self) -> usize {
        u32::from_le_bytes(self.take()) as usize
    }

    fn degrees(&mut self) -> f64 {
        f64::from(i16::from_le_bytes(self.take())) / 180.0
    }

    fn line(&mut self) -> Vec<Pos2> {
        (0..self.count())
            .map(|_| {
                let lon = self.degrees();
                project(self.degrees(), lon)
            })
            .collect()
    }

    fn outlines(&mut self) -> Vec<Outline> {
        let mut cut = earcut::Earcut::new();
        (0..self.count())
            .map(|_| {
                let rings: Vec<Vec<Pos2>> = (0..self.count()).map(|_| self.line()).collect();
                let points: Vec<Pos2> = rings.iter().flatten().copied().collect();
                let ends = rings.iter().scan(0u32, |n, r| {
                    *n += r.len() as u32;
                    Some(*n)
                });
                let holes: Vec<u32> = ends.take(rings.len() - 1).collect();
                let mut triangles = vec![];
                cut.earcut(points.iter().map(|p| [p.x, p.y]), &holes, &mut triangles);
                Outline { around: Rect::from_points(&points), rings, points, triangles }
            })
            .collect()
    }

    fn names(&mut self) -> Vec<Name> {
        (0..self.count())
            .map(|_| {
                let n = self.take::<1>()[0] as usize;
                let (text, rest) = self.0.split_at(n);
                self.0 = rest;
                let name = String::from_utf8_lossy(text).into_owned();
                let (lon, lat) = (self.degrees(), self.degrees());
                let zoom = f32::from(self.take::<1>()[0]) / 10.0;
                // How many live there: the list is in that order.
                self.count();
                Name { folded: search::fold(&name), name, at: project(lat, lon), lat: lat as f32, lon: lon as f32, zoom }
            })
            .collect()
    }
}

fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(|| {
        let mut r = Reader(include_bytes!("../assets/world/world.bin"));
        assert_eq!(&r.take::<4>(), b"WLD1");
        let (land, lakes) = (r.outlines(), r.outlines());
        let lines: Vec<Vec<Pos2>> = (0..r.count()).map(|_| r.line()).collect();
        let borders = lines.into_iter().map(|l| (Rect::from_points(&l), l)).collect();
        World { land, lakes, borders, countries: r.names(), cities: r.names() }
    })
}

#[derive(Clone, PartialEq)]
enum Chosen {
    Place(Key),
    /// A city of the built-in world, by its place in the list.
    City(usize),
    /// What the search of the world found.
    World(Found),
    /// The row that offers to search it.
    Ask,
}

pub struct Map {
    /// The middle of the view, on the square world.
    mid: Spot,
    zoom: f32,
    /// Where it is on its way to.
    to: Option<(Spot, f32)>,
    pub streets: Streets,
    pins: Option<Vec<Pin>>,
    chosen: Option<Chosen>,
    find: String,
    placed: bool,
    /// Whether the search of the world is being offered.
    offer: bool,
}

impl Default for Map {
    fn default() -> Self {
        Self { mid: Spot { x: 0.5, y: 0.38 }, zoom: 1.6, to: None, streets: Streets::default(), pins: None, chosen: None, find: String::new(), placed: false, offer: false }
    }
}

fn exact(p: Pos2) -> Spot {
    Spot { x: f64::from(p.x), y: f64::from(p.y) }
}

impl View {
    fn at(&self, p: Pos2) -> Pos2 {
        self.put(exact(p))
    }

    fn sees(&self, r: Rect) -> bool {
        self.rect.intersects(Rect::from_min_max(self.at(r.min), self.at(r.max)))
    }

    /// What is under a point of the screen.
    fn under(&self, p: Pos2) -> Spot {
        let d = p - self.rect.center();
        Spot { x: self.mid.x + f64::from(d.x) / self.scale, y: self.mid.y + f64::from(d.y) / self.scale }
    }

    /// The points a line needs on this screen: one no nearer than a pixel to the last.
    /// A turn straight back is left out, where a joined line would shoot off in a spike.
    fn line(&self, points: impl Iterator<Item = Pos2>) -> Vec<Pos2> {
        let mut out: Vec<Pos2> = vec![];
        for p in points {
            let q = self.at(p);
            while let [.., a, b] = out[..]
                && (b - a).normalized().dot((q - b).normalized()) < -0.8
            {
                out.pop();
            }
            if out.last().is_none_or(|l| l.distance_sq(q) > 1.5) {
                out.push(q);
            }
        }
        out
    }
}

fn fill(p: &egui::Painter, v: &View, o: &Outline, color: Color32) {
    let mut m = Mesh::default();
    m.vertices.extend(o.points.iter().map(|q| egui::epaint::Vertex { pos: v.at(*q), uv: egui::epaint::WHITE_UV, color }));
    m.indices.extend(&o.triangles);
    p.add(Shape::mesh(m));
}

impl Aleph {
    /// What is on the map may have changed.
    pub fn map_stale(&mut self) {
        self.map.pins = None;
    }

    pub fn show_on_map(&mut self, key: Key) {
        self.go(crate::app::Page::Map);
        if let Some(p) = self.ws.pins().iter().find(|p| p.key == key) {
            self.map.chosen = Some(Chosen::Place(key));
            self.map.to = Some((spot(p.lat, p.lon), if self.streets == Some(true) { 14.0 } else { 5.0 }));
            self.map.placed = true;
        }
    }

    pub fn map_page(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let w = world();
        let mut m = std::mem::take(&mut self.map);
        let pins = m.pins.take().unwrap_or_else(|| self.ws.pins());
        let (rect, back) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if !m.placed {
            m.placed = true;
            m.fit(&pins, rect.size());
        }
        let find = Rect::from_min_size(rect.min + vec2(20.0, 10.0), vec2(260.0, 30.0));
        let hits = self.map_hits(&m, &pins, w, ui);
        let list = Rect::from_min_size(find.left_bottom() + vec2(0.0, 6.0), vec2(300.0, hits.len() as f32 * 32.0 + 12.0));
        let card = Rect::from_min_size(rect.right_top() + vec2(-276.0, 10.0), vec2(256.0, 116.0));
        let covered = |p: &Pos2| find.contains(*p) || (!hits.is_empty() && list.contains(*p)) || (m.chosen.is_some() && card.contains(*p));
        // Past this the built-in world has nothing more to show.
        let most = if self.streets == Some(true) { 19.0 } else { 9.0 };
        let hover = back.hover_pos().filter(|p| !covered(p));
        if let Some(p) = hover {
            let by = ui.input(|i| i.zoom_delta().log2() + i.smooth_scroll_delta().y * 0.006);
            if by != 0.0 {
                let before = View { rect, mid: m.mid, scale: m.scale() }.under(p);
                m.zoom = (m.zoom + by).clamp(0.8, most);
                let after = View { rect, mid: m.mid, scale: m.scale() }.under(p);
                m.mid = Spot { x: m.mid.x + before.x - after.x, y: m.mid.y + before.y - after.y };
                m.to = None;
            }
        }
        if back.dragged() {
            m.mid = View { rect, mid: m.mid, scale: m.scale() }.under(rect.center() - back.drag_delta());
            m.to = None;
        }
        if let Some((mid, zoom)) = m.to {
            let k = (ui.input(|i| i.stable_dt) * 7.0).min(1.0);
            m.zoom += (zoom - m.zoom) * k;
            let k = f64::from(k);
            m.mid = Spot { x: m.mid.x + (mid.x - m.mid.x) * k, y: m.mid.y + (mid.y - m.mid.y) * k };
            if (zoom - m.zoom).abs() < 0.01 && (mid.x - m.mid.x).hypot(mid.y - m.mid.y) * m.scale() < 1.0 {
                (m.mid, m.zoom, m.to) = (mid, zoom, None);
            }
            ui.ctx().request_repaint();
        }
        m.mid = Spot { x: m.mid.x.clamp(0.0, 1.0), y: m.mid.y.clamp(0.0, 1.0) };
        let v = View { rect, mid: m.mid, scale: m.scale() };
        let p = ui.painter().with_clip_rect(rect);
        let (sea, land) = if t.dark { (t.sunken, t.hover) } else { (Color32::from_rgb(0xdf, 0xe8, 0xf1), Color32::from_rgb(0xf8, 0xf7, 0xf3)) };
        p.rect_filled(rect, 0.0, sea);
        for (outlines, color) in [(&w.land, land), (&w.lakes, sea)] {
            for o in outlines.iter().filter(|o| o.around.width().max(o.around.height()) * v.scale as f32 > 1.0 && v.sees(o.around)) {
                fill(&p, &v, o, color);
                for r in &o.rings {
                    p.add(Shape::line(v.line(r.iter().chain(r.first()).copied()), Stroke::new(1.0, t.ghost.gamma_multiply(0.6))));
                }
            }
        }
        for (around, l) in w.borders.iter().filter(|b| v.sees(b.0)) {
            if around.width().max(around.height()) * v.scale as f32 > 2.0 {
                p.add(Shape::line(v.line(l.iter().copied()), Stroke::new(1.0, t.ghost)));
            }
        }
        let streets = self.streets == Some(true) && m.streets.draw(&p, &v, t.dark);
        let mut taken: Vec<Rect> = vec![];
        let hit = self.draw_pins(&p, &v, &t, &pins, &m, hover, &mut taken);
        if streets {
            m.streets.draw_names(&p, &v, t.dark, &mut taken);
        } else {
            self.draw_names(&p, &v, &t, w, m.zoom, &mut taken);
        }
        self.map_credit(ui, rect, &t, &m, streets);
        if pins.is_empty() {
            p.text(rect.center_bottom() - vec2(0.0, 30.0), Align2::CENTER_BOTTOM, "No places yet. Find a city to add one.", FontId::proportional(14.0), t.muted);
        }
        if hit.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let mut open = None;
        if back.clicked() && hover.is_some() {
            match hit {
                Some((at, group)) if group.len() > 1 => m.to = Some((at, (m.zoom + 2.0).min(most))),
                Some((_, group)) => {
                    let key = pins[group[0]].key;
                    if back.double_clicked() || m.chosen == Some(Chosen::Place(key)) {
                        open = Some(key);
                    }
                    m.chosen = Some(Chosen::Place(key));
                }
                None => {
                    if m.chosen.take().is_some() {
                        // Its name goes with it, or the list would open again.
                        m.find.clear();
                    }
                }
            }
        }
        self.map_search(ui, find, list, &t, &mut m, &pins, w, hits);
        if m.offer {
            if let Some(yes) = offer(ui, rect, &t, "Search the world for streets and addresses?", crate::whereabouts::SEARCH_SAY, "Search the world", "Keep it offline") {
                self.world.search = Some(yes);
                m.offer = false;
                self.keep_settings();
            }
        } else if self.streets.is_none()
            && let Some(yes) = offer(ui, rect, &t, "Draw streets and detail from the web?", STREETS_SAY, "Draw from the web", "Keep it offline")
        {
            self.streets = Some(yes);
            self.keep_settings();
        }
        let mut stale = false;
        if let Some(c) = m.chosen.clone() {
            match self.map_card(ui, card, &t, &c, &pins, w) {
                Some(Said::Open(k)) => open = Some(k),
                Some(Said::Found(f)) => {
                    if let Some(k) = self.add_found(&f, ui.ctx()) {
                        m.chosen = Some(Chosen::Place(k));
                        stale = true;
                    }
                }
                Some(Said::Add(i)) => {
                    let c = &w.cities[i];
                    let key = self.ws.add_place(&c.name, f64::from(c.lat), f64::from(c.lon), 10_000.0, None);
                    self.done(None);
                    m.chosen = Some(Chosen::Place(key));
                    stale = true;
                }
                None => {}
            }
        }
        m.pins = (!stale).then_some(pins);
        self.map = m;
        if let Some(k) = open {
            self.go_node(k);
        }
    }

    /// Pins, those that would touch drawn as one with their number. What the pointer is on.
    #[allow(clippy::too_many_arguments)]
    fn draw_pins(&self, p: &egui::Painter, v: &View, t: &Theme, pins: &[Pin], m: &Map, hover: Option<Pos2>, taken: &mut Vec<Rect>) -> Option<(Spot, Vec<usize>)> {
        let mut groups: Vec<(Spot, Vec<usize>)> = vec![];
        let mut order: Vec<usize> = (0..pins.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(pins[*i].notes.len()));
        for i in order {
            let at = spot(pins[i].lat, pins[i].lon);
            if !v.rect.expand(40.0).contains(v.put(at)) {
                continue;
            }
            match groups.iter_mut().find(|(g, _)| v.put(*g).distance(v.put(at)) < 22.0) {
                Some((_, l)) => l.push(i),
                None => groups.push((at, vec![i])),
            }
        }
        let mut hit = None;
        for (at, group) in groups {
            let c = v.put(at);
            let pin = &pins[group[0]];
            let on = group.iter().any(|i| m.chosen == Some(Chosen::Place(pins[*i].key)));
            let notes: usize = group.iter().map(|i| pins[*i].notes.len()).sum();
            let r = if notes == 0 && group.len() == 1 { 6.0 } else { 11.0 };
            if on && pin.radius > 0.0 {
                let reach = (pin.radius / (EARTH * pin.lat.to_radians().cos().max(0.01)) * v.scale) as f32;
                // Once it holds the whole view it says nothing, and only colors the streets.
                let fill = if reach > v.rect.size().length() / 2.0 { Color32::TRANSPARENT } else { t.accent.gamma_multiply(0.10) };
                p.circle(c, reach, fill, Stroke::new(1.0, t.accent.gamma_multiply(0.5)));
            }
            p.circle(c, r, if on { t.ink } else { t.accent }, Stroke::new(2.0, t.surface));
            if r > 6.0 {
                let n = if group.len() > 1 { group.len() } else { notes };
                p.text(c, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(11.0), t.accent_on);
            }
            taken.push(Rect::from_center_size(c, Vec2::splat(r * 2.0 + 4.0)));
            if group.len() == 1 {
                taken.push(p.text(c + vec2(0.0, r + 2.0), Align2::CENTER_TOP, self.ws.title(pin.key), theme::semibold(12.0), t.ink));
            }
            if hover.is_some_and(|h| h.distance(c) < r + 4.0) {
                hit = Some((at, group));
            }
        }
        hit
    }

    fn draw_names(&self, p: &egui::Painter, v: &View, t: &Theme, w: &World, zoom: f32, taken: &mut Vec<Rect>) {
        let mut put = |n: &Name, font: FontId, color: Color32, dot: bool| {
            let c = v.at(n.at);
            if !v.rect.contains(c) {
                return;
            }
            let g = p.layout_no_wrap(n.name.clone(), font, color);
            let at = if dot { c + vec2(5.0, -g.size().y / 2.0) } else { c - g.size() / 2.0 };
            let room = Rect::from_min_size(at, g.size()).expand(3.0);
            if taken.iter().any(|r| r.intersects(room)) {
                return;
            }
            taken.push(room);
            if dot {
                p.circle_filled(c, 1.8, color);
            }
            p.galley(at, g, color);
        };
        for n in w.countries.iter().filter(|n| zoom + 0.6 >= n.zoom && zoom < 6.5) {
            put(n, FontId::proportional(12.0), t.muted, false);
        }
        for n in w.cities.iter().filter(|n| zoom >= n.zoom + 0.3) {
            put(n, FontId::proportional(11.5), t.faint, true);
        }
    }

    fn map_hits(&mut self, m: &Map, pins: &[Pin], w: &World, ui: &Ui) -> Vec<(String, String, Chosen)> {
        let typed = search::fold(m.find.trim());
        if typed.is_empty() {
            return vec![];
        }
        let mine = pins.iter().map(|p| (self.ws.title(p.key), "Your place".to_string(), Chosen::Place(p.key))).filter(|(n, ..)| search::fold(n).contains(&typed)).take(4);
        // Those that begin with it first, the largest of them on top.
        let named = |begins: bool| w.cities.iter().enumerate().filter(move |(_, c)| c.folded.starts_with(m.find_folded().as_str()) == begins && c.folded.contains(m.find_folded().as_str()));
        let cities = named(true).chain(named(false)).take(6).map(|(i, c)| (c.name.clone(), "City".to_string(), Chosen::City(i)));
        let mut out: Vec<_> = mine.chain(cities).take(8).collect();
        match self.world.search {
            Some(true) => {
                let has = |out: &[(String, String, Chosen)], n: &str| out.iter().any(|(have, ..)| have == n);
                let now = self.now;
                let found = self.world.finds(&m.find, unproject(m.mid), now, ui.ctx()).to_vec();
                // One that is in the list already under its name, as a city, isn't listed twice.
                let more: Vec<_> = found.into_iter().filter(|f| !(f.what.starts_with("City") && has(&out, &f.name))).map(|f| (f.name.clone(), f.what.clone(), Chosen::World(f))).collect();
                out.truncate(10 - more.len().min(6));
                out.extend(more);
                if self.world.is_away() {
                    out.push(("The world can't be searched now".into(), "Offline".into(), Chosen::Ask));
                }
            }
            None => out.push(("Search the world\u{2026}".into(), "Streets, addresses".into(), Chosen::Ask)),
            Some(false) => {}
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn map_search(&self, ui: &mut Ui, find: Rect, list: Rect, t: &Theme, m: &mut Map, pins: &[Pin], w: &World, hits: Vec<(String, String, Chosen)>) {
        let edit = ui.put(find, egui::TextEdit::singleline(&mut m.find).hint_text("Find a place…").font(FontId::proportional(14.0)).margin(egui::Margin::symmetric(10, 6)));
        if edit.changed() {
            m.chosen = None;
        }
        if hits.is_empty() || m.chosen.is_some() {
            return;
        }
        ui.painter().rect(list, 8.0, t.surface, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
        let first = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        for (i, (name, what, chosen)) in hits.into_iter().enumerate() {
            let row = Rect::from_min_size(list.min + vec2(6.0, 6.0 + i as f32 * 32.0), vec2(list.width() - 12.0, 30.0));
            let picked = ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| crate::chrome::choice(ui, t, &name, &what, false).clicked()).inner;
            if picked && chosen == Chosen::Ask {
                m.offer = self.world.search.is_none();
                continue;
            }
            if chosen != Chosen::Ask && (picked || (first && i == 0)) {
                let at = match &chosen {
                    Chosen::Place(k) => pins.iter().find(|p| p.key == *k).map(|p| spot(p.lat, p.lon)),
                    Chosen::City(c) => Some(spot(f64::from(w.cities[*c].lat), f64::from(w.cities[*c].lon))),
                    Chosen::World(f) => Some(spot(f.lat, f.lon)),
                    Chosen::Ask => None,
                };
                let near = match &chosen {
                    Chosen::World(f) if f.radius <= 150.0 => 16.0,
                    Chosen::World(f) if f.radius <= 1000.0 => 14.0,
                    _ => 12.0,
                };
                m.to = at.map(|a| (a, m.zoom.max(if self.streets == Some(true) { near } else { 5.0 })));
                m.chosen = Some(chosen);
                m.find = name;
            }
        }
    }

    /// Whose map it is, each a link to them.
    fn map_credit(&self, ui: &mut Ui, rect: Rect, t: &Theme, m: &Map, streets: bool) {
        let from: &[(&str, &str)] = if streets {
            &[("\u{a9} OpenStreetMap", "https://www.openstreetmap.org/copyright"), ("\u{a9} OpenMapTiles", "https://www.openmaptiles.org/"), ("OpenFreeMap", "https://openfreemap.org")]
        } else {
            &[("Made with Natural Earth", "https://www.naturalearthdata.com/")]
        };
        let mut end = rect.right_bottom() - vec2(10.0, 8.0);
        for (name, url) in from {
            let g = ui.painter().layout_no_wrap((*name).into(), FontId::proportional(11.0), t.muted);
            let r = Rect::from_min_size(end - g.size(), g.size());
            let hit = ui.interact(r, Id::new(("map from", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, *name));
            ui.painter().rect_filled(r.expand2(vec2(5.0, 2.0)), 3.0, t.surface.gamma_multiply(0.7));
            ui.painter().galley(r.min, g, t.muted);
            if hit.clicked() {
                let _ = crate::outside::open(url);
            }
            end.x = r.left() - 10.0;
        }
        if self.streets == Some(true) && m.streets.offline() {
            ui.painter().text(end, Align2::RIGHT_BOTTOM, "Offline", FontId::proportional(11.0), t.muted);
        }
    }

    /// What is chosen, and what can be done with it.
    fn map_card(&self, ui: &mut Ui, at: Rect, t: &Theme, c: &Chosen, pins: &[Pin], w: &World) -> Option<Said> {
        let (name, said, button, act) = match c {
            Chosen::Place(k) => {
                let pin = pins.iter().find(|p| p.key == *k)?;
                let said = match pin.notes.len() {
                    0 => "No notes here yet".into(),
                    1 => "1 note".into(),
                    n => format!("{n} notes"),
                };
                (self.ws.title(*k), said, "Open", Said::Open(*k))
            }
            Chosen::City(i) => {
                let c = &w.cities[*i];
                (c.name.clone(), format!("{:.2}, {:.2}", c.lat, c.lon), "Add to your places", Said::Add(*i))
            }
            Chosen::World(f) => (f.name.clone(), f.what.clone(), if self.world.is_adding() { "Adding\u{2026}" } else { "Add to your places" }, Said::Found(f.clone())),
            Chosen::Ask => return None,
        };
        let p = ui.painter();
        p.rect(at, 10.0, t.surface, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
        let mut job = egui::text::LayoutJob::simple_singleline(name, theme::title(18.0), t.ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(at.width() - 32.0);
        p.galley(at.min + vec2(16.0, 12.0), p.layout_job(job), t.ink);
        p.text(at.min + vec2(16.0, 42.0), Align2::LEFT_TOP, said, FontId::proportional(13.0), t.muted);
        let g = p.layout_no_wrap(button.into(), FontId::proportional(13.0), t.accent_on);
        let r = Rect::from_min_size(at.min + vec2(16.0, 72.0), g.size() + vec2(24.0, 12.0));
        let hit = ui.interact(r, Id::new(("map", button)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, button));
        p.rect_filled(r, 6.0, if hit.hovered() { t.accent.gamma_multiply(0.85) } else { t.accent });
        p.galley(r.min + vec2(12.0, 6.0), g, t.accent_on);
        hit.clicked().then_some(act)
    }
}

/// Something the Map would ask the web for, asked first: until a yes nothing reaches it.
fn offer(ui: &mut Ui, rect: Rect, t: &Theme, ask: &str, say: &str, yes: &str, no: &str) -> Option<bool> {
    let wide = 420.0_f32.min(rect.width() - 24.0);
    let said = ui.painter().layout(format!("{say} Settings \u{203a} Places changes it later."), FontId::proportional(12.5), t.muted, wide - 36.0);
    let tall = said.size().y + 86.0;
    let at = Rect::from_min_size(pos2(rect.center().x - wide / 2.0, rect.bottom() - 34.0 - tall), vec2(wide, tall));
    ui.painter().rect(at, 10.0, t.surface, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
    // The map under it takes no press of it.
    ui.interact(at, Id::new("map ask"), Sense::click_and_drag());
    ui.scope_builder(egui::UiBuilder::new().max_rect(at.shrink2(vec2(18.0, 14.0))), |ui| {
        ui.label(egui::RichText::new(ask).font(theme::semibold(14.0)).color(t.ink));
        ui.label(said);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
            ui.spacing_mut().button_padding = vec2(12.0, 6.0);
            let yes = ui.add(egui::Button::new(egui::RichText::new(yes).color(t.accent_on)).fill(t.accent).corner_radius(6.0));
            let no = ui.add(egui::Button::new(no).fill(t.surface).corner_radius(6.0));
            yes.clicked().then_some(true).or(no.clicked().then_some(false))
        })
        .inner
    })
    .inner
}

/// What drawing the streets sends, and to whom.
pub const STREETS_SAY: &str = "Each area you look at is fetched from OpenFreeMap, which sees the area and your internet address. It never sees your notes or your places.";

enum Said {
    Open(Key),
    Add(usize),
    Found(Found),
}

impl Map {
    pub(crate) fn choose(&mut self, key: Key) {
        self.chosen = Some(Chosen::Place(key));
    }

    fn scale(&self) -> f64 {
        f64::from(WORLD) * f64::from(self.zoom).exp2()
    }

    fn find_folded(&self) -> String {
        search::fold(self.find.trim())
    }

    /// Every pin in the view, or the world when there is none.
    fn fit(&mut self, pins: &[Pin], room: Vec2) {
        let mut all = Rect::NOTHING;
        pins.iter().for_each(|p| all.extend_with(project(p.lat, p.lon)));
        if pins.is_empty() {
            self.zoom = (room.x / WORLD).log2().clamp(0.8, 3.0);
            return;
        }
        self.mid = exact(all.center());
        let space = room - vec2(160.0, 160.0);
        let scale = (space.x / all.width().max(1e-5)).min(space.y / all.height().max(1e-5));
        self.zoom = (scale / WORLD).log2().clamp(0.8, 6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_world_is_whole_and_its_cities_stand_where_they_should() {
        let w = world();
        assert!(w.land.len() > 1000 && w.lakes.len() > 300 && w.cities.len() > 7000);
        assert!(w.land.iter().all(|o| o.triangles.iter().all(|i| (*i as usize) < o.points.len())));
        let oslo = w.cities.iter().find(|c| c.name == "Oslo").unwrap();
        assert!((oslo.lat - 59.91).abs() < 0.05 && (oslo.lon - 10.75).abs() < 0.05);
        let (lat, lon) = unproject(spot(59.91, 10.75));
        assert!((lat - 59.91).abs() < 0.001 && (lon - 10.75).abs() < 0.001);
        // Land is where land is: Oslo is on some triangle of it, the mid-Atlantic on none.
        let on = |p: Pos2| {
            w.land.iter().filter(|o| o.around.contains(p)).any(|o| {
                o.triangles.chunks(3).any(|t| {
                    let [a, b, c] = [0, 1, 2].map(|i| o.points[t[i] as usize]);
                    let s = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                    let d = [s(a, b), s(b, c), s(c, a)];
                    d.iter().all(|x| *x >= 0.0) || d.iter().all(|x| *x <= 0.0)
                })
            })
        };
        assert!(on(project(60.5, 10.2)) && !on(project(35.0, -40.0)));
    }
}
