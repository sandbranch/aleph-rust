//! The Map's streets: OpenFreeMap's vector tiles, OpenStreetMap's data, the
//! ones Aleph draws. Nothing is asked of the web until you say yes. What came
//! is kept on this computer, outside the workspace, so a place seen once is
//! drawn again with no network. Their terms ask for at most four requests at
//! a time and the program's name with each.

use eframe::egui::{self, Color32, FontId, Mesh, Pos2, Rect, Vec2, epaint, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// The tiles' own zooms that are asked for. Below, the built-in world does.
pub const FIRST: u8 = 5;
const LAST: u8 = 14;
const WORKERS: usize = 4;
const HELD: usize = 96;
/// A tile kept this long is asked for again when it is drawn.
const STALE: Duration = Duration::from_secs(30 * 24 * 3600);
/// The index names the week's build of the map.
const INDEX: Duration = Duration::from_secs(24 * 3600);
const KEPT: u64 = 500_000_000;
const RETRY: Duration = Duration::from_secs(10);

pub type At = (u8, u32, u32);

/// A point on the square world, fine enough for a street.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

/// What a surface is, in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fill {
    Park,
    Water,
    Homes,
    Wood,
    Runway,
    Building,
    Pier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Line {
    Stream,
    Taxiway,
    Runway,
    Pier,
    Path,
    Minor,
    Major,
    Motorway,
    Rail,
    Region,
    Country,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Named {
    Country,
    Capital,
    City,
    State,
    Town,
    Water,
    Village,
    Part,
    BigStreet,
    Street,
}

struct Label {
    kind: Named,
    text: String,
    /// One point, or the line it is written along.
    along: Vec<Pos2>,
    rank: f32,
}

/// A tile, in shares of its own side.
#[derive(Default)]
pub struct Tile {
    fills: Vec<(Fill, Vec<Pos2>, Vec<u32>)>,
    lines: Vec<(Line, Rect, Vec<Pos2>)>,
    names: Vec<Label>,
}

/// Protocol Buffers' wire format, as much of it as a tile uses.
struct Wire<'a>(&'a [u8]);

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Float(f64),
}

impl<'a> Wire<'a> {
    fn number(&mut self) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let (b, rest) = self.0.split_first()?;
            self.0 = rest;
            n |= u64::from(b & 127) << shift;
            if *b < 128 {
                return Some(n);
            }
        }
        None
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(a)
    }
}

impl<'a> Iterator for Wire<'a> {
    type Item = (u64, Field<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        let tag = self.number()?;
        let value = match tag & 7 {
            0 => Field::Number(self.number()?),
            1 => Field::Float(f64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            2 => {
                let n = usize::try_from(self.number()?).ok()?;
                Field::Bytes(self.take(n)?)
            }
            5 => Field::Float(f64::from(f32::from_le_bytes(self.take(4)?.try_into().ok()?))),
            _ => return None,
        };
        Some((tag >> 3, value))
    }
}

#[derive(Clone)]
enum Value<'a> {
    Text(&'a str),
    Number(f64),
}

fn value(bytes: &[u8]) -> Value<'_> {
    match Wire(bytes).next() {
        Some((1, Field::Bytes(b))) => Value::Text(std::str::from_utf8(b).unwrap_or("")),
        Some((6, Field::Number(n))) => Value::Number(((n >> 1) as i64 ^ -((n & 1) as i64)) as f64),
        Some((_, Field::Number(n))) => Value::Number(n as i64 as f64),
        Some((_, Field::Float(n))) => Value::Number(n),
        _ => Value::Text(""),
    }
}

/// A shape's lines, or its rings, each closed.
fn lines_of(geometry: &[u8], extent: f32) -> Vec<Vec<Pos2>> {
    let mut w = Wire(geometry);
    let (mut x, mut y) = (0i64, 0i64);
    let mut out: Vec<Vec<Pos2>> = vec![];
    while let Some(c) = w.number() {
        // 7 closes a ring, which has no point of its own.
        if c & 7 != 1 && c & 7 != 2 {
            continue;
        }
        for _ in 0..c >> 3 {
            let (Some(dx), Some(dy)) = (w.number(), w.number()) else { return out };
            let turn = |n: u64| (n >> 1) as i64 ^ -((n & 1) as i64);
            (x, y) = (x.wrapping_add(turn(dx)), y.wrapping_add(turn(dy)));
            if c & 7 == 1 || out.is_empty() {
                out.push(vec![]);
            }
            if let Some(l) = out.last_mut() {
                l.push(pos2(x as f32 / extent, y as f32 / extent));
            }
        }
    }
    out
}

fn area(ring: &[Pos2]) -> f32 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum()
}

impl Tile {
    /// Reads a tile; `lang` is the language place names are wanted in.
    pub fn read(bytes: &[u8], lang: &str) -> Tile {
        let mut t = Tile::default();
        let mut cut = earcut::Earcut::new();
        for (n, layer) in Wire(bytes) {
            let (3, Field::Bytes(layer)) = (n, layer) else { continue };
            t.layer(layer, lang, &mut cut);
        }
        t.fills.sort_by_key(|f| f.0);
        t.lines.sort_by_key(|l| l.0);
        t
    }

