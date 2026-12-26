//! Reading a PDF: its pages as pictures, their letters with the place of each,
//! and their links. All of it happens on a thread of its own, which draws what
//! is asked for last; a page it can't read stays blank.

use eframe::egui::{self, Rect, pos2};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask, interpret_page};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, ObjRef, Object, ObjectIdentifier, String as Text};
use hayro::kurbo::{Affine, BezPath, Point};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// The largest side a page is drawn at, in pixels.
const SIDE: f32 = 6000.0;

/// The same, on a graphics card that may not take as much.
pub fn side(ctx: &egui::Context) -> f32 {
    SIDE.min(ctx.input(|i| i.max_texture_side) as f32 - 1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Web(String),
    /// A page of the document, from 0, and how far down it.
    Page(usize, f32),
}

/// A page's letters in the order it writes them, spaces and line ends put in,
/// each with its box in the page's points from its top left.
#[derive(Clone, Debug, Default)]
pub struct Letters {
    pub chars: Vec<char>,
    pub boxes: Vec<Rect>,
    pub links: Vec<(Rect, Link)>,
}

impl Letters {
    pub fn text(&self, from: usize, to: usize) -> String {
        self.chars[from.min(self.chars.len())..to.min(self.chars.len())].iter().collect()
    }

    /// The boxes of a run of letters, one a line.
    pub fn lines(&self, from: usize, to: usize) -> Vec<Rect> {
        let mut out: Vec<Rect> = vec![];
        for (c, b) in self.chars.iter().zip(&self.boxes).take(to).skip(from).filter(|(_, b)| b.is_positive()) {
            match out.last_mut() {
                Some(l) if !c.is_whitespace() && (l.center().y - b.center().y).abs() < l.height().max(b.height()) * 0.5 && b.left() > l.left() - 1.0 => *l = l.union(*b),
                _ if c.is_whitespace() => {}
                _ => out.push(*b),
            }
        }
        out
    }

    /// The gap between letters nearest to a point.
    pub fn at(&self, p: egui::Pos2) -> Option<usize> {
        let far = |b: &Rect| {
            let d = |v: f32, lo: f32, hi: f32| (lo - v).max(v - hi).max(0.0);
            // Another line is further than any letter of this one.
            d(p.y, b.top(), b.bottom()) * 8.0 + d(p.x, b.left(), b.right())
        };
        let near = self.boxes.iter().enumerate().filter(|(_, b)| b.is_positive()).min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        Some(near.0 + usize::from(p.x > near.1.center().x))
    }
}

pub enum Said {
    /// The size of every page, in points.
    Opened(Vec<egui::Vec2>),
    Failed(String),
    Drawn { page: usize, wide: u32, picture: egui::ColorImage },
    Read { page: usize, letters: Letters },
}

/// What the window wants of a document, the first of it first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    /// Pages, and how many pixels wide.
    pub pages: Vec<(usize, u32)>,
    /// Every page's letters, to find words in.
    pub all: bool,
}

pub struct Reading {
    ask: Sender<Want>,
    pub said: Receiver<Said>,
    last: Want,
}

impl Reading {
    pub fn open(path: PathBuf, ctx: &egui::Context) -> Self {
        let (ask, asked) = channel();
        let (say, said) = channel();
        let (ctx, side) = (ctx.clone(), side(ctx));
        std::thread::spawn(move || {
            let tell = |s| {
                let heard = say.send(s).is_ok();
                ctx.request_repaint();
                heard
            };
            if let Err(why) = work(&path, side, &asked, &tell) {
                tell(Said::Failed(why));
            }
        });
        Self { ask, said, last: Want::default() }
    }

    pub fn want(&mut self, want: Want) {
        if want != self.last {
            let _ = self.ask.send(want.clone());
            self.last = want;
        }
    }
}

fn load(path: &Path) -> Result<Pdf, String> {
    let bytes = std::fs::read(path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "The file is gone from this workspace.".to_string() } else { e.to_string() })?;
    match catch_unwind(|| Pdf::new(bytes)) {
        Ok(Ok(p)) if !p.pages().is_empty() => Ok(p),
        _ => Err("This PDF can't be read. It may be damaged, or ask for a password.".into()),
    }
}

