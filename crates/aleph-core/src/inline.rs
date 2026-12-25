//! A heading's text read into pieces: links, code and Org's emphasis, after
//! `packages/shared/src/org-inline.ts`.

pub const ZWSP: char = '\u{200B}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A node, by its id.
    Node(String),
    Web(String),
    File(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub highlight: bool,
    pub code: bool,
    /// Code that Emacs wrote as `=code=`.
    pub verbatim: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub style: Style,
    pub link: Option<Target>,
}

/// A link found in a text: where it ends, what it opens, and how it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub end: usize,
    pub target: Target,
    pub label: String,
}

/// The bracket link that starts at byte `at`, if one does.
pub fn link_at(s: &str, at: usize) -> Option<Link> {
    let inner = s[at..].strip_prefix("[[")?;
    let close = inner.find(']')?;
    let address = &inner[..close];
    let target = if let Some(id) = address.strip_prefix("id:").or_else(|| address.strip_prefix("ref:")) {
        Target::Node(id.to_string())
    } else if let Some(path) = address.strip_prefix("file:") {
        Target::File(path.to_string())
    } else if address.starts_with("https://") || address.starts_with("http://") {
        Target::Web(address.to_string())
    } else {
        return None;
    };
    let after = at + 2 + close;
    if s[after..].starts_with("]]") {
        let label = match &target {
            Target::Node(_) => String::new(),
            Target::Web(a) | Target::File(a) => a.clone(),
        };
        return Some(Link { end: after + 2, target, label });
    }
    let from = after + s[after..].strip_prefix("][").map(|_| 2)?;
    let (mut depth, mut i) = (1, from);
    while i < s.len() {
        let here = &s[i..];
        if here.starts_with("[[id:") || here.starts_with("[[ref:") || here.starts_with("[[file:") {
            depth += 1;
            i += 2;
        } else if here.starts_with("]]") {
            depth -= 1;
            if depth == 0 {
                return Some(Link { end: i + 2, target, label: plain(&s[from..i]) });
            }
            i += 2;
        } else {
            i += here.chars().next()?.len_utf8();
        }
    }
    None
}

/// A link to a node, its label written so that no reader takes part of it for markup.
pub fn node_link(id: &str, label: &str) -> String {
    format!("[[id:{id}][{}]]", escape_label(label))
}

pub fn escape_label(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        out.push(c);
        let next = chars.get(i + 1);
        let opens = matches!(c, '*' | '/' | '_' | '+' | '=' | '~' | '`')
            && (c == '`' || i == 0 || is_pre(chars[i - 1]))
            && next.is_some_and(|n| !n.is_whitespace())
            && chars[i + 1..].contains(&c);
        if c == ZWSP || opens || (c == '[' && next == Some(&'[')) || (c == ']' && next.is_none_or(|n| *n == ']')) {
            out.push(ZWSP);
        }
    }
    out
}

fn is_pre(c: char) -> bool {
    c.is_whitespace() || c == ZWSP || "-('\"{\u{2013}\u{2014}\u{2019}\u{201C}\u{201D}".contains(c)
}

fn is_post(c: char) -> bool {
    c.is_whitespace() || c == ZWSP || "-.,:!?;'\")}[\u{2013}\u{2014}\u{2019}\u{201C}\u{201D}".contains(c)
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == ZWSP
}

/// A web address typed as it is, from `at` to its end.
fn bare_address(s: &str, at: usize) -> Option<usize> {
    let rest = &s[at..];
    if !(rest.starts_with("https://") || rest.starts_with("http://")) {
        return None;
    }
    let end = rest.find(|c: char| c.is_whitespace() || "<>[]\"".contains(c)).unwrap_or(rest.len());
    let shown = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\'']);
    (shown.len() > "https://".len()).then_some(at + shown.len())
}