    fn layer(&mut self, layer: &[u8], lang: &str, cut: &mut earcut::Earcut<f32>) {
        let (mut name, mut extent, mut keys, mut values, mut features) = ("", 4096.0, vec![], vec![], vec![]);
        for (n, f) in Wire(layer) {
            match (n, f) {
                (1, Field::Bytes(b)) => name = std::str::from_utf8(b).unwrap_or(""),
                (2, Field::Bytes(b)) => features.push(b),
                (3, Field::Bytes(b)) => keys.push(std::str::from_utf8(b).unwrap_or("")),
                (4, Field::Bytes(b)) => values.push(value(b)),
                (5, Field::Number(e)) => extent = e.max(1) as f32,
                _ => {}
            }
        }
        for f in features {
            let (mut tags, mut kind, mut shape) = (HashMap::new(), 0, &[][..]);
            for (n, v) in Wire(f) {
                match (n, v) {
                    (2, Field::Bytes(b)) => {
                        let mut w = Wire(b);
                        while let (Some(k), Some(v)) = (w.number(), w.number()) {
                            if let (Some(k), Some(v)) = (keys.get(k as usize), values.get(v as usize)) {
                                tags.insert(*k, v.clone());
                            }
                        }
                    }
                    (3, Field::Number(k)) => kind = k,
                    (4, Field::Bytes(b)) => shape = b,
                    _ => {}
                }
            }
            let text = |k: &str| if let Some(Value::Text(s)) = tags.get(k) { *s } else { "" };
            let number = |k: &str| if let Some(Value::Number(n)) = tags.get(k) { Some(*n) } else { None };
            let class = text("class");
            if kind == 3 {
                let fill = match name {
                    "park" => Fill::Park,
                    "water" if text("brunnel") != "tunnel" => Fill::Water,
                    "landuse" if class == "residential" => Fill::Homes,
                    "landcover" if class == "wood" => Fill::Wood,
                    "building" => Fill::Building,
                    "aeroway" if matches!(class, "runway" | "taxiway") => Fill::Runway,
                    "transportation" if class == "pier" => Fill::Pier,
                    _ => continue,
                };
                self.fill(fill, lines_of(shape, extent), cut);
            }
            let line = match name {
                "waterway" => Some(Line::Stream),
                "aeroway" if class == "runway" => Some(Line::Runway),
                "aeroway" if class == "taxiway" => Some(Line::Taxiway),
                "transportation" => match class {
                    "pier" => Some(Line::Pier),
                    "path" => Some(Line::Path),
                    "minor" | "service" | "track" => Some(Line::Minor),
                    "primary" | "secondary" | "tertiary" | "trunk" => Some(Line::Major),
                    "motorway" => Some(Line::Motorway),
                    "rail" => Some(Line::Rail),
                    "transit" if text("brunnel") != "tunnel" => Some(Line::Rail),
                    _ => None,
                },
                "boundary" if number("maritime") != Some(1.0) && !tags.contains_key("claimed_by") => match number("admin_level") {
                    Some(2.0) => Some(Line::Country),
                    Some(3.0..=6.0) if number("disputed") != Some(1.0) => Some(Line::Region),
                    _ => None,
                },
                _ => None,
            };
            if let (2, Some(line)) = (kind, line) {
                self.lines.extend(lines_of(shape, extent).into_iter().filter(|l| l.len() > 1).map(|l| (line, Rect::from_points(&l), l)));
            }
            let named = match name {
                "place" => match class {
                    "country" => Named::Country,
                    "city" if number("capital") == Some(2.0) => Named::Capital,
                    "city" => Named::City,
                    "state" => Named::State,
                    "town" => Named::Town,
                    "village" => Named::Village,
                    "continent" => continue,
                    _ => Named::Part,
                },
                "water_name" | "waterway" => Named::Water,
                "transportation_name" => match class {
                    "primary" | "secondary" | "tertiary" | "trunk" | "motorway" => Named::BigStreet,
                    "minor" | "service" | "track" | "path" => Named::Street,
                    _ => continue,
                },
                _ => continue,
            };
            let street = matches!(named, Named::BigStreet | Named::Street);
            // A street is called what its signs say; a place, what your language calls it.
            let own = if street { "" } else { text(&format!("name:{lang}")) };
            let latin = if tags.contains_key("name:nonlatin") { text("name:latin") } else { "" };
            let Some(said) = [own, latin, if street { "" } else { text("name_en") }, text("name")].into_iter().find(|s| !s.is_empty()) else { continue };
            for along in lines_of(shape, extent) {
                // Its neighbor writes the ones past the edge.
                let inside = |v: f32| (0.0..1.0).contains(&v);
                if along.len() == 1 && !(inside(along[0].x) && inside(along[0].y)) {
                    continue;
                }
                self.names.push(Label { kind: named, text: said.to_string(), along, rank: number("rank").unwrap_or(99.0) as f32 });
            }
        }
        self.names.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.rank.total_cmp(&b.rank)));
    }

    fn fill(&mut self, fill: Fill, rings: Vec<Vec<Pos2>>, cut: &mut earcut::Earcut<f32>) {
        let i = self.fills.iter().position(|f| f.0 == fill).unwrap_or_else(|| {
            self.fills.push((fill, vec![], vec![]));
            self.fills.len() - 1
        });
        let (_, points, triangles) = &mut self.fills[i];
        let mut one: Vec<Vec<Pos2>> = vec![];
        let mut done = |rings: &mut Vec<Vec<Pos2>>| {
            let holes: Vec<u32> = rings.iter().take(rings.len().saturating_sub(1)).scan(0, |n, r| Some(std::mem::replace(n, *n + r.len() as u32) + r.len() as u32)).collect();
            let from = points.len() as u32;
            let mut found: Vec<u32> = vec![];
            cut.earcut(rings.iter().flatten().map(|p| [p.x, p.y]), &holes, &mut found);
            triangles.extend(found.iter().map(|t| t + from));
            points.extend(rings.drain(..).flatten());
        };
        // An outer ring turns one way, the holes after it the other.
        for r in rings.into_iter().filter(|r| r.len() > 2) {
            if area(&r) > 0.0 && !one.is_empty() {
                done(&mut one);
            }
            one.push(r);
        }
        if !one.is_empty() {
            done(&mut one);
        }
    }
}

