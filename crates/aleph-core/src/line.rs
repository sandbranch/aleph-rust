//! One line being edited.
//!
//! The text is a list of atoms, and a link is one of them. The caret stands
//! between atoms, so it can't enter a link, land half way into one, or be
//! drawn on the wrong side of one: there is no such position to be in. A
//! character carries its own style, so no marker is ever on screen or in the
//! caret's way.

use crate::inline::{self, Style, Target, Unit, link_at};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Atom {
    Char(char, Style),
    Pill { raw: String, label: String, target: Target, style: Style },
}

impl Atom {
    pub fn style(&self) -> Style {
        match self {
            Atom::Char(_, s) => *s,
            Atom::Pill { style, .. } => *style,
        }
    }

    fn style_mut(&mut self) -> &mut Style {
        match self {
            Atom::Char(_, s) => s,
            Atom::Pill { style, .. } => style,
        }
    }

    pub fn is(&self, c: char) -> bool {
        matches!(self, Atom::Char(a, _) if *a == c)
    }

    pub fn is_pill(&self) -> bool {
        matches!(self, Atom::Pill { .. })
    }

    fn is_space(&self) -> bool {
        matches!(self, Atom::Char(c, _) if c.is_whitespace())
    }
}

/// What a line's text is read for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A row's text: links, emphasis and code.
    #[default]
    Rich,
    /// A note or a formula: links, and every other character as it is.
    Plain,
    /// Program code: characters alone.
    Code,
}

/// What Backspace or Delete did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleted {
    /// Nothing stands on that side.
    Nothing,
    /// A link is chosen, and goes with the next press.
    Chosen,
    Gone,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    atoms: Vec<Atom>,
    /// The caret, as a count of atoms before it.
    pub caret: usize,
    /// The selection's other end; the caret's own place when nothing is selected.
    pub anchor: usize,
    kind: Kind,
    /// The style of what is typed next, when it isn't that of the text around.
    pen: Option<Style>,
    /// The caret stands after a space that closing some code put there.
    spaced: bool,
}

impl Line {
    pub fn new(raw: &str) -> Self {
        Self::of(raw, Kind::Rich)
    }

    pub fn of(raw: &str, kind: Kind) -> Self {
        let atoms = match kind {
            Kind::Rich => rich(raw),
            Kind::Plain => plain(raw),
            Kind::Code => raw.chars().map(|c| Atom::Char(c, Style::default())).collect(),
        };
        Self { atoms, kind, ..Self::default() }
    }