/// A style's marker, in the order the writer nests them, outermost first. Org
/// reads `==x==` as verbatim, which shows nothing inside it as markup, so the
/// highlight goes innermost.
const MARKS: [&str; 5] = ["*", "/", "_", "+", "=="];
const LIT: u8 = 16;

impl Style {
    /// The emphasis alone, a bit each in the order of `MARKS`.
    fn em(self) -> u8 {
        [self.bold, self.italic, self.underline, self.strike, self.highlight].iter().enumerate().map(|(i, on)| u8::from(*on) << i).sum()
    }

    fn of(em: u8) -> Self {
        let on = |i: u8| em & (1 << i) != 0;
        Self { bold: on(0), italic: on(1), underline: on(2), strike: on(3), highlight: on(4), ..Self::default() }
    }

    pub fn without_code(self) -> Self {
        Self::of(self.em())
    }

    /// The styles both have.
    pub fn and(self, other: Self) -> Self {
        Self { code: self.code && other.code, verbatim: self.verbatim && other.verbatim, ..Self::of(self.em() & other.em()) }
    }
}

/// A stretch between two markers, both taken in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    mark: &'static str,
}

#[derive(Clone, Debug)]
enum Found {
    Text(String, Style),
    /// One of the stretches kept whole, by its place among them.
    Whole(usize, Style),
}

/// Reads `s` by Org's rule, the stretches in `whole` never read for markup.
struct Scan<'a> {
    s: &'a str,
    whole: &'a [(usize, usize)],
    out: Vec<Found>,
    spans: Vec<Span>,
}

impl Scan<'_> {
    fn new<'a>(s: &'a str, whole: &'a [(usize, usize)]) -> Scan<'a> {
        let mut scan = Scan { s, whole, out: vec![], spans: vec![] };
        scan.read(0, s.len(), Style::default(), false);
        scan
    }

    fn at(&self, i: usize) -> Option<char> {
        self.s[i..].chars().next()
    }

    fn close(&self, mark: &str, i: usize, from: usize, to: usize, nested: bool) -> Option<usize> {
        let open = i + mark.len();
        if open >= to || self.at(open).is_none_or(is_space) {
            return None;
        }
        let code = matches!(mark, "=" | "~" | "`");
        let anywhere = mark == "`";
        // What an emphasis holds starts and ends as a line does.
        if !(anywhere || nested && i == from || self.s[..i].chars().next_back().is_none_or(is_pre)) {
            return None;
        }
        // A backtick right after the first closes nothing.
        if anywhere && self.s[open..].starts_with('`') {
            return None;
        }
        let mut j = open + self.at(open)?.len_utf8();
        while j + mark.len() <= to {
            if let Some((_, end)) = self.whole.iter().find(|(a, b)| j >= *a && j < *b) {
                if code {
                    return None;
                }
                j = *end;
                continue;
            }
            if self.s[j..].starts_with(mark) {
                let after = j + mark.len();
                let room = !self.s[..j].chars().next_back().is_some_and(is_space);
                if anywhere {
                    return room.then_some(j);
                }
                if room && (nested && after == to || self.at(after).is_none_or(is_post)) {
                    return Some(j);
                }
            }
            j += self.at(j)?.len_utf8();
        }
        None
    }

    fn text(&mut self, from: usize, to: usize, style: Style) {
        let text: String = self.s[from..to].chars().filter(|c| *c != ZWSP).collect();
        if !text.is_empty() {
            self.out.push(Found::Text(text, style));
        }
    }

    fn read(&mut self, from: usize, to: usize, style: Style, nested: bool) {
        let (mut i, mut text) = (from, from);
        while i < to {
            if let Some(n) = self.whole.iter().position(|(a, _)| *a == i) {
                self.text(text, i, style);
                self.out.push(Found::Whole(n, style));
                i = self.whole[n].1;
                text = i;
                continue;
            }
            let c = self.at(i).unwrap_or(' ');
            let marks: &[&'static str] = match c {
                '=' if self.s[i..].starts_with("==") => &["==", "="],
                '=' => &["="],
                '~' => &["~"],
                '`' => &["`"],
                '*' => &["*"],
                '/' => &["/"],
                '_' => &["_"],
                '+' => &["+"],
                _ => &[],
            };
            let hit = marks.iter().find_map(|m| Some((*m, self.close(m, i, from, to, nested)?)));
            let Some((mark, end)) = hit else {
                i += c.len_utf8();
                continue;
            };
            self.text(text, i, style);
            self.spans.push(Span { start: i, end: end + mark.len(), mark });
            let inner = match mark {
                "*" => Style { bold: true, ..style },
                "/" => Style { italic: true, ..style },
                "_" => Style { underline: true, ..style },
                "+" => Style { strike: true, ..style },
                "==" => Style { highlight: true, ..style },
                _ => Style { code: true, verbatim: mark == "=", ..style },
            };
            if inner.code {
                self.text(i + mark.len(), end, inner);
            } else {
                self.read(i + mark.len(), end, inner, true);
            }
            i = end + mark.len();
            text = i;
        }
        self.text(text, to, style);
    }
}