struct Look {
    land: Color32,
    water: Color32,
    park: Color32,
    wood: Color32,
    homes: Color32,
    building: Color32,
    apron: Color32,
    edge: Color32,
    street: Color32,
    major: Color32,
    motorway: Color32,
    rail: Color32,
    border: Color32,
    ink: Color32,
    faint: Color32,
    sea_ink: Color32,
}

/// The colors of Aleph's own style.
fn look(dark: bool) -> Look {
    let c = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let [land, water, park, wood, homes, building, apron, edge, street, major, motorway, rail, border, ink, faint, sea_ink] = if dark {
        [0x26272c, 0x0e1a2b, 0x22302a, 0x202b25, 0x2b2c32, 0x303137, 0x333439, 0x131417, 0x37383f, 0x42444c, 0x514e45, 0x3d3e45, 0x55565f, 0xd8d8dc, 0xa2a2aa, 0x86a3cc]
    } else {
        [0xf3f3f1, 0xa9cdf0, 0xe0eee2, 0xd7e8da, 0xecece9, 0xe6e6e3, 0xe8e8e5, 0xd4d4d1, 0xffffff, 0xffffff, 0xf7eedb, 0xd6d6d3, 0xbdbdc3, 0x3a3a3d, 0x5b5b60, 0x335178]
    }
    .map(c);
    Look { land, water, park, wood, homes, building, apron, edge, street, major, motorway, rail, border, ink, faint, sea_ink }
}

/// A width that grows with the zoom: `(zoom, width)` at two ends, by a power of `base`.
fn grown(zoom: f32, base: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let z = zoom.clamp(from.0, to.0);
    let share = (base.powf(z - from.0) - 1.0) / (base.powf(to.0 - from.0) - 1.0);
    from.1 + (to.1 - from.1) * share
}

/// A line as a strip with soft edges, into `m`.
fn strip(m: &mut Mesh, points: &[Pos2], width: f32, color: Color32, soft: f32, round: bool) {
    let color = if width < soft { color.gamma_multiply(width / soft) } else { color };
    let half = width.max(soft) / 2.0;
    let from = m.vertices.len() as u32;
    let mut put = |pos: Pos2, color: Color32| m.vertices.push(epaint::Vertex { pos, uv: epaint::WHITE_UV, color });
    let (inner, outer) = ((half - soft / 2.0).max(0.0), half + soft / 2.0);
    for (i, p) in points.iter().enumerate() {
        let side = |a: Pos2, b: Pos2| (b - a).normalized().rot90();
        let before = i.checked_sub(1).map(|j| side(points[j], *p));
        let after = points.get(i + 1).map(|q| side(*p, *q));
        let n = match (before, after) {
            (Some(a), Some(b)) => {
                let mid = (a + b).normalized();
                // A sharp turn's corner is cut short.
                mid / mid.dot(a).max(0.5)
            }
            (a, b) => a.or(b).unwrap_or(Vec2::ZERO),
        };
        put(*p - n * outer, Color32::TRANSPARENT);
        put(*p - n * inner, color);
        put(*p + n * inner, color);
        put(*p + n * outer, Color32::TRANSPARENT);
    }
    for i in 1..points.len() as u32 {
        let (a, b) = (from + (i - 1) * 4, from + i * 4);
        for k in 0..3 {
            m.indices.extend([a + k, a + k + 1, b + k, b + k, a + k + 1, b + k + 1]);
        }
    }
    // Streets are cut where they meet: a round end fills the corner.
    if round && width > 3.0 {
        for p in [points[0], points[points.len() - 1]] {
            let at = m.vertices.len() as u32;
            m.vertices.push(epaint::Vertex { pos: p, uv: epaint::WHITE_UV, color });
            for i in 0..12 {
                let pos = p + Vec2::angled(i as f32 * std::f32::consts::TAU / 12.0) * inner.max(half - 0.3);
                m.vertices.push(epaint::Vertex { pos, uv: epaint::WHITE_UV, color });
                m.indices.extend([at, at + 1 + i, at + 1 + (i + 1) % 12]);
            }
        }
    }
}

