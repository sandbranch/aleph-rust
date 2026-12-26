//! A line laid out: as it reads, or as it is while the caret is in it.

use crate::emoji::{self, Marks};
use crate::theme::{BODY, LEADING, Theme, italic, semibold, title};
use aleph_core::inline::{Piece, Style, Target, pieces};
use aleph_core::line::{Atom, Line};
use eframe::egui::text::{CCursor, LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Galley, Pos2, Rect, Stroke, Ui, Vec2, pos2};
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
    pub fn font(&self) -> FontId {
        if self.serif { title(self.size) } else { FontId::proportional(self.size) }
    }
    pub fn body(t: &Theme) -> Self {
        Self { size: BODY, leading: LEADING, color: t.ink, mono: false, serif: false, strike: false }
    }
    pub fn small(t: &Theme) -> Self {
        Self { size: 12.0, leading: 18.0, color: t.muted, mono: false, serif: false, strike: false }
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
        // Code in a line stands on the line's foot: its font sits higher in its box.
        line_height: Some(if style.code && !look.mono { look.leading - 2.0 } else { look.leading }),
        valign: if style.code && !look.mono { Align::BOTTOM } else { Align::Center },
        extra_letter_spacing: if look.mono || style.code || look.serif { 0.0 } else { -0.004 * look.size },
        // Two faces are shipped upright and slanted; bold slanted is drawn from the bold.
        italics: style.italic && style.bold,
        underline: line(style.underline || link, if link { t.accent.gamma_multiply(0.35) } else { color }),
        strikethrough: line(style.strike || look.strike, color),
        background: if style.highlight { t.highlight } else { Color32::TRANSPARENT },
        ..Default::default()
    }
}

/// The room beside code in a line, inside its ground.
const CODE_PAD: f32 = 3.0;

/// Adds a piece of a line, `code` when it is some: with room before it where it starts or ends.
fn piece(job: &mut LayoutJob, text: &str, f: TextFormat, code: bool, grounds: &mut Vec<Range<usize>>, at: usize) -> usize {
    let first = job.sections.len();
    let n = run(job, text, f);
    let after = grounds.last().is_some_and(|g| g.end == at);
    if n > 0 && code != after && (code || at > 0) {
        job.sections[first..].iter_mut().take(1).for_each(|s| s.leading_space = CODE_PAD);
    }
    match grounds.last_mut().filter(|_| code && after) {
        Some(g) => g.end = at + n,
        None if code => grounds.push(at..at + n),
        None => {}
    }
    n
}