/// Highlight around links. Org reads `==…==` as verbatim, and a link inside it
/// as text, so the writer leaves links out: `==see== [[id:x][Ana]] ==now==`.
/// This puts them back: a stretch of spaces and links between two highlighted
/// pieces takes the highlight, and anywhere else its links lose it.
fn settle_highlight(out: &mut [Found]) {
    let link = |p: &Found| matches!(p, Found::Whole(..));
    let gap = |p: Option<&Found>| p.is_some_and(|p| matches!(p, Found::Whole(..)) || matches!(p, Found::Text(t, s) if !s.code && t.trim().is_empty()));
    let lit = |p: Option<&Found>| matches!(p, Some(Found::Text(_, s) | Found::Whole(_, s)) if s.highlight);
    let mut k = 0;
    while k < out.len() {
        if !link(&out[k]) {
            k += 1;
            continue;
        }
        let (mut a, mut b) = (k, k);
        while a > 0 && gap(out.get(a - 1)) {
            a -= 1;
        }
        while gap(out.get(b + 1)) {
            b += 1;
        }
        let join = a > 0 && lit(out.get(a - 1)) && lit(out.get(b + 1));
        for p in &mut out[a..=b] {
            let is_link = link(p);
            let (Found::Text(_, s) | Found::Whole(_, s)) = p;
            if join || is_link {
                s.highlight = join;
            }
        }
        k = b + 1;
    }
}

/// `s` as it reads: its markers gone, each piece with its style and its link.
pub fn pieces(s: &str) -> Vec<Piece> {
    read(s, true)
}