/// How the view lies on the screen.
#[derive(Clone, Copy)]
pub struct View {
    pub rect: Rect,
    pub mid: Spot,
    /// The world's side, in points.
    pub scale: f64,
}

impl View {
    pub fn put(&self, p: Spot) -> Pos2 {
        self.rect.center() + vec2(((p.x - self.mid.x) * self.scale) as f32, ((p.y - self.mid.y) * self.scale) as f32)
    }

    /// The zoom as the tiles count it, whose world starts at 512 points.
    fn zoom(&self) -> f32 {
        (self.scale / 512.0).log2() as f32
    }

    fn tile(&self, (z, x, y): At) -> Rect {
        let n = f64::from(1u32 << z);
        let corner = |x: u32, y: u32| self.put(Spot { x: f64::from(x) / n, y: f64::from(y) / n });
        Rect::from_min_max(corner(x, y), corner(x + 1, y + 1))
    }

    /// The tiles it shows, the middle ones first.
    fn tiles(&self) -> Vec<At> {
        let z = (self.zoom().floor() as i32).clamp(i32::from(FIRST), i32::from(LAST)) as u8;
        let n = f64::from(1u32 << z);
        let half = (self.rect.size() / 2.0, self.scale);
        let range = |mid: f64, half: f32| {
            let half = f64::from(half) / self.scale;
            let at = |v: f64| (v * n).floor().clamp(0.0, n - 1.0) as u32;
            at(mid - half)..=at(mid + half)
        };
        let mut all: Vec<At> = range(self.mid.y, half.0.y).flat_map(|y| range(self.mid.x, half.0.x).map(move |x| (z, x, y))).collect();
        let off = |(_, x, y): &At| (f64::from(*x) + 0.5 - self.mid.x * n).powi(2) + (f64::from(*y) + 0.5 - self.mid.y * n).powi(2);
        all.sort_by(|a, b| off(a).total_cmp(&off(b)));
        all
    }
}

fn paint(t: &Tile, at: Rect, clip: Rect, zoom: f32, l: &Look, soft: f32) -> Mesh {
    let mut m = Mesh::default();
    let side = at.width();
    let put = |p: &Pos2| at.min + p.to_vec2() * side;
    m.add_colored_rect(clip, l.land);
    let mut fills = |from: Fill, to: Fill| {
        for (kind, points, triangles) in t.fills.iter().filter(|f| f.0 >= from && f.0 <= to) {
            let color = match kind {
                Fill::Park => l.park,
                Fill::Water => l.water,
                Fill::Homes => l.homes,
                Fill::Wood if zoom >= 9.0 => l.wood,
                Fill::Runway if zoom >= 12.0 => l.apron,
                Fill::Building if zoom >= 12.5 => l.building,
                Fill::Pier => l.land,
                _ => continue,
            };
            let n = m.vertices.len() as u32;
            m.vertices.extend(points.iter().map(|p| epaint::Vertex { pos: put(p), uv: epaint::WHITE_UV, color }));
            m.indices.extend(triangles.iter().map(|i| i + n));
        }
    };
    fills(Fill::Park, Fill::Pier);
    // What can be seen of them, each with no more points than show.
    let seen: Vec<(Line, Vec<Pos2>)> = (t.lines.iter())
        .filter(|(_, around, _)| clip.expand(20.0).intersects(Rect::from_min_max(put(&around.min), put(&around.max))))
        .filter_map(|(kind, _, points)| {
            let mut out: Vec<Pos2> = Vec::with_capacity(points.len());
            for (i, p) in points.iter().enumerate() {
                let q = put(p);
                let near = out.last().is_some_and(|l| l.distance_sq(q) < 0.6);
                if near && i + 1 == points.len() && out.len() > 1 {
                    out.pop();
                }
                if !near || i + 1 == points.len() {
                    out.push(q);
                }
            }
            (out.len() > 1 && out[0] != out[1]).then_some((*kind, out))
        })
        .collect();
    let major = grown(zoom, 1.3, (10.0, 2.0), (20.0, 20.0));
    let motorway = grown(zoom, 1.4, (6.0, 1.3), (20.0, 30.0));
    let minor = grown(zoom, 1.55, (13.0, 1.8), (20.0, 20.0)) * if zoom < 13.0 { 0.6 } else { 1.0 };
    let mut draw = |kinds: &[Line], width: f32, color: Color32, round: bool| {
        for (_, points) in seen.iter().filter(|s| kinds.contains(&s.0)) {
            strip(&mut m, points, width, color, soft, round);
        }
    };
    draw(&[Line::Stream], grown(zoom, 1.3, (8.0, 1.0), (18.0, 6.0)), l.water, false);
    if zoom >= 11.0 {
        draw(&[Line::Taxiway], grown(zoom, 1.55, (13.0, 1.8), (20.0, 20.0)), l.street, true);
        draw(&[Line::Runway], grown(zoom, 1.5, (11.0, 4.0), (17.0, 50.0)), l.apron, false);
    }
    draw(&[Line::Pier], grown(zoom, 1.2, (15.0, 1.0), (17.0, 4.0)), l.land, true);
    if zoom >= 12.5 {
        draw(&[Line::Rail], grown(zoom, 1.3, (13.0, 1.2), (20.0, 5.0)), l.rail, false);
        draw(&[Line::Path], grown(zoom, 1.2, (13.0, 0.8), (20.0, 8.0)), l.street, true);
    }
    // Every edge before any street, so that they open into each other.
    if zoom >= 14.0 {
        draw(&[Line::Minor], minor + 1.5, l.edge.gamma_multiply(0.6), true);
    }
    if zoom >= 11.0 {
        draw(&[Line::Major], major + 1.5, l.edge, true);
    }
    if zoom >= 6.0 {
        draw(&[Line::Motorway], motorway + 1.5, l.edge, true);
    }
    draw(&[Line::Minor], minor, l.street, true);
    draw(&[Line::Major], if zoom < 11.0 { 1.5 } else { major }, if zoom < 11.0 { l.apron } else { l.major }, true);
    draw(&[Line::Motorway], motorway, l.motorway, true);
    if zoom >= 8.0 {
        draw(&[Line::Region], 1.0, l.border.gamma_multiply(0.7), false);
    }
    draw(&[Line::Country], grown(zoom, 1.1, (5.0, 1.2), (12.0, 3.0)), l.border, false);
    m
}