fn work(path: &Path, side: f32, asked: &Receiver<Want>, tell: &dyn Fn(Said) -> bool) -> Result<(), String> {
    let pdf = load(path)?;
    let pages = pdf.pages();
    tell(Said::Opened(pages.iter().map(|p| p.render_dimensions().into()).collect()));
    let cache = RenderCache::new();
    let mut want = Want::default();
    let mut drawn: Vec<u32> = vec![0; pages.len()];
    let mut read = vec![false; pages.len()];
    loop {
        // The latest word is what counts.
        while let Ok(w) = asked.try_recv() {
            want = w;
        }
        // A page let go is drawn again when it is wanted again.
        for (i, d) in drawn.iter_mut().enumerate() {
            if !want.pages.iter().any(|(p, _)| *p == i) {
                *d = 0;
            }
        }
        let draw = want.pages.iter().copied().find(|(p, w)| *p < pages.len() && drawn[*p] != *w);
        let text = want.pages.iter().map(|x| x.0).chain(if want.all { 0..pages.len() } else { 0..0 }).find(|p| read.get(*p) == Some(&false));
        let heard = if let Some((page, wide)) = draw {
            drawn[page] = wide;
            let picture = catch_unwind(AssertUnwindSafe(|| draw_page(&pdf, page, wide, side, &cache))).ok().flatten();
            picture.is_none_or(|picture| tell(Said::Drawn { page, wide, picture }))
        } else if let Some(page) = text {
            read[page] = true;
            let letters = catch_unwind(AssertUnwindSafe(|| letters(&pdf, page))).unwrap_or_default();
            tell(Said::Read { page, letters })
        } else {
            match asked.recv() {
                Ok(w) => want = w,
                Err(_) => return Ok(()),
            }
            true
        };
        if !heard {
            return Ok(());
        }
    }
}

fn draw_page<'a>(pdf: &'a Pdf, page: usize, wide: u32, side: f32, cache: &RenderCache<'a>) -> Option<egui::ColorImage> {
    let page = pdf.pages().get(page)?;
    let (w, h) = page.render_dimensions();
    let k = (wide as f32 / w).min(side / w).min(side / h);
    let settings = PixmapSettings { x_scale: k, y_scale: k, bg_color: WHITE };
    let p = hayro::render(page, cache, &InterpreterSettings::default(), &Default::default(), &settings);
    let size = [p.width() as usize, p.height() as usize];
    // On white paper nothing is see-through.
    let pixels = p.data().iter().map(|c| egui::Color32::from_rgb(c.r, c.g, c.b)).collect();
    (size[0] * size[1] > 0).then(|| egui::ColorImage::new(size, pixels))
}

/// The first page alone, for the row that links the file.
pub fn first_page(path: &Path, wide: u32, side: f32) -> Option<egui::ColorImage> {
    let pdf = load(path).ok()?;
    catch_unwind(AssertUnwindSafe(|| draw_page(&pdf, 0, wide, side, &RenderCache::new()))).ok().flatten()
}

pub fn letters(pdf: &Pdf, page: usize) -> Letters {
    let Some(p) = pdf.pages().get(page) else { return Letters::default() };
    let (w, h) = p.render_dimensions();
    let place = p.initial_transform(true).to_kurbo();
    let cache = InterpreterCache::new();
    let mut ctx = Context::new(place, hayro::kurbo::Rect::new(0.0, 0.0, w.into(), h.into()), &cache, p.xref(), InterpreterSettings::default());
    let mut pen = Pen::default();
    interpret_page(p, &mut ctx, &mut pen);
    pen.out.links = links(pdf, page, place);
    pen.out
}

/// Takes down the letters of a page instead of drawing them.
#[derive(Default)]
struct Pen {
    out: Letters,
    /// Where the last letter ended.
    end: Option<Point>,
}

fn apart(c: char) -> String {
    match c {
        '\u{fb00}' => "ff".into(),
        '\u{fb01}' => "fi".into(),
        '\u{fb02}' => "fl".into(),
        '\u{fb03}' => "ffi".into(),
        '\u{fb04}' => "ffl".into(),
        '\u{fb05}' | '\u{fb06}' => "st".into(),
        _ => c.into(),
    }
}

impl Pen {
    fn put(&mut self, said: &str, at: Affine, advance: f64) {
        let (from, to, up) = (at * Point::ZERO, at * Point::new(advance, 0.0), at * Point::new(0.0, 1000.0));
        let size = (up - from).hypot();
        if size < 0.01 || !size.is_finite() {
            return;
        }
        let along = at * Point::new(1000.0, 0.0) - from;
        let along = along / along.hypot().max(1e-6);
        if let Some(end) = self.end {
            let gap = from - end;
            let (on, off) = (gap.dot(along) / size, gap.cross(along).abs() / size);
            let last = self.out.chars.last().copied().unwrap_or('\n');
            // A new line, or a new place on the page; a gap within a line is a space.
            let new = if off > 0.45 || on < -0.6 { Some('\n') } else { (on > 0.17).then_some(' ') };
            if let Some(c) = new.filter(|c| *c == '\n' || !said.starts_with(' ')).filter(|_| !last.is_whitespace()) {
                self.out.chars.push(c);
                self.out.boxes.push(Rect::ZERO);
            }
        }
        self.end = Some(to);
        // Ligatures are the letters they join.
        let said: String = said.chars().filter(|c| !c.is_control()).flat_map(|c| apart(c).chars().collect::<Vec<_>>()).collect();
        let n = said.chars().count().max(1) as f64;
        for (i, c) in said.chars().enumerate() {
            let (a, b) = (advance * i as f64 / n, advance * (i + 1) as f64 / n);
            let corners = [Point::new(a, -220.0), Point::new(b, -220.0), Point::new(a, 780.0), Point::new(b, 780.0)].map(|p| at * p);
            self.out.chars.push(c);
            self.out.boxes.push(Rect::from_points(&corners.map(|p| pos2(p.x as f32, p.y as f32))));
        }
    }
}