/// As [`pieces`]; without `addresses`, a web address typed as it is stays text.
pub(crate) fn read(s: &str, addresses: bool) -> Vec<Piece> {
    let (mut whole, mut links) = (vec![], vec![]);
    let formulas = crate::formula::spans(s);
    let mut i = 0;
    while let Some(at) = s[i..].find("[[").map(|n| n + i) {
        // A formula in a sentence holds its links.
        if let Some(f) = formulas.iter().find(|f| at >= f.0 && at < f.1) {
            i = f.1;
            continue;
        }
        match link_at(s, at) {
            Some(link) => {
                i = link.end;
                whole.push((at, link.end));
                links.push(Some(link));
            }
            None => i = at + 1,
        }
    }
    for f in formulas {
        whole.push(f);
        links.push(None);
    }
    let mut found = Scan::new(s, &whole).out;
    settle_highlight(&mut found);
    let mut out: Vec<Piece> = vec![];
    let push = |text: &str, style: Style, link: Option<Target>, out: &mut Vec<Piece>| match out.last_mut() {
        Some(last) if link.is_none() && last.link.is_none() && last.style == style => last.text.push_str(text),
        _ if text.is_empty() && link.is_none() => {}
        _ => out.push(Piece { text: text.to_string(), style, link }),
    };
    for f in found {
        match f {
            Found::Text(text, style) => push(&text, style, None, &mut out),
            Found::Whole(n, style) => match &links[n] {
                Some(l) => push(&l.label, style, Some(l.target.clone()), &mut out),
                None => {
                    let (from, to) = whole[n];
                    let mut i = from;
                    while let Some(c) = s[i..to].chars().next() {
                        if let Some(l) = link_at(s, i) {
                            push(&l.label, style, Some(l.target), &mut out);
                            i = l.end;
                            continue;
                        }
                        if c != ZWSP {
                            push(c.encode_utf8(&mut [0; 4]), style, None, &mut out);
                        }
                        i += c.len_utf8();
                    }
                }
            },
        }
    }
    if !addresses || !s.contains("http") {
        return out;
    }
    let mut linked = vec![];
    for p in out {
        if p.link.is_some() || p.style.code {
            linked.push(p);
            continue;
        }
        let mut from = 0;
        for (a, b) in addresses_in(&p.text) {
            if a > from {
                linked.push(Piece { text: p.text[from..a].to_string(), ..p.clone() });
            }
            linked.push(Piece { text: p.text[a..b].to_string(), style: p.style, link: Some(Target::Web(p.text[a..b].to_string())) });
            from = b;
        }
        if from < p.text.len() {
            linked.push(Piece { text: p.text[from..].to_string(), ..p });
        }
    }
    linked
}

/// The web addresses typed as they are in a text.
pub fn addresses_in(s: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(at) = s[i..].find("http").map(|n| n + i) {
        let starts = s[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        match bare_address(s, at).filter(|_| starts) {
            Some(end) => {
                out.push((at, end));
                i = end;
            }
            None => i = at + 4,
        }
    }
    out
}

// --- the writer --------------------------------------------------------------------

/// A line's text as the writer takes it: a character, or a link as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    Char(char, Style),
    Link(String, Style),
}