enum Said {
    Tile(At, Option<Tile>),
    /// The web was out of reach for it.
    Away(At),
}

#[derive(Default)]
struct Wanted {
    list: Vec<At>,
    busy: HashSet<At>,
    over: bool,
}

type Shared = Arc<(Mutex<Wanted>, Condvar)>;

struct Held {
    tile: Tile,
    used: u64,
}

/// The tiles this window holds, and the threads that fetch them.
pub struct Streets {
    pub base: String,
    dir: Option<PathBuf>,
    held: HashMap<At, Held>,
    away: HashMap<At, Instant>,
    frame: u64,
    wanted: Option<Shared>,
    to: Sender<Said>,
    from: Receiver<Said>,
}

impl Default for Streets {
    fn default() -> Self {
        let (to, from) = channel();
        // Aleph's own name for a stand-in's address.
        let base = std::env::var("ALEPH_MAP_URL").unwrap_or_else(|_| "https://tiles.openfreemap.org".into());
        Self { base, dir: None, held: HashMap::new(), away: HashMap::new(), frame: 0, wanted: None, to, from }
    }
}

impl Drop for Streets {
    fn drop(&mut self) {
        self.stop();
    }
}

fn age(path: &Path) -> Option<Duration> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(m).unwrap_or_default())
}

/// Lets go of the oldest once there is too much.
fn prune(dir: &Path) {
    let mut all = vec![];
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => open.push(e.path()),
                Ok(m) => all.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())),
                Err(_) => {}
            }
        }
    }
    let mut bytes: u64 = all.iter().map(|a| a.1).sum();
    if bytes <= KEPT {
        return;
    }
    all.sort();
    for (_, size, path) in all {
        if bytes <= KEPT / 10 * 9 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            bytes -= size;
        }
    }
}

/// What asks the web, shared by the threads.
struct Source {
    agent: ureq::Agent,
    base: String,
    dir: Option<PathBuf>,
    /// The address of a tile, and when it was asked for.
    index: Mutex<Option<(String, Instant)>>,
}