impl<'a> Device<'a> for Pen {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for g in run.glyphs() {
            let advance = match &**g {
                Glyph::Outline(o) => o.advance_width(),
                Glyph::Type3(o) => o.advance_width(),
            };
            let said = match g.as_unicode() {
                Some(hayro::hayro_interpret::hayro_cmap::BfString::Char(c)) => c.to_string(),
                Some(hayro::hayro_interpret::hayro_cmap::BfString::String(s)) => s,
                None => continue,
            };
            self.put(&said, props.transform * g.transform(), f64::from(advance.unwrap_or(500.0)));
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn links(pdf: &Pdf, page: usize, place: Affine) -> Vec<(Rect, Link)> {
    let Some(p) = pdf.pages().get(page) else { return vec![] };
    let Some(all) = p.raw().get::<Array>("Annots") else { return vec![] };
    let one = |a: Dict| {
        a.get::<Name>("Subtype").filter(|n| n.as_str() == "Link")?;
        let r: Vec<f32> = a.get::<Array>("Rect")?.iter::<f32>().collect();
        let [x0, y0, x1, y1] = r[..] else { return None };
        let corners = [(x0, y0), (x1, y1)].map(|(x, y)| place * Point::new(x.into(), y.into())).map(|p| pos2(p.x as f32, p.y as f32));
        let act = a.get::<Dict>("A");
        let web = act.as_ref().and_then(|a| a.get::<Text>("URI")).map(|u| String::from_utf8_lossy(u.as_bytes()).into_owned());
        let to = match web {
            Some(u) => Link::Web(Some(u).filter(|u| ["http://", "https://", "mailto:"].iter().any(|s| u.to_lowercase().starts_with(s)))?),
            None => landing(pdf, a.get::<Object>("Dest").or_else(|| act?.get::<Object>("D"))?, 0)?,
        };
        Some((Rect::from_points(&corners), to))
    };
    all.iter::<Dict>().filter_map(one).collect()
}

/// The page a destination names, by itself or by a name of the document's.
fn landing(pdf: &Pdf, dest: Object, depth: usize) -> Option<Link> {
    if depth > 3 {
        return None;
    }
    let named = |name: &[u8]| {
        let root: Dict = pdf.xref().get(pdf.xref().root_id())?;
        let old = root.get::<Dict>("Dests").and_then(|d| d.get::<Object>(name));
        landing(pdf, old.or_else(|| in_tree(&root.get::<Dict>("Names")?.get::<Dict>("Dests")?, name, 0))?, depth + 1)
    };
    match dest {
        Object::Name(n) => named(n.as_ref()),
        Object::String(s) => named(s.as_bytes()),
        Object::Dict(d) => landing(pdf, d.get::<Object>("D")?, depth + 1),
        Object::Array(a) => {
            let Some(MaybeRef::Ref(to)) = a.raw_iter().next() else { return None };
            let is = |r: ObjRef| ObjectIdentifier::from(r);
            let page = pdf.pages().iter().position(|p| p.raw().obj_id() == Some(is(to)))?;
            let rest: Vec<Object> = a.iter::<Object>().skip(1).collect();
            let how = rest.first().cloned().and_then(Object::into_name)?;
            let y = match how.as_str() {
                "XYZ" => rest.get(2),
                "FitH" | "FitBH" => rest.get(1),
                _ => None,
            };
            let p = &pdf.pages()[page];
            let down: f32 = y.cloned().and_then(Object::into_f32).map_or(0.0, |y| (p.initial_transform(true).to_kurbo() * Point::new(0.0, y.into())).y as f32);
            Some(Link::Page(page, down.max(0.0)))
        }
        _ => None,
    }
}

fn in_tree<'a>(node: &Dict<'a>, name: &[u8], depth: usize) -> Option<Object<'a>> {
    if depth > 12 {
        return None;
    }
    if let Some(names) = node.get::<Array>("Names") {
        let all: Vec<Object> = names.iter::<Object>().collect();
        let found = all.chunks(2).find(|c| matches!(&c[0], Object::String(s) if s.as_bytes() == name));
        if let Some([_, to]) = found {
            return Some(to.clone());
        }
    }
    let within = |kid: &Dict<'a>| {
        let ends: Vec<Text> = kid.get::<Array>("Limits").map(|l| l.iter::<Text>().collect()).unwrap_or_default();
        !matches!(&ends[..], [a, b] if name < a.as_bytes() || name > b.as_bytes())
    };
    node.get::<Array>("Kids")?.iter::<Dict>().filter(within).find_map(|k| in_tree(&k, name, depth + 1))
}
