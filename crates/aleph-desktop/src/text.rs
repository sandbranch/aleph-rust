//! A line laid out: as it reads, or as it is while the caret is in it.

use crate::theme::{BODY, LEADING, Theme, italic, semibold, title};
use aleph_core::inline::{Piece, Style, Target, pieces};
use aleph_core::line::{Atom, Line};
use eframe::egui::text::{CCursor, LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{Align, Color32, FontFamily, FontId, Galley, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub size: f32,
    pub leading: f32,
    pub color: Color32,
    pub mono: bool,
    pub serif: bool,
    pub strike: bool,
}

impl Look {
    pub fn body(t: &Theme) -> Self {
        Self { size: BODY, leading: LEADING, color: t.ink, mono: false, serif: false, strike: false }
    }
    pub fn small(t: &Theme) -> Self {
        Self { size: 13.0, leading: 19.0, color: t.muted, mono: false, serif: false, strike: false }
    }
}

fn format(t: &Theme, look: Look, style: Style, link: bool) -> TextFormat {
    let font_id = if look.mono || style.code {
        FontId::monospace(look.size * 0.92)
    } else if look.serif {
        title(look.size)
    } else if style.bold {
        semibold(look.size)
    } else if style.italic {
        italic(look.size)
    } else {
        FontId::proportional(look.size)
    };
    let color = if link { t.accent } else { look.color };
    let line = |on: bool, c: Color32| if on { Stroke::new(1.0, c) } else { Stroke::NONE };
    TextFormat {
        font_id,
        color,
        line_height: Some(look.leading),
        valign: Align::Center,
        // Two faces are shipped upright and slanted; bold slanted is drawn from the bold.
        italics: style.italic && style.bold,
        underline: line(style.underline || link, if link { t.accent.gamma_multiply(0.35) } else { color }),
        strikethrough: line(style.strike || look.strike, color),
        background: if style.highlight { t.highlight } else if style.code { t.ink.gamma_multiply(0.07) } else { Color32::TRANSPARENT },
        ..Default::default()
    }
}

/// Adds text in one format, and says how many characters it was. In code no two
/// signs share a run, so `<=` stays the two characters it is and no ligature.
fn run(job: &mut LayoutJob, text: &str, f: TextFormat) -> usize {
    if f.font_id.family != FontFamily::Monospace {
        job.append(text, 0.0, f);
        return text.chars().count();
    }
    let sign = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
    let mut n = 0;
    for c in text.chars() {
        n += 1;
        let split = sign(c) && job.text.ends_with(sign);
        let start = job.text.len();
        if !split {
            job.append(c.encode_utf8(&mut [0; 4]), 0.0, f.clone());
            continue;
        }
        job.text.push(c);
        let byte_range = start.into()..job.text.len().into();
        job.sections.push(LayoutSection { leading_space: 0.0, byte_range, format: f.clone() });
    }
    n
}

pub struct Read {
    pub galley: Arc<Galley>,
    links: Vec<(Range<usize>, Target)>,
}

impl Read {
    pub fn link_at(&self, at: Vec2) -> Option<&Target> {
        if !Rect::from_min_size(Pos2::ZERO, self.galley.size()).contains(at.to_pos2()) {
            return None;
        }
        let c: usize = self.galley.cursor_from_pos(at).index.into();
        self.links.iter().find(|(r, _)| r.contains(&c) || (c == r.end && self.x(r.end) >= at.x)).map(|(_, t)| t)
    }
    fn x(&self, c: usize) -> f32 {
        self.galley.pos_from_cursor(CCursor::new(c)).left()
    }
}

/// `raw` as it reads, its markers gone.
pub fn read(ui: &Ui, t: &Theme, raw: &str, look: Look, width: f32, name: &dyn Fn(&str) -> Option<String>) -> Read {
    let list = if look.mono { vec![Piece { text: raw.to_string(), style: Style::default(), link: None }] } else { pieces(raw) };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let (mut links, mut at) = (vec![], 0);
    for p in list {
        // A link with no label, as Emacs lets one be typed, reads as its node.
        let text = match &p.link {
            Some(Target::Node(id)) if p.text.is_empty() => name(id).unwrap_or_else(|| "…".into()),
            _ => p.text,
        };
        let n = text.chars().count();
        run(&mut job, &text, format(t, look, p.style, p.link.is_some()));
        if let Some(target) = p.link {
            links.push((at..at + n, target));
        }
        at += n;
    }
    if at == 0 {
        job.append("", 0.0, format(t, look, Style::default(), false));
    }
    Read { galley: ui.painter().layout_job(job), links }
}

/// The colors of a code block's characters, one each.
fn code_colors(t: &Theme, code: &str, language: &str) -> Vec<Color32> {
    use crate::code::{Token, tokens};
    let of = |k: Token| match k {
        Token::Plain => t.ink,
        Token::Word => t.tag("", Some("purple")),
        Token::Text => t.tag("", Some("green")),
        Token::Number => t.tag("", Some("red")),
        Token::Name => t.tag("", Some("blue")),
        Token::Comment => t.muted,
    };
    tokens(code, language).into_iter().flat_map(|(text, k)| text.chars().map(move |_| k)).map(of).collect()
}

/// Gives a code block's text its colors. `skip` characters from `at` are being
/// composed, and aren't in the code yet.
fn paint_code(t: &Theme, job: &mut LayoutJob, code: &str, language: &str, at: usize, skip: usize) {
    let colors = code_colors(t, code, language);
    let old = std::mem::take(&mut job.sections);
    let text = std::mem::take(&mut job.text);
    let Some(base) = old.first().map(|s| s.format.clone()) else { return };
    let mut now = String::new();
    let mut color = base.color;
    for (i, c) in text.chars().enumerate() {
        let want = if i < at { colors.get(i) } else if i < at + skip { None } else { colors.get(i - skip) }.copied().unwrap_or(base.color);
        if want != color && !now.is_empty() {
            run(job, &std::mem::take(&mut now), TextFormat { color, ..base.clone() });
        }
        color = want;
        now.push(c);
    }
    run(job, &now, TextFormat { color, ..base });
}

/// A code block as it reads.
pub fn read_code(ui: &Ui, t: &Theme, code: &str, look: Look, width: f32, language: &str) -> Read {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    run(&mut job, code, format(t, look, Style::default(), false));
    paint_code(t, &mut job, code, language, 0, 0);
    if code.is_empty() {
        job.append("", 0.0, format(t, look, Style::default(), false));
    }
    Read { galley: ui.painter().layout_job(job), links: vec![] }
}

/// A line laid out with the caret in it.
pub struct Written {
    pub galley: Arc<Galley>,
    /// The character each atom starts at, and the end.
    starts: Vec<usize>,
}

/// Each atom's style, and whether it is a marker: what reads is what is
/// written without its markers, so the two are walked together.
fn styles(line: &Line) -> Vec<(Style, bool)> {
    let read: Vec<(Option<char>, Style)> = pieces(&line.raw())
        .into_iter()
        .flat_map(|p| if p.link.is_some() { vec![(None, p.style)] } else { p.text.chars().map(|c| (Some(c), p.style)).collect() })
        .collect();
    let mut next = read.iter().peekable();
    line.atoms()
        .iter()
        .map(|a| {
            let hit = match (a, next.peek()) {
                (Atom::Char(c), Some((Some(r), s))) if c == r => Some(*s),
                (Atom::Pill { .. }, Some((None, s))) => Some(*s),
                _ => None,
            };
            if hit.is_some() {
                next.next();
            }
            hit.map_or((Style::default(), true), |s| (s, false))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn write(ui: &Ui, t: &Theme, line: &Line, preedit: &str, look: Look, width: f32, plain: bool, language: Option<&str>) -> Written {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut starts = vec![];
    let mut at = 0;
    let styles = if plain { vec![(Style::default(), false); line.len()] } else { styles(line) };
    let composing = |job: &mut LayoutJob| {
        let style = Style { underline: true, ..Style::default() };
        run(job, preedit, format(t, look, style, false))
    };
    for (i, atom) in line.atoms().iter().enumerate() {
        if i == line.caret {
            at += composing(&mut job);
        }
        starts.push(at);
        let (style, marker) = styles[i];
        let mut f = format(t, look, style, matches!(atom, Atom::Pill { .. }));
        at += match atom {
            Atom::Char(c) => {
                // A bare address is one link to the reader and characters here.
                if marker && !c.is_alphanumeric() {
                    f.color = t.ghost;
                }
                run(&mut job, c.encode_utf8(&mut [0; 4]), f)
            }
            Atom::Pill { label, .. } => run(&mut job, if label.is_empty() { "…" } else { label }, f),
        };
    }
    if line.caret == line.len() {
        at += composing(&mut job);
    }
    starts.push(at);
    if let Some(l) = language.filter(|_| at > 0) {
        let composed = preedit.chars().count();
        paint_code(t, &mut job, &line.raw(), l, starts[line.caret], composed);
    }
    if at == 0 {
        job.append("", 0.0, format(t, look, Style::default(), false));
    }
    Written { galley: ui.painter().layout_job(job), starts }
}

impl Written {
    pub fn caret(&self, atom: usize) -> Rect {
        let r = self.galley.pos_from_cursor(CCursor::new(self.starts[atom.min(self.starts.len() - 1)]));
        Rect::from_min_max(r.min, pos2(r.min.x, r.max.y))
    }

    /// The place between two atoms nearest a point: beside a link, never in it.
    pub fn atom_at(&self, at: Vec2) -> usize {
        let c: usize = self.galley.cursor_from_pos(at).index.into();
        let i = self.starts.partition_point(|s| *s <= c).saturating_sub(1);
        let (from, to) = (self.starts[i], self.starts.get(i + 1).copied().unwrap_or(self.starts[i]));
        if c - from > (to - from) / 2 { i + 1 } else { i }
    }

    /// The caret one line up or down, `None` past the first or the last.
    pub fn vertical(&self, atom: usize, down: bool, x: f32) -> Option<usize> {
        let r = self.caret(atom);
        let y = if down { r.bottom() + 2.0 } else { r.top() - 2.0 };
        (y > 0.0 && y < self.galley.size().y).then(|| self.atom_at(vec2(x, y)))
    }

    /// The start or the end of the line on screen the caret is in.
    pub fn row_edge(&self, atom: usize, end: bool) -> usize {
        let y = self.caret(atom).center().y;
        self.atom_at(vec2(if end { f32::MAX } else { 0.0 }, y))
    }

    pub fn bands(&self, range: Range<usize>) -> Vec<Rect> {
        if range.is_empty() {
            return vec![];
        }
        let (a, b) = (self.caret(range.start), self.caret(range.end));
        let mut out = vec![];
        for row in &self.galley.rows {
            let r = row.rect();
            if r.bottom() <= a.top() + 1.0 || r.top() >= b.bottom() - 1.0 {
                continue;
            }
            let first = (r.center().y - a.center().y).abs() < r.height() / 2.0;
            let last = (r.center().y - b.center().y).abs() < r.height() / 2.0;
            let (x0, x1) = (if first { a.left() } else { r.left() }, if last { b.left() } else { r.right().max(r.left() + 4.0) });
            out.push(Rect::from_min_max(pos2(x0, r.top()), pos2(x1, r.bottom())));
        }
        out
    }
}