impl Source {
    fn get(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        match self.agent.get(url).call() {
            Ok(r) => {
                let mut bytes = vec![];
                r.into_body().into_reader().take(20_000_000).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                Ok(Some(bytes))
            }
            Err(ureq::Error::StatusCode(404 | 410 | 204)) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let Some(at) = self.dir.as_ref().map(|d| d.join(name)) else { return };
        let new = at.with_extension("new");
        // One that can't be kept is asked for again.
        let _ = at.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, &at));
    }

    fn template(&self) -> Result<String, String> {
        let mut index = self.index.lock().map_err(|e| e.to_string())?;
        if let Some((t, at)) = &*index
            && at.elapsed() < INDEX
        {
            return Ok(t.clone());
        }
        let file = self.dir.as_ref().map(|d| d.join("planet.json"));
        let kept = || file.as_ref().and_then(|f| std::fs::read(f).ok());
        let of = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|v| v["tiles"][0].as_str().map(str::to_string));
        let fresh = file.as_ref().and_then(|f| age(f)).is_some_and(|a| a < INDEX);
        let found = if let (true, Some(t)) = (fresh, kept().and_then(|b| of(&b))) {
            t
        } else {
            match self.get(&format!("{}/planet", self.base)) {
                Ok(Some(b)) if of(&b).is_some() => {
                    self.write("planet.json", &b);
                    of(&b).unwrap_or_default()
                }
                // The last one named may still be there.
                other => kept().and_then(|b| of(&b)).ok_or_else(|| other.err().unwrap_or_else(|| "no index".into()))?,
            }
        };
        *index = Some((found.clone(), Instant::now()));
        Ok(found)
    }

    fn tile(&self, (z, x, y): At, say: &dyn Fn(Said), lang: &str) {
        let at = (z, x, y);
        let name = format!("{z}/{x}/{y}.pbf");
        let file = self.dir.as_ref().map(|d| d.join(&name));
        let kept = file.as_ref().and_then(|f| std::fs::read(f).ok());
        let stale = file.as_ref().and_then(|f| age(f)).is_none_or(|a| a > STALE);
        if let Some(b) = &kept {
            say(Said::Tile(at, Some(Tile::read(b, lang))));
            if !stale {
                return;
            }
        }
        let got = self.template().and_then(|t| self.get(&t.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string())));
        match got {
            Ok(b) => {
                let b = b.unwrap_or_default();
                self.write(&name, &b);
                say(Said::Tile(at, Some(Tile::read(&b, lang))));
            }
            Err(_) if kept.is_some() => {}
            Err(_) => say(Said::Away(at)),
        }
    }
}

/// The two letters of the system's language.
pub(crate) fn language() -> String {
    let said = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty()).unwrap_or_default();
    let two: String = said.chars().take_while(char::is_ascii_lowercase).collect();
    if two.len() == 2 || two.len() == 3 { two } else { "en".into() }
}

impl Streets {
    pub fn keep_in(&mut self, dir: &Path) {
        self.dir = Some(dir.join("map"));
    }

    fn stop(&mut self) {
        if let Some(w) = self.wanted.take() {
            if let Ok(mut l) = w.0.lock() {
                l.over = true;
            }
            w.1.notify_all();
        }
    }