enum Put {
    Char(char),
    Code(String, &'static str),
    Raw(String),
}

/// A code span's text, with Org's escapes where the text would end it early
/// or read as a link, or as a formula in a sentence.
fn escape_code(body: &str, mark: char) -> String {
    let mut b: Vec<char> = body.replace("[[", "[\u{200B}[").replace("{=", "{\u{200B}=").chars().collect();
    for _ in 0..b.len() {
        let early = (1..b.len()).find(|j| b[*j] == mark && !is_space(b[*j - 1]) && is_post(b.get(*j + 1).copied().unwrap_or(mark)));
        let Some(at) = early else { break };
        b.insert(at, ZWSP);
    }
    b.into_iter().collect()
}

/// The first marker in a code's text that would close a style around it, or the code.
fn closing_in(b: &[char], mark: char, em: u8) -> Option<(usize, Option<usize>)> {
    for i in 0..b.len() {
        if i > 0 && is_space(b[i - 1]) {
            continue;
        }
        for (e, m) in MARKS.iter().enumerate().filter(|(e, _)| em & (1 << e) != 0) {
            let after = i + m.len();
            if after < b.len() && b[i..after].iter().collect::<String>() == *m && is_post(b[after]) {
                return Some((i, Some(e)));
            }
        }
        if i > 0 && b[i] == mark && i + 1 < b.len() && is_post(b[i + 1]) {
            return Some((i, None));
        }
    }
    None
}

/// The styles code can carry in Org: one whose marker would close just inside
/// the code's own, where no escape fits, goes.
fn code_styles(text: &str, mark: char, em: u8) -> u8 {
    let mut em = em;
    loop {
        let mut b: Vec<char> = escape_code(text, mark).chars().collect();
        let mut dropped = None;
        for _ in 0..2 * b.len() + 2 {
            match closing_in(&b, mark, em) {
                None => break,
                Some((0, e)) => {
                    dropped = e;
                    break;
                }
                Some((at, _)) => b.insert(at, ZWSP),
            }
        }
        match dropped {
            None => return em,
            Some(e) => em &= !(1 << e),
        }
    }
}

/// The units with Org's limits applied: the edge spaces of code go outside it,
/// and so do an emphasis's (`* x*` isn't bold), and a style on nothing but
/// spaces goes.
fn put(units: &[Unit]) -> Vec<(Put, u8)> {
    let mut out: Vec<(Put, u8)> = vec![];
    let mut i = 0;
    while i < units.len() {
        match &units[i] {
            Unit::Link(raw, s) => {
                // Org's verbatim would take a link for text, so highlight stops at it.
                out.push((Put::Raw(raw.clone()), s.em() & !LIT));
                i += 1;
            }
            Unit::Char('{', s) if !s.code => match formula_from(&units[i..]) {
                Some((n, text)) => {
                    out.push((Put::Raw(crate::formula::stored(&text)), s.em() & !LIT));
                    i += n;
                }
                None => {
                    out.push((Put::Char('{'), s.em()));
                    i += 1;
                }
            },
            Unit::Char(c, s) if !s.code => {
                if *c != ZWSP {
                    out.push((Put::Char(*c), s.em()));
                }
                i += 1;
            }
            Unit::Char(_, s) => {
                let run = units[i..].iter().take_while(|u| matches!(u, Unit::Char(_, t) if t.code && t.em() == s.em())).count();
                let of = |u: &Unit| if let Unit::Char(c, t) = u { (*c, t.verbatim) } else { (' ', false) };
                let all: Vec<(char, bool)> = units[i..i + run].iter().map(of).filter(|c| c.0 != ZWSP).collect();
                let text: String = all.iter().map(|c| c.0).collect();
                let body = text.trim();
                let lead = text.len() - text.trim_start().len();
                // Verbatim whose text starts with `=` would open a highlight.
                let mark = if all.iter().all(|c| c.1) && !body.starts_with('=') { "=" } else { "~" };
                out.extend(text[..lead].chars().map(|c| (Put::Char(c), s.em())));
                if !body.is_empty() {
                    let m = mark.chars().next().unwrap_or('~');
                    out.push((Put::Code(body.to_string(), mark), code_styles(body, m, s.em())));
                }
                out.extend(text[lead + body.len()..].chars().map(|c| (Put::Char(c), s.em())));
                i += run;
            }
        }
    }
    let blank = |u: &(Put, u8)| matches!(u.0, Put::Char(c) if is_space(c));
    for e in (0..MARKS.len()).map(|e| 1u8 << e) {
        let mut k = 0;
        while k < out.len() {
            let end = k + out[k..].iter().take_while(|u| u.1 & e != 0).count();
            let first = k + out[k..end].iter().take_while(|u| blank(u)).count();
            let last = end - out[first..end].iter().rev().take_while(|u| blank(u)).count();
            for u in out[k..first].iter_mut() {
                u.1 &= !e;
            }
            for u in out[last..end].iter_mut() {
                u.1 &= !e;
            }
            k = end.max(k + 1);
        }
    }
    out
}

/// The formula in a sentence, `{=…}`, that starts these units, and how many it takes.
fn formula_from(units: &[Unit]) -> Option<(usize, String)> {
    if !matches!(units.get(1), Some(Unit::Char('=', s)) if !s.code) {
        return None;
    }
    let mut text = String::new();
    let mut ends = vec![];
    for u in units {
        match u {
            Unit::Char(c, _) => text.push(*c),
            Unit::Link(raw, _) => text.push_str(raw),
        }
        ends.push(text.len());
    }
    let end = crate::formula::spans(&text).first().filter(|f| f.0 == 0)?.1;
    let n = ends.iter().position(|e| *e == end)? + 1;
    text.truncate(end);
    Some((n, text.replace(ZWSP, "")))
}

struct Writer {
    out: String,
    meant: Vec<Span>,
    whole: Vec<(usize, usize)>,
    /// The styles open, and where each one's marker stands.
    open: Vec<(usize, usize)>,
    last: Last,
}

#[derive(PartialEq)]
enum Last {
    Open,
    Close,
    Other,
}

impl Writer {
    /// Before `next`: a closing marker wants room after it.
    fn room(&mut self, next: Option<char>) {
        if self.last == Last::Close && !next.is_none_or(is_post) {
            self.out.push(ZWSP);
        }
    }