    /// Two rows' texts as one, the marks where they meet still what they were.
    pub fn joined(a: &str, b: &str) -> String {
        let mut line = Self::new(a);
        line.atoms.extend(rich(b));
        line.raw()
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn atoms(&self) -> &[Atom] {
        &self.atoms
    }

    pub fn len(&self) -> usize {
        self.atoms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    pub fn raw(&self) -> String {
        self.raw_of(&self.atoms)
    }

    fn raw_of(&self, atoms: &[Atom]) -> String {
        if self.kind == Kind::Rich {
            let unit = |a: &Atom| match a {
                Atom::Char(c, s) => Unit::Char(*c, *s),
                Atom::Pill { raw, style, .. } => Unit::Link(raw.clone(), *style),
            };
            return inline::write(&atoms.iter().map(unit).collect::<Vec<_>>());
        }
        let mut out = String::new();
        for a in atoms {
            match a {
                Atom::Char(c, _) => out.push(*c),
                Atom::Pill { raw, .. } => out.push_str(raw),
            }
        }
        out
    }

    pub fn place(&mut self, at: usize, extend: bool) {
        self.caret = at.min(self.len());
        self.pen = None;
        self.spaced = false;
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn select_all(&mut self) {
        self.place(0, false);
        self.place(self.len(), true);
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected_raw(&self) -> String {
        self.raw_of(&self.atoms[self.selection()])
    }

    /// The selected text as it reads.
    pub fn selected_text(&self) -> String {
        self.text_of(self.selection())
    }

    fn text_of(&self, range: std::ops::Range<usize>) -> String {
        let mut out = String::new();
        for a in &self.atoms[range] {
            match a {
                Atom::Char(c, _) => out.push(*c),
                Atom::Pill { label, .. } => out.push_str(label),
            }
        }
        out
    }

    /// The line cut at the caret, a selection dropped first. The second half
    /// loses the spaces it would start with, as a heading does in its file.
    pub fn split(mut self) -> (String, String) {
        self.delete_selection();
        let (left, right) = self.atoms.split_at(self.caret);
        let spaces = right.iter().take_while(|a| a.is_space()).count();
        (self.raw_of(left), self.raw_of(&right[spaces..]))
    }

    // --- the caret -------------------------------------------------------------------

    /// The places the caret can stop at: between a user's characters, so an
    /// emoji or a letter with its accent is one step, and around a link.
    fn stops(&self) -> Vec<usize> {
        let mut stops = vec![0];
        let mut run = String::new();
        let mut at = 0;
        let flush = |run: &mut String, at: &mut usize, stops: &mut Vec<usize>| {
            for g in run.graphemes(true) {
                *at += g.chars().count();
                stops.push(*at);
            }
            run.clear();
        };
        for atom in &self.atoms {
            match atom {
                Atom::Char(c, _) => run.push(*c),
                Atom::Pill { .. } => {
                    flush(&mut run, &mut at, &mut stops);
                    at += 1;
                    stops.push(at);
                }
            }
        }
        flush(&mut run, &mut at, &mut stops);
        stops
    }

    fn step(&self, from: usize, forward: bool, by_word: bool) -> usize {
        if by_word {
            let word = |i: usize| matches!(&self.atoms[i], Atom::Char(c, _) if c.is_alphanumeric() || *c == '_');
            let pill = |i: usize| self.atoms[i].is_pill();
            let mut i = from;
            if forward {
                while i < self.len() && !word(i) && !pill(i) {
                    i += 1;
                }
                if i < self.len() && pill(i) {
                    return i + 1;
                }
                while i < self.len() && word(i) {
                    i += 1;
                }
            } else {
                while i > 0 && !word(i - 1) && !pill(i - 1) {
                    i -= 1;
                }
                if i > 0 && pill(i - 1) {
                    return i - 1;
                }
                while i > 0 && word(i - 1) {
                    i -= 1;
                }
            }
            return i;
        }
        let stops = self.stops();
        if forward {
            stops.into_iter().find(|s| *s > from).unwrap_or(self.len())
        } else {
            stops.into_iter().rev().find(|s| *s < from).unwrap_or(0)
        }
    }

    fn before(&self) -> Option<&Atom> {
        self.atoms.get(self.caret.checked_sub(1)?)
    }

    /// The code the caret touches from outside, or is just inside the edge of,
    /// on the side of a step.
    fn edge(&self, forward: bool) -> Option<Style> {
        let code = |a: Option<&Atom>| a.map(Atom::style).filter(|s| s.code);
        let (back, ahead) = (code(self.before()), code(self.atoms.get(self.caret)));
        match (back, ahead) {
            // Into the code ahead, or out past the end of the one behind.
            (None, Some(s)) => Some(if forward { s } else { s.without_code() }),
            (Some(s), None) => Some(if forward { s.without_code() } else { s }),
            _ => None,
        }
        .filter(|s| s.code != self.typing().code)
    }

    /// One step, or a word. At the edge of some code the first step only goes
    /// in or out of it: the place is the same, and what is typed there isn't.
    pub fn move_by(&mut self, forward: bool, by_word: bool, extend: bool) {
        if !extend && self.caret != self.anchor && !by_word {
            let s = self.selection();
            return self.place(if forward { s.end } else { s.start }, false);
        }
        if !extend && !by_word && let Some(pen) = self.edge(forward) {
            self.place(self.caret, false);
            self.pen = Some(pen);
            return;
        }
        let from = self.caret;
        self.place(self.step(from, forward, by_word), extend);
        // Come to the edge of some code from within it, the caret is still in it.
        let left = self.atoms.get(if forward { self.caret.wrapping_sub(1) } else { self.caret }).map(Atom::style);
        if !extend && !by_word && self.caret != from && left.is_some_and(|s| s.code) && self.typing() != left.unwrap_or_default() {
            self.pen = left;
        }
    }

    /// The style of what is typed at the caret.
    pub fn typing(&self) -> Style {
        if self.kind != Kind::Rich {
            return Style::default();
        }
        if let Some(pen) = self.pen {
            return pen;
        }
        let (back, ahead) = (self.before().map(Atom::style), self.atoms.get(self.caret).map(Atom::style));
        match (back, ahead) {
            (Some(b), Some(a)) if b.code && a.code => b,
            (Some(s), _) | (None, Some(s)) => s.without_code(),
            (None, None) => Style::default(),
        }
    }

    // --- changes ---------------------------------------------------------------------

    pub fn delete_selection(&mut self) -> bool {
        let s = self.selection();
        self.atoms.drain(s.clone());
        self.place(s.start, false);
        !s.is_empty()
    }

    /// Backspace or Delete: a selection, or one step. A link is chosen first,
    /// so nobody loses one to a key pressed once too often.
    pub fn delete(&mut self, forward: bool, by_word: bool) -> Deleted {
        if self.delete_selection() {
            return Deleted::Gone;
        }
        let to = self.step(self.caret, forward, by_word);
        if to == self.caret {
            return Deleted::Nothing;
        }
        let one = &self.atoms[self.caret.min(to)];
        if !by_word && one.is_pill() {
            self.place(to, true);
            return Deleted::Chosen;
        }
        let was = one.style();
        self.anchor = to;
        self.delete_selection();
        // Still in the code, when some of it is left on this side.
        let beside = if forward { self.atoms.get(self.caret) } else { self.before() };
        if was.code && beside.is_some_and(|a| a.style().code) {
            self.pen = Some(was);
        }
        Deleted::Gone
    }

    /// Deletes from the caret to another place.
    pub fn delete_to(&mut self, at: usize) -> bool {
        if self.selection().is_empty() {
            self.anchor = at.min(self.len());
        }
        self.delete_selection()
    }

    /// Puts in text as written in a file: links, and markup with its style.
    pub fn insert(&mut self, raw: &str) {
        let style = self.typing().without_code();
        self.delete_selection();
        let mut new = match self.kind {
            Kind::Rich => rich(raw),
            Kind::Plain => plain(raw),
            Kind::Code => raw.chars().map(|c| Atom::Char(c, Style::default())).collect(),
        };
        for a in new.iter_mut().filter(|a| a.style() == Style::default()) {
            *a.style_mut() = style;
        }
        self.put(new);
    }

    fn put(&mut self, new: Vec<Atom>) {
        let n = new.len();
        self.atoms.splice(self.caret..self.caret, new);
        self.place(self.caret + n, false);
    }

    /// Text from elsewhere: backticks in it make code, and Org's marks stay text.
    pub fn paste(&mut self, text: &str) {
        let style = self.style_for_new();
        self.delete_selection();
        let new = if self.kind == Kind::Rich {
            let char = |u| if let Unit::Char(c, s) = u { Atom::Char(c, s) } else { Atom::Char(' ', style) };
            inline::text_units(text, style).into_iter().map(char).collect()
        } else {
            text.chars().map(|c| Atom::Char(c, style)).collect()
        };
        self.put(new);
    }

    /// What replaces a selection looks as its first character did.
    fn style_for_new(&self) -> Style {
        let s = self.selection();
        if s.is_empty() || self.kind != Kind::Rich { self.typing() } else { self.atoms[s.start].style() }
    }

    /// Types: a marker that closes some emphasis or some code makes it.
    pub fn type_text(&mut self, text: &str) {
        if text == " " && self.spaced {
            // The space put after the code is the one typed now.
            self.spaced = false;
            return;
        }
        let style = self.style_for_new();
        self.delete_selection();
        let new: Vec<Atom> = text.chars().filter(|c| *c != inline::ZWSP || self.kind != Kind::Rich).map(|c| Atom::Char(c, style)).collect();
        let one = new.len() == 1;
        self.put(new);
        if self.kind != Kind::Rich || style.code {
            if style.code && self.typing() != style {
                self.pen = Some(style);
            }
            return;
        }
        if !(one && self.close_emphasis()) {
            self.close_code(one && text == "`");
        }
    }

    /// The characters around the caret with the style of the one before it.
    fn run(&self) -> Option<(std::ops::Range<usize>, String, Style)> {
        let style = self.before()?.style();
        let same = |a: &Atom| matches!(a, Atom::Char(_, s) if *s == style);
        let from = self.caret - self.atoms[..self.caret].iter().rev().take_while(|a| same(a)).count();
        let to = self.caret + self.atoms[self.caret..].iter().take_while(|a| same(a)).count();
        (from < self.caret).then(|| (from..to, self.text_of(from..to), style))
    }

    fn close_emphasis(&mut self) -> bool {
        let Some((run, text, style)) = self.run() else { return false };
        let before: String = text.chars().take(self.caret - run.start).collect();
        let Some((at, mark, on)) = inline::closed_at(&text, before.len()) else { return false };
        let open = run.start + text[..at].chars().count();
        let n = mark.len();
        let caret = self.caret;
        for a in &mut self.atoms[open + n..caret - n] {
            let s = a.style_mut();
            *s = Style { bold: s.bold | on.bold, italic: s.italic | on.italic, underline: s.underline | on.underline, strike: s.strike | on.strike, highlight: s.highlight | on.highlight, ..*s };
        }
        self.atoms.drain(caret - n..caret);
        self.atoms.drain(open..open + n);
        self.place(caret - 2 * n, false);
        self.pen = Some(style);
        true
    }

    fn close_code(&mut self, tick: bool) {
        let Some((run, text, style)) = self.run() else { return };
        let ticks = inline::ticks(&text);
        let at = |byte: usize| run.start + text[..byte].chars().count();
        let caret = self.caret;
        let mut to = caret;
        for (a, b) in ticks.iter().rev().map(|t| (at(t.0), at(t.1))) {
            for atom in &mut self.atoms[a + 1..b - 1] {
                atom.style_mut().code = true;
            }
            self.atoms.remove(b - 1);
            self.atoms.remove(a);
            to -= usize::from(caret >= b) + usize::from(caret > a);
            if tick && b == caret && !self.atoms.get(b - 2).is_some_and(Atom::is_space) {
                // The next word doesn't touch the code.
                self.atoms.insert(b - 2, Atom::Char(' ', style));
                self.place(b - 1, false);
                self.spaced = true;
                return;
            }
        }
        if !ticks.is_empty() {
            self.place(to, false);
            self.pen = Some(style);
        }
    }

    // --- styles ----------------------------------------------------------------------

    /// The selection without its edge spaces.
    fn picked(&self) -> std::ops::Range<usize> {
        let s = self.selection();
        let lead = self.atoms[s.clone()].iter().take_while(|a| a.is_space()).count();
        let from = s.start + lead;
        let tail = self.atoms[from..s.end].iter().rev().take_while(|a| a.is_space()).count();
        from..s.end - tail
    }

    /// Puts a style on the selection, or takes it off when all of it has it.
    /// With nothing selected it is for what is typed next. `false` when there
    /// is nothing to style.
    pub fn toggle(&mut self, of: impl Fn(&mut Style) -> &mut bool) -> bool {
        if self.kind != Kind::Rich {
            return false;
        }
        if self.selection().is_empty() {
            let mut pen = self.typing();
            if pen.code {
                return false;
            }
            *of(&mut pen) ^= true;
            self.pen = Some(pen);
            return true;
        }
        let mut lit = Style::default();
        *of(&mut lit) = true;
        let picked = self.picked();
        // A link in a highlight stands outside it in the file.
        let judged: Vec<Style> = self.atoms[picked.clone()].iter().filter(|a| !(lit.highlight && a.is_pill())).map(Atom::style).collect();
        if judged.is_empty() {
            return false;
        }
        let on = !judged.into_iter().all(|mut s| *of(&mut s));
        for a in &mut self.atoms[picked] {
            *of(a.style_mut()) = on;
        }
        true
    }

    /// Makes the selection code, or text again. With nothing selected, the
    /// code the caret is in becomes text.
    pub fn toggle_code(&mut self) -> bool {
        if self.kind != Kind::Rich {
            return false;
        }
        let picked = if self.selection().is_empty() {
            if !self.typing().code {
                return false;
            }
            let code = |a: &&Atom| a.style().code;
            self.caret - self.atoms[..self.caret].iter().rev().take_while(code).count()..self.caret + self.atoms[self.caret..].iter().take_while(code).count()
        } else {
            self.picked()
        };
        let on = &mut self.atoms[picked];
        if on.is_empty() || on.iter().any(Atom::is_pill) {
            return false;
        }
        let make = !on.iter().all(|a| a.style().code);
        for a in on {
            *a.style_mut() = Style { code: make, verbatim: false, ..a.style() };
        }
        self.pen = None;
        true
    }

    /// Takes every style and code off the selection.
    pub fn clear_styles(&mut self) -> bool {
        let s = self.selection();
        let any = self.atoms[s.clone()].iter().any(|a| a.style() != Style::default());
        self.atoms[s].iter_mut().for_each(|a| *a.style_mut() = Style::default());
        any
    }

    /// The styles all of the selection has, or those typing takes.
    pub fn styles(&self) -> Style {
        let picked = self.picked();
        let all = Style { bold: true, italic: true, underline: true, strike: true, highlight: true, code: true, verbatim: true };
        if picked.is_empty() { self.typing() } else { self.atoms[picked].iter().fold(all, |s, a| s.and(a.style())) }
    }

    /// Links the selected text to an address, or to a node (`id:…`); `false` when it holds a link
    /// to something else, or code, or nothing but spaces.
    pub fn link_to(&mut self, address: &str) -> bool {
        let picked = self.picked();
        let refused = |a: &Atom| a.style().code || matches!(a, Atom::Pill { target, .. } if !matches!(target, Target::Web(_)));
        if self.kind == Kind::Code || picked.is_empty() || self.atoms[picked.clone()].iter().any(refused) {
            return false;
        }
        let label = self.text_of(picked.clone());
        let style = self.styles();
        self.place(picked.start, false);
        self.place(picked.end, true);
        let raw = format!("[[{address}][{}]]", inline::escape_label(&label));
        let target = address.strip_prefix("id:").map_or_else(|| Target::Web(address.to_string()), |id| Target::Node(id.to_string()));
        let pill = Atom::Pill { raw, label, target, style };
        self.atoms.splice(picked.clone(), [pill]);
        self.place(picked.start, false);
        self.place(picked.start + 1, true);
        true
    }

    /// Gives the link at `at` another label or another address, whichever is said.
    pub fn relink(&mut self, at: usize, label: Option<&str>, address: Option<&str>) {
        let Some(Atom::Pill { raw, label: had, target, .. }) = self.atoms.get_mut(at) else { return };
        let was = raw.trim_start_matches('[').split(']').next().unwrap_or("").to_string();
        let to = address.map_or(was, |a| a.trim().replace(['[', ']'], ""));
        *had = label.unwrap_or(had).to_string();
        *raw = format!("[[{to}][{}]]", inline::escape_label(had));
        if address.is_some() {
            *target = Target::Web(to);
        }
    }

    // --- what is typed for a list ----------------------------------------------------

    /// What is typed after the last `trigger` before the caret, when a word
    /// starts with it: where the trigger stands, and the text after it.
    pub fn trigger(&self, trigger: char) -> Option<(usize, String)> {
        let at = self.last(trigger, |i| self.starts_word(i))?;
        let typed = self.typed_from(at + 1)?;
        (!typed.starts_with(char::is_whitespace) && typed.chars().count() < 60).then_some((at, typed))
    }

    /// As [`Line::trigger`] for `#`, which may stand inside a word (`C#`) but
    /// not in an address or a path, nor before a digit. Last, whether it
    /// starts a word: only then is a tag surely meant.
    pub fn hash(&self) -> Option<(usize, String, bool)> {
        let opens = |i: usize| {
            if self.starts_word(i) {
                return true;
            }
            let word = self.atoms[..i].iter().rev().take_while(|a| !a.is_space() && !a.is_pill());
            !word.clone().any(|a| a.is('/') || a.is(':')) && !matches!(self.atoms.get(i + 1), Some(Atom::Char(c, _)) if c.is_ascii_digit())
        };
        let at = self.last('#', opens)?;
        let typed = self.typed_from(at + 1)?;
        (!typed.contains(char::is_whitespace)).then(|| (at, typed, self.starts_word(at)))
    }

    fn last(&self, trigger: char, opens: impl Fn(usize) -> bool) -> Option<usize> {
        (0..self.caret).rev().find(|i| self.atoms[*i].is(trigger) && !self.atoms[*i].style().code && opens(*i))
    }

    fn starts_word(&self, i: usize) -> bool {
        i == 0 || self.atoms[i - 1].is_space() || self.atoms[i - 1].is_pill()
    }

    /// The text from an atom to the caret; none when a link is in it.
    fn typed_from(&self, from: usize) -> Option<String> {
        self.atoms[from..self.caret].iter().map(|a| if let Atom::Char(c, _) = a { Some(*c) } else { None }).collect()
    }

    /// The word being typed at the caret, for a formula's functions.
    pub fn word(&self) -> Option<(usize, String)> {
        let word = |a: &Atom| matches!(a, Atom::Char(c, _) if c.is_alphabetic());
        let from = (0..self.caret).rev().take_while(|i| word(&self.atoms[*i])).last()?;
        let after = self.atoms.get(self.caret).is_some_and(|a| word(a) || a.is('('));
        self.typed_from(from).filter(|_| !after).map(|w| (from, w))
    }

    /// Replaces from atom `from` to the caret.
    pub fn replace_back_to(&mut self, from: usize, raw: &str) {
        self.anchor = from;
        self.insert(raw);
    }

    /// The web addresses typed as they are, as stretches of atoms.
    pub fn addresses(&self) -> Vec<std::ops::Range<usize>> {
        if self.kind == Kind::Code {
            return vec![];
        }
        let mut out = vec![];
        let mut i = 0;
        while i < self.len() {
            let plain = |a: &Atom| !a.is_pill() && !a.style().code;
            let n = self.atoms[i..].iter().take_while(|a| plain(a)).count();
            let text = self.text_of(i..i + n);
            let at = |b: usize| i + text[..b].chars().count();
            out.extend(inline::addresses_in(&text).into_iter().map(|(a, b)| at(a)..at(b)));
            i += n + 1;
        }
        out
    }
}

/// A row's text as atoms, its markers gone into its characters' styles.
fn rich(raw: &str) -> Vec<Atom> {
    let mut out = vec![];
    // The links as written, in the order the reader finds them.
    let mut links = vec![];
    let mut i = 0;
    while let Some(at) = raw[i..].find("[[").map(|n| n + i) {
        match link_at(raw, at) {
            Some(l) => {
                links.push(&raw[at..l.end]);
                i = l.end;
            }
            None => i = at + 1,
        }
    }
    let mut links = links.into_iter();
    for p in inline::read(raw, false) {
        match p.link {
            Some(target) => out.push(Atom::Pill { raw: links.next().unwrap_or_default().to_string(), label: p.text, target, style: p.style }),
            None => out.extend(p.text.chars().map(|c| Atom::Char(c, p.style))),
        }
    }
    out
}

fn plain(raw: &str) -> Vec<Atom> {
    let mut out = vec![];
    let mut i = 0;
    while i < raw.len() {
        if let Some(l) = link_at(raw, i) {
            out.push(Atom::Pill { raw: raw[i..l.end].to_string(), label: l.label, target: l.target, style: Style::default() });
            i = l.end;
            continue;
        }
        let c = raw[i..].chars().next().unwrap_or(' ');
        out.push(Atom::Char(c, Style::default()));
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "Met [[id:a][Ana]] today";

    #[test]
    fn the_caret_steps_over_a_link() {
        let mut l = Line::new(RAW);
        l.place(4, false);
        l.move_by(true, false, false);
        assert_eq!(l.caret, 5);
        l.move_by(false, false, false);
        assert_eq!(l.caret, 4);
        l.insert("with ");
        assert_eq!(l.raw(), "Met with [[id:a][Ana]] today");
    }

    #[test]
    fn typing_at_either_side_of_a_link_stays_outside_it() {
        let mut l = Line::new("[[id:a][Ana]]");
        l.insert("x");
        l.place(l.len(), false);
        l.insert("y");
        assert_eq!(l.raw(), "x[[id:a][Ana]]y");
    }

    #[test]
    fn a_link_is_deleted_whole() {
        let mut l = Line::new(RAW);
        l.place(5, false);
        assert_eq!(l.delete(false, false), Deleted::Chosen);
        assert_eq!(l.raw(), RAW);
        assert_eq!(l.delete(false, false), Deleted::Gone);
        assert_eq!(l.raw(), "Met  today");
    }

    #[test]
    fn one_step_is_one_character_to_a_person() {
        let mut l = Line::new("a👩‍👩‍👧e\u{301}b");
        l.move_by(true, false, false);
        l.move_by(true, false, false);
        l.move_by(true, false, false);
        l.insert("|");
        assert_eq!(l.raw(), "a👩‍👩‍👧e\u{301}|b");
        l.delete(false, false);
        l.delete(false, false);
        assert_eq!(l.raw(), "a👩‍👩‍👧b");
    }

    #[test]
    fn triggers_need_a_word_start() {
        let at = |s: &str| {
            let mut l = Line::new(s);
            l.place(l.len(), false);
            l.trigger('@')
        };
        assert_eq!(at("call @an"), Some((5, "an".into())));
        assert_eq!(at("call @Ana Li"), Some((5, "Ana Li".into())));
        assert_eq!(at("me@home"), None);
        assert_eq!(at("at @ noon"), None);
    }

    fn typed(raw: &str, keys: &str) -> Line {
        let mut l = Line::new(raw);
        l.place(l.len(), false);
        keys.chars().for_each(|c| l.type_text(c.encode_utf8(&mut [0; 4])));
        l
    }

    #[test]
    fn a_hash_opens_in_a_word_but_not_in_an_address() {
        let at = |s: &str| typed("", s).hash();
        assert_eq!(at("see #ur"), Some((4, "ur".into(), true)));
        assert_eq!(at("C#"), Some((1, String::new(), false)));
        assert_eq!(at("issue#42"), None);
        assert_eq!(at("https://example.org/#top"), None);
        assert_eq!(at("done #a now"), None);
    }

    #[test]
    fn styles_toggle() {
        let mut l = Line::new("so good");
        l.place(3, false);
        l.place(7, true);
        assert!(l.toggle(|s| &mut s.bold));
        assert_eq!(l.raw(), "so *good*");
        assert!(l.toggle(|s| &mut s.italic));
        assert_eq!(l.raw(), "so */good/*");
        assert!(l.toggle(|s| &mut s.bold));
        assert_eq!((l.raw().as_str(), l.selected_text().as_str()), ("so /good/", "good"));
        assert!(l.clear_styles() && !l.clear_styles());
        l.place(7, false);
        assert!(l.toggle(|s| &mut s.bold));
        l.type_text("!");
        l.toggle(|s| &mut s.bold);
        l.type_text("?");
        assert_eq!(l.raw(), "so good\u{200B}*!*?");
    }

    #[test]
    fn a_closing_marker_styles_and_what_follows_is_plain() {
        assert_eq!(typed("", "see *bold*").atoms().len(), 8);
        assert_eq!(typed("", "see *bold* x").raw(), "see *bold* x");
        assert_eq!(typed("", "see ==this== x").raw(), "see ==this== x");
        assert_eq!(typed("", "2*3*4").raw(), "2*3*4");
    }

    #[test]
    fn backticks_make_code_and_one_space_after() {
        let l = typed("", "run `npm`");
        assert_eq!((l.raw().as_str(), l.caret), ("run ~npm~ ", 8));
        assert_eq!(typed("", "run `npm` now").raw(), "run ~npm~ now");
        assert_eq!(typed("", "run `npm`  now").raw(), "run ~npm~  now");
        assert_eq!(typed("", "a ~b~ c").raw(), "a ~\u{200B}b~ c", "Org's own mark stays text when typed");
    }

    #[test]
    fn the_caret_goes_in_and_out_of_code() {
        let mut l = Line::new("a ~npm~ b");
        l.place(5, false);
        assert!(!l.typing().code);
        l.move_by(false, false, false);
        assert!(l.caret == 5 && l.typing().code, "one step goes in, in place");
        l.type_text("x");
        assert_eq!(l.raw(), "a ~npmx~ b");
        l.delete(false, false);
        l.move_by(true, false, false);
        l.type_text("s");
        assert_eq!(l.raw(), "a ~npm~\u{200B}s b");
        l.place(3, false);
        let (a, b) = l.clone().split();
        assert_eq!((a.as_str(), b.as_str()), ("a ~n~", "~pm~\u{200B}s b"));
        assert!(l.toggle_code());
        assert_eq!(l.raw(), "a npms b");
    }

    #[test]
    fn text_from_elsewhere_stays_text() {
        let mut l = Line::new("");
        l.paste("use *this* and `that`");
        assert_eq!(l.raw(), "use *\u{200B}this* and ~that~");
        l.place(4, false);
        l.place(10, true);
        assert!(l.link_to("https://example.org"));
        assert_eq!(l.raw(), "use [[https://example.org][*\u{200B}this*]] and ~that~");
    }

    #[test]
    fn a_line_comes_back_as_it_was() {
        for raw in ["a *b /c/* d", RAW, "x =v= y", "sum {=[[id:a][Ana]] * 2} *b*", "at https://example.org/_a_ now", "snake_case_name"] {
            assert_eq!(Line::new(raw).raw(), raw);
        }
    }
}