/// The round ground under each run of code in a line.
fn paint_grounds(p: &egui::Painter, galley: &Galley, at: Pos2, size: f32, grounds: &[Range<usize>], fill: Color32) {
    for g in grounds {
        let mut from = 0;
        for row in &galley.rows {
            let (n, all) = (row.char_count_excluding_newline().0, row.char_count_including_newline().0);
            let (a, b) = (g.start.max(from), g.end.min(from + n));
            if a < b {
                let x = |c: usize| at.x + row.pos.x + row.x_offset(egui::text::CharIndex(c - from));
                // The place after the last letter has the next piece's room in it.
                let end = row.glyphs.get(b - from - 1).map_or(x(b), |g| at.x + row.pos.x + g.pos.x + g.advance_width);
                let middle = at.y + row.rect().center().y;
                let r = Rect::from_min_max(pos2(x(a).min(end) - CODE_PAD, middle - size * 0.6), pos2(end + CODE_PAD, middle + size * 0.6));
                p.rect_filled(r, 4.0, fill);
            }
            from += all;
        }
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
    marks: Marks,
    size: f32,
    links: Vec<(Range<usize>, Target)>,
    grounds: Vec<Range<usize>>,
    ground: Color32,
}

/// What a link to a node shows: its name when the link has none of its own, and its icon.
pub type Names<'a> = &'a dyn Fn(&Target) -> (Option<String>, Option<String>);

/// For a text whose links say all there is.
pub const NO_NAMES: Names<'static> = &|_| (None, None);

impl Read {
    pub fn paint(&self, ui: &Ui, at: Pos2, color: Color32) {
        paint_grounds(ui.painter(), &self.galley, at, self.size, &self.grounds, self.ground);
        ui.painter().galley(at, self.galley.clone(), color);
        emoji::paint(ui.painter(), &self.galley, at, self.size, &self.marks);
    }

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
pub fn read(ui: &Ui, t: &Theme, raw: &str, look: Look, width: f32, names: Names) -> Read {
    let list = if look.mono { vec![Piece { text: raw.to_string(), style: Style::default(), link: None }] } else { pieces(raw) };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let (mut links, mut grounds, mut at) = (vec![], vec![], 0);
    for p in list {
        // A link with no label, as Emacs lets one be typed, reads as its node.
        let text = match &p.link {
            Some(target) => {
                let (name, icon) = names(target);
                let text = if p.text.is_empty() { name.unwrap_or_else(|| "…".into()) } else { p.text };
                icon.map_or(text.clone(), |i| format!("{i}\u{a0}{text}"))
            }
            _ => p.text,
        };
        let n = text.chars().count();
        piece(&mut job, &text, format(t, look, p.style, p.link.is_some()), p.style.code, &mut grounds, at);
        if let Some(target) = p.link {
            links.push((at..at + n, target));
        }
        at += n;
    }
    if at == 0 {
        job.append("", 0.0, format(t, look, Style::default(), false));
    }
    let marks = emoji::hide(&mut job);
    Read { galley: ui.painter().layout_job(job), marks, size: look.size, links, grounds, ground: t.ink.gamma_multiply(0.07) }
}

/// The colors of a code block's characters, one each.
fn code_colors(t: &Theme, code: &str, language: &str) -> Vec<Color32> {
    use crate::code::{Token, tokens};
    let pick = |light: u32, dark: u32| {
        let hex = if t.dark { dark } else { light };
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    };
    // Aleph's `--code-*`.
    let of = |k: Token| match k {
        Token::Plain => t.ink,
        Token::Word => pick(0xcf222e, 0xff7b72),
        Token::Text => pick(0x0a3069, 0xa5d6ff),
        Token::Number => pick(0x0550ae, 0x79c0ff),
        Token::Name => pick(0x7340d0, 0xd2a8ff),
        Token::Known => pick(0x953800, 0xffa657),
        Token::Given => pick(0x116329, 0x7ee787),
        Token::Comment => pick(0x636c76, 0x8b949e),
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
    let marks = emoji::hide(&mut job);
    Read { galley: ui.painter().layout_job(job), marks, size: look.size, links: vec![], grounds: vec![], ground: Color32::TRANSPARENT }
}

/// A line laid out with the caret in it.
pub struct Written {
    pub galley: Arc<Galley>,
    marks: Marks,
    size: f32,
    /// The character each atom starts at, and the end.
    starts: Vec<usize>,
    grounds: Vec<Range<usize>>,
    ground: Color32,
}

#[allow(clippy::too_many_arguments)]
pub fn write(ui: &Ui, t: &Theme, line: &Line, preedit: &str, look: Look, width: f32, language: Option<&str>, names: Names) -> Written {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut starts = vec![];
    let mut grounds = vec![];
    let mut at = 0;
    let addresses = line.addresses();
    let composing = |job: &mut LayoutJob| {
        let style = Style { underline: true, ..Style::default() };
        run(job, preedit, format(t, look, style, false))
    };
    for (i, atom) in line.atoms().iter().enumerate() {
        if i == line.caret {
            at += composing(&mut job);
        }
        starts.push(at);
        let f = format(t, look, atom.style(), atom.is_pill() || addresses.iter().any(|a| a.contains(&i)));
        at += match atom {
            Atom::Char(c, style) => piece(&mut job, c.encode_utf8(&mut [0; 4]), f, style.code && !look.mono, &mut grounds, at),
            Atom::Pill { label, target, .. } => {
                let icon = names(target).1;
                let label = if label.is_empty() { "…" } else { label };
                run(&mut job, &icon.map_or(label.to_string(), |i| format!("{i}\u{a0}{label}")), f)
            }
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
    let marks = emoji::hide(&mut job);
    Written { galley: ui.painter().layout_job(job), marks, size: look.size, starts, grounds, ground: t.ink.gamma_multiply(0.07) }
}

impl Written {
    pub fn paint(&self, ui: &Ui, at: Pos2, color: Color32) {
        paint_grounds(ui.painter(), &self.galley, at, self.size, &self.grounds, self.ground);
        ui.painter().galley(at, self.galley.clone(), color);
        emoji::paint(ui.painter(), &self.galley, at, self.size, &self.marks);
    }

    /// The atom under a point.
    pub fn over(&self, at: Vec2) -> Option<usize> {
        let c: usize = self.galley.cursor_from_pos(at).index.into();
        self.starts.windows(2).position(|w| (w[0]..w[1]).contains(&c))
    }

    /// The row on screen a character's place is in, and how far along it. A
    /// place where a row wrapped is the start of the next one, or with
    /// `upstream` the end of the one before.
    fn spot(&self, c: usize, upstream: bool) -> (usize, usize) {
        let mut left = c;
        for (i, row) in self.galley.rows.iter().enumerate() {
            let n = row.char_count_including_newline().0;
            let last = i + 1 == self.galley.rows.len();
            if left < n || last || (left == n && upstream && !row.ends_with_newline) {
                return (i, left.min(row.char_count_excluding_newline().0));
            }
            left -= n;
        }
        (0, 0)
    }

    fn row_start(&self, row: usize) -> usize {
        self.galley.rows[..row].iter().map(|r| r.char_count_including_newline().0).sum()
    }

    pub fn caret(&self, atom: usize, upstream: bool) -> Rect {
        let (row, column) = self.spot(self.starts[atom.min(self.starts.len() - 1)], upstream);
        let Some(row) = self.galley.rows.get(row) else { return Rect::ZERO };
        let x = row.pos.x + row.x_offset(egui::text::CharIndex(column));
        Rect::from_min_max(pos2(x, row.rect().top()), pos2(x, row.rect().bottom()))
    }

    /// The place on a row on screen nearest `x`: beside a link, never in it.
    /// The end of a row that wrapped at a space is before that space.
    fn on_row(&self, row: usize, x: f32) -> (usize, bool) {
        let r = &self.galley.rows[row];
        let column = r.char_at(x - r.pos.x).0;
        let c = self.row_start(row) + column;
        let i = self.starts.partition_point(|s| *s <= c).saturating_sub(1);
        let (from, to) = (self.starts[i], self.starts.get(i + 1).copied().unwrap_or(self.starts[i]));
        let atom = if c - from > (to - from) / 2 { i + 1 } else { i };
        let wrapped = column > 0 && column == r.char_count_excluding_newline().0 && !r.ends_with_newline && row + 1 < self.galley.rows.len();
        if !wrapped {
            return (atom, false);
        }
        if r.glyphs.last().is_some_and(|g| g.chr.is_whitespace()) { (atom.saturating_sub(1), false) } else { (atom, true) }
    }

    /// The place between two atoms nearest a point, and whether it is the end
    /// of a row there.
    pub fn atom_at(&self, at: Vec2) -> (usize, bool) {
        let rows = &self.galley.rows;
        let row = rows.iter().position(|r| at.y < r.rect().bottom()).unwrap_or(rows.len().saturating_sub(1));
        if rows.is_empty() { (0, false) } else { self.on_row(row, at.x) }
    }

    /// The caret one line up or down, `None` past the first or the last.
    pub fn vertical(&self, atom: usize, upstream: bool, down: bool, x: f32) -> Option<(usize, bool)> {
        let (row, _) = self.spot(self.starts[atom.min(self.starts.len() - 1)], upstream);
        let to = if down { row + 1 } else { row.checked_sub(1)? };
        (to < self.galley.rows.len()).then(|| self.on_row(to, x))
    }

    /// The start or the end of the line on screen the caret is in.
    pub fn row_edge(&self, atom: usize, upstream: bool, end: bool) -> (usize, bool) {
        let (row, _) = self.spot(self.starts[atom.min(self.starts.len() - 1)], upstream);
        self.on_row(row, if end { f32::MAX } else { f32::MIN })
    }

    pub fn bands(&self, range: Range<usize>) -> Vec<Rect> {
        let (from, to) = (self.starts[range.start.min(self.starts.len() - 1)], self.starts[range.end.min(self.starts.len() - 1)]);
        let mut out = vec![];
        let mut at = 0;
        for row in &self.galley.rows {
            let (n, all) = (row.char_count_excluding_newline().0, row.char_count_including_newline().0);
            let (a, b) = (from.max(at), to.min(at + all));
            if a < b {
                let x = |c: usize| row.pos.x + row.x_offset(egui::text::CharIndex((c - at).min(n)));
                let past = if b > at + n { 4.0 } else { 0.0 };
                out.push(Rect::from_min_max(pos2(x(a), row.rect().top()), pos2(x(b) + past, row.rect().bottom())));
            }
            at += all;
        }
        out
    }
}