    /// Before an opening marker, unless one was just written: it wants room too.
    fn before(&mut self) {
        if self.last != Last::Open && !self.out.chars().next_back().is_none_or(is_pre) {
            self.out.push(ZWSP);
        }
    }

    fn close(&mut self) {
        let Some((e, start)) = self.open.pop() else { return };
        self.out.push_str(MARKS[e]);
        self.meant.push(Span { start, end: self.out.len(), mark: MARKS[e] });
        self.last = Last::Close;
    }

    fn insert(&mut self, at: usize) {
        self.out.insert(at, ZWSP);
        let n = ZWSP.len_utf8();
        let ends = self.meant.iter_mut().map(|m| (&mut m.start, &mut m.end)).chain(self.whole.iter_mut().map(|w| (&mut w.0, &mut w.1)));
        for (a, b) in ends {
            *a += if *a >= at { n } else { 0 };
            *b += if *b >= at { n } else { 0 };
        }
    }
}

/// A heading's text from its units: emphasis in Org's markers, nested, code as
/// `~code~`, links as given, and a space of no width wherever Org's rule would
/// read the text otherwise. Read back, and escaped until it says the same.
pub fn write(units: &[Unit]) -> String {
    let mut w = Writer { out: String::new(), meant: vec![], whole: vec![], open: vec![], last: Last::Other };
    for (what, mut em) in put(units) {
        while w.open.iter().any(|(e, _)| em & (1 << e) == 0) {
            w.close();
        }
        let opening: Vec<usize> = (0..MARKS.len()).filter(|e| em & (1 << e) != 0 && !w.open.iter().any(|o| o.0 == *e)).collect();
        // A style opened again after a close can't start on a space.
        if let Put::Char(c) = what
            && is_space(c)
            && !opening.is_empty()
        {
            em = 0;
        }
        for e in opening.into_iter().filter(|e| em & (1 << e) != 0) {
            w.room(MARKS[e].chars().next());
            w.before();
            w.open.push((e, w.out.len()));
            w.out.push_str(MARKS[e]);
            w.last = Last::Open;
        }
        match what {
            Put::Char(c) => {
                w.room(Some(c));
                w.out.push(c);
                w.last = Last::Other;
            }
            Put::Raw(raw) => {
                w.room(raw.chars().next());
                w.whole.push((w.out.len(), w.out.len() + raw.len()));
                w.out.push_str(&raw);
                w.last = Last::Other;
            }
            Put::Code(text, mark) => {
                let m = mark.chars().next().unwrap_or('~');
                w.room(Some(m));
                w.before();
                let start = w.out.len();
                w.out += &format!("{mark}{}{mark}", escape_code(&text, m));
                w.meant.push(Span { start, end: w.out.len(), mark });
                w.last = Last::Close;
            }
        }
    }
    while !w.open.is_empty() {
        w.close();
    }
    // A span not meant takes a space of no width just inside its first marker;
    // one that ends early, before its early closing marker.
    for _ in 0..=w.out.len() {
        let spans = Scan::new(&w.out, &w.whole).spans;
        let Some(wrong) = spans.iter().find(|s| !w.meant.contains(s)).copied() else { break };
        let early = w.meant.iter().any(|m| m.start == wrong.start && m.mark == wrong.mark && wrong.end < m.end);
        w.insert(if early { wrong.end - wrong.mark.len() } else { wrong.start + 1 });
    }
    w.out
}

/// The styled stretch that a marker typed just before `caret` closes: its
/// start, its marker and its style.
pub fn closed_at(text: &str, caret: usize) -> Option<(usize, &'static str, Style)> {
    let span = Scan::new(text, &[]).spans.into_iter().find(|s| s.end == caret && MARKS.contains(&s.mark))?;
    let e = MARKS.iter().position(|m| *m == span.mark)?;
    Some((span.start, span.mark, Style::of(1 << e)))
}

/// The pairs of backticks in a text, which typing reads as code.
pub fn ticks(s: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(a) = s[i..].find('`').map(|n| n + i) {
        let Some(b) = s[a + 1..].find('`').map(|n| n + a + 1) else { break };
        let body = &s[a + 1..b];
        if body.is_empty() || body.starts_with(is_space) || body.ends_with(is_space) {
            i = a + 1;
            continue;
        }
        out.push((a, b + 1));
        i = b + 1;
    }
    out
}

/// Text from elsewhere as a row holds it: its backtick pairs are code, and
/// marks that Org would read are kept text.
pub fn from_text(text: &str) -> String {
    write(&text_units(text, Style::default()))
}

/// Typed or pasted text as units in a style, its backtick pairs code.
pub fn text_units(text: &str, style: Style) -> Vec<Unit> {
    let ticks = if style.code { vec![] } else { ticks(text) };
    text.char_indices()
        .filter(|(i, c)| *c != ZWSP && !ticks.iter().any(|t| *i == t.0 || *i + 1 == t.1))
        .map(|(i, c)| Unit::Char(c, Style { code: style.code || ticks.iter().any(|t| i > t.0 && i < t.1), ..style }))
        .collect()
}

/// The text alone, as a label or a search reads it.
pub fn plain(s: &str) -> String {
    pieces(s).into_iter().map(|p| p.text).collect()
}

/// The ids of the nodes `s` links to.
pub fn node_ids(s: &str) -> impl Iterator<Item = String> + '_ {
    s.match_indices("[[").filter_map(|(at, _)| match link_at(s, at)?.target {
        Target::Node(id) => Some(id),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(s: &str) -> Vec<(String, String)> {
        pieces(s)
            .into_iter()
            .map(|p| {
                let st = p.style;
                let flags = [(st.bold, 'b'), (st.italic, 'i'), (st.strike, 's'), (st.highlight, 'h'), (st.code, 'c')];
                (p.text, flags.iter().filter(|f| f.0).map(|f| f.1).collect())
            })
            .collect()
    }

    #[test]
    fn emphasis_nests_and_words_stay_words() {
        assert_eq!(styled("a *b /c/* d"), [
            ("a ".into(), "".into()),
            ("b ".into(), "b".into()),
            ("c".into(), "bi".into()),
            (" d".into(), "".into())
        ]);
        assert_eq!(plain("snake_case_name and 2*3*4"), "snake_case_name and 2*3*4");
        assert_eq!(styled("~x *y*~"), [("x *y*".into(), "c".into())]);
        assert_eq!(styled("==hot=="), [("hot".into(), "h".into())]);
    }

    #[test]
    fn links_read_as_their_labels() {
        let p = pieces("see [[id:q][Lena [draft]\u{200B}]] or [[https://example.org][the site]].");
        assert_eq!(p[1].link, Some(Target::Node("q".into())));
        assert_eq!(p[1].text, "Lena [draft]");
        assert_eq!(p[3].text, "the site");
        assert_eq!(plain("at https://example.org/a."), "at https://example.org/a.");
    }

    #[test]
    fn a_label_comes_back_whatever_it_holds() {
        for label in ["Q1 [draft]", "a]]b", "*bold* and /more/", "[[id:x]]", "`tick`", "plain", "a\u{200B}b"] {
            let link = node_link("n", label);
            let read = link_at(&link, 0).unwrap();
            assert_eq!(read.end, link.len(), "{link}");
            assert_eq!(read.label.replace('\u{200B}', ""), label.replace('\u{200B}', ""), "{link}");
        }
    }
}