    /// Lets go of what is held, and of what is kept on this computer.
    pub fn forget(&mut self) {
        self.stop();
        self.held.clear();
        self.away.clear();
        if let Some(d) = &self.dir {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    pub fn offline(&self) -> bool {
        !self.away.is_empty()
    }

    fn start(&self, ctx: &egui::Context) -> Shared {
        let shared: Shared = Arc::default();
        let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).user_agent(concat!("aleph-rust/", env!("CARGO_PKG_VERSION")));
        let source = Arc::new(Source { agent: config.build().into(), base: self.base.clone(), dir: self.dir.clone(), index: Mutex::new(None) });
        if let Some(d) = self.dir.clone() {
            std::thread::spawn(move || prune(&d));
        }
        let lang = language();
        for _ in 0..WORKERS {
            let (shared, source, to, ctx, lang) = (shared.clone(), source.clone(), self.to.clone(), ctx.clone(), lang.clone());
            std::thread::spawn(move || {
                while let Some(at) = next(&shared) {
                    source.tile(
                        at,
                        &|s| {
                            let _ = to.send(s);
                            ctx.request_repaint();
                        },
                        &lang,
                    );
                    if let Ok(mut w) = shared.0.lock() {
                        w.busy.remove(&at);
                    }
                }
            });
        }
        shared
    }

    /// Draws the streets of a view, over the built-in world, and asks for what
    /// is missing. Says whether there was any to draw.
    pub fn draw(&mut self, p: &egui::Painter, v: &View, dark: bool) -> bool {
        for s in self.from.try_iter() {
            match s {
                Said::Tile(at, tile) => {
                    self.away.remove(&at);
                    self.held.insert(at, Held { tile: tile.unwrap_or_default(), used: self.frame });
                }
                Said::Away(at) => {
                    self.away.insert(at, Instant::now());
                }
            }
        }
        self.away.retain(|_, t| t.elapsed() < RETRY);
        if v.zoom() < f32::from(FIRST) {
            return false;
        }
        self.frame += 1;
        let l = look(dark);
        let soft = 1.0 / p.ctx().pixels_per_point();
        let mut missing = vec![];
        let mut any = false;
        for at in v.tiles() {
            if !self.held.contains_key(&at) && !self.away.contains_key(&at) {
                missing.push(at);
            }
            // The tile itself, or the nearest one above it.
            let Some(from) = (0..=at.0 - FIRST).map(|up| (at.0 - up, at.1 >> up, at.2 >> up)).find(|a| self.held.contains_key(a)) else { continue };
            any = true;
            let px = p.ctx().pixels_per_point();
            let r = v.tile(at);
            let whole = |p: Pos2| pos2((p.x * px).round() / px, (p.y * px).round() / px);
            let clip = Rect::from_min_max(whole(r.min), whole(r.max)).intersect(v.rect);
            if let Some(h) = self.held.get_mut(&from) {
                h.used = self.frame;
                p.with_clip_rect(clip).add(egui::Shape::mesh(paint(&h.tile, v.tile(from), clip, v.zoom(), &l, soft)));
            }
        }
        if !self.away.is_empty() {
            p.ctx().request_repaint_after(RETRY);
        }
        if self.wanted.is_none() && !missing.is_empty() {
            self.wanted = Some(self.start(p.ctx()));
        }
        if let Some(w) = &self.wanted
            && let Ok(mut l) = w.0.lock()
        {
            // The last one is taken first. What is no longer looked at is not asked for.
            missing.reverse();
            l.list = missing;
            w.1.notify_all();
        }
        if self.held.len() > HELD {
            let mut by: Vec<(u64, At)> = self.held.iter().map(|(a, h)| (h.used, *a)).collect();
            by.sort();
            for (_, a) in by.into_iter().take(self.held.len() - HELD).filter(|(u, _)| *u < self.frame) {
                self.held.remove(&a);
            }
        }
        any
    }

    /// The names of a view's places and streets, where nothing else is written.
    pub fn draw_names(&self, p: &egui::Painter, v: &View, dark: bool, taken: &mut Vec<Rect>) {
        let l = look(dark);
        let zoom = v.zoom();
        let mut from: Vec<At> = v.tiles().iter().filter_map(|at| (0..=at.0 - FIRST).map(|up| (at.0 - up, at.1 >> up, at.2 >> up)).find(|a| self.held.contains_key(a))).collect();
        from.sort();
        from.dedup();
        let mut all: Vec<(Rect, &Label)> = from.iter().flat_map(|a| self.held[a].tile.names.iter().map(|n| (v.tile(*a), n))).collect();
        all.sort_by(|a, b| a.1.kind.cmp(&b.1.kind).then(a.1.rank.total_cmp(&b.1.rank)));
        let mut said: HashMap<&str, Vec<Pos2>> = HashMap::new();
        for (at, n) in all {
            let (shown, size, color) = match n.kind {
                Named::Country => (zoom < 8.0, 13.0, l.ink),
                Named::State => (zoom < 8.0, 11.0, l.faint),
                Named::Capital | Named::City => (zoom < 15.0, grown(zoom, 1.2, (5.0, 12.0), (11.0, 17.0)), l.ink),
                Named::Town => ((6.5..16.0).contains(&zoom), grown(zoom, 1.2, (7.0, 11.0), (12.0, 14.0)), l.ink),
                Named::Village => (zoom >= 9.0, 12.0, l.ink),
                Named::Part => (zoom >= 11.0, 11.0, l.faint),
                Named::Water => (zoom >= 6.0, 12.0, l.sea_ink),
                Named::BigStreet => (zoom >= 12.2, 12.0, l.faint),
                Named::Street => (zoom >= 14.7, 12.0, l.faint),
            };
            if !shown {
                continue;
            }
            let points: Vec<Pos2> = n.along.iter().map(|p| at.min + p.to_vec2() * at.width()).collect();
            if !v.rect.expand(80.0).intersects(Rect::from_points(&points)) {
                continue;
            }
            let g = p.layout_no_wrap(n.text.clone(), FontId::proportional(size), color);
            let Some((mid, angle)) = written(&points, g.size().x) else { continue };
            let near = if points.len() > 1 { 260.0 } else { 60.0 };
            if !v.rect.contains(mid) || said.get(n.text.as_str()).is_some_and(|l| l.iter().any(|q| q.distance(mid) < near)) {
                continue;
            }
            let turned = egui::emath::Rot2::from_angle(angle);
            let half = g.size() / 2.0;
            let room = Rect::from_points(&[vec2(half.x, half.y), vec2(-half.x, half.y), vec2(half.x, -half.y), vec2(-half.x, -half.y)].map(|c| mid + turned * c)).expand(2.0);
            if taken.iter().any(|r| r.intersects(room)) {
                continue;
            }
            taken.push(room);
            said.entry(&n.text).or_default().push(mid);
            let start = mid - turned * half;
            // Written in the land's color around it first, to be read over a street.
            for (off, color) in [(vec2(-1.0, 0.0), l.land), (vec2(1.0, 0.0), l.land), (vec2(0.0, -1.0), l.land), (vec2(0.0, 1.0), l.land), (Vec2::ZERO, color)] {
                if n.kind == Named::Water && off != Vec2::ZERO {
                    continue;
                }
                p.add(epaint::TextShape::new(start + off, g.clone(), color).with_override_text_color(color).with_angle(angle));
            }
        }
    }
}

fn next(shared: &Shared) -> Option<At> {
    let mut w = shared.0.lock().ok()?;
    loop {
        if w.over {
            return None;
        }
        while let Some(at) = w.list.pop() {
            if w.busy.insert(at) {
                return Some(at);
            }
        }
        w = shared.1.wait(w).ok()?;
    }
}

/// Where a name of this width goes: on its point, or along the middle of its
/// line where that is straight enough, never upside down.
fn written(points: &[Pos2], width: f32) -> Option<(Pos2, f32)> {
    if points.len() == 1 {
        return Some((points[0], 0.0));
    }
    let long: f32 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    if long < width + 8.0 {
        return None;
    }
    let at = |far: f32| {
        let mut left = far;
        for p in points.windows(2) {
            let d = p[0].distance(p[1]);
            if left <= d {
                return p[0] + (p[1] - p[0]) * (left / d.max(1e-6));
            }
            left -= d;
        }
        points[points.len() - 1]
    };
    let (a, b) = (at((long - width) / 2.0), at((long + width) / 2.0));
    if a.distance(b) < width * 0.97 {
        return None;
    }
    let along = if b.x < a.x { a - b } else { b - a };
    Some((a + (b - a) / 2.0, along.angle()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(mut n: u64, out: &mut Vec<u8>) {
        while n > 127 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn bytes(field: u64, b: &[u8], out: &mut Vec<u8>) {
        number(field << 3 | 2, out);
        number(b.len() as u64, out);
        out.extend(b);
    }

    fn shape(parts: &[&[(i64, i64)]], closed: bool) -> Vec<u8> {
        let (mut out, mut last) = (vec![], (0, 0));
        for part in parts {
            for (i, p) in part.iter().enumerate() {
                match i {
                    0 => number(9, &mut out),
                    1 => number((part.len() as u64 - 1) << 3 | 2, &mut out),
                    _ => {}
                }
                for d in [p.0 - last.0, p.1 - last.1] {
                    number((d << 1 ^ d >> 63) as u64, &mut out);
                }
                last = *p;
            }
            if closed {
                number(15, &mut out);
            }
        }
        out
    }

    /// A layer with one feature.
    fn layer(name: &str, kind: u64, tags: &[(&str, &str)], shape: &[u8]) -> Vec<u8> {
        let (mut l, mut f, mut pairs) = (vec![], vec![], vec![]);
        bytes(1, name.as_bytes(), &mut l);
        for (i, (k, v)) in tags.iter().enumerate() {
            number(i as u64, &mut pairs);
            number(i as u64, &mut pairs);
            bytes(3, k.as_bytes(), &mut l);
            let mut value = vec![];
            bytes(1, v.as_bytes(), &mut value);
            bytes(4, &value, &mut l);
        }
        bytes(2, &pairs, &mut f);
        number(3 << 3, &mut f);
        number(kind, &mut f);
        bytes(4, shape, &mut f);
        bytes(2, &f, &mut l);
        let mut out = vec![];
        bytes(3, &l, &mut out);
        out
    }

    #[test]
    fn a_tile_is_read_with_its_holes_and_names() {
        let ring: &[(i64, i64)] = &[(0, 0), (4096, 0), (4096, 4096), (0, 4096)];
        let hole: &[(i64, i64)] = &[(1024, 1024), (1024, 3072), (3072, 3072), (3072, 1024)];
        let mut tile = layer("water", 3, &[("class", "lake")], &shape(&[ring, hole], true));
        tile.extend(layer("transportation", 2, &[("class", "motorway")], &shape(&[&[(0, 0), (2048, 2048)]], false)));
        tile.extend(layer("place", 1, &[("class", "city"), ("name", "Lisboa"), ("name:sv", "Lissabon")], &shape(&[&[(2048, 1024)]], false)));
        let t = Tile::read(&tile, "sv");
        let (kind, points, triangles) = &t.fills[0];
        let size: f32 = triangles.chunks(3).map(|c| area(&[0, 1, 2].map(|i| points[c[i] as usize])).abs() / 2.0).sum();
        assert_eq!((*kind, points.len()), (Fill::Water, 8));
        assert!((size - 0.75).abs() < 1e-4, "{size}");
        assert_eq!((t.lines[0].0, t.lines[0].2[1]), (Line::Motorway, pos2(0.5, 0.5)));
        assert_eq!((t.names[0].text.as_str(), t.names[0].along[0]), ("Lissabon", pos2(0.5, 0.25)));
        // Half a tile is read as far as it goes.
        for n in 0..tile.len() {
            Tile::read(&tile[..n], "en");
        }
    }

    #[test]
    fn a_name_is_written_along_a_straight_street_the_right_way_up() {
        let (at, angle) = written(&[pos2(100.0, 0.0), pos2(0.0, 0.0)], 40.0).unwrap();
        assert_eq!((at, angle), (pos2(50.0, 0.0), 0.0));
        assert_eq!(written(&[pos2(0.0, 0.0), pos2(20.0, 0.0)], 40.0), None);
        assert_eq!(written(&[pos2(0.0, 0.0), pos2(40.0, 0.0), pos2(40.0, 40.0)], 60.0), None);
    }
}
