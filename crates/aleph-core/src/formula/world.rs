//! Formulas over a workspace: what a node's own text is worth, what a formula
//! row, a property's formula and one in a sentence come to. Each is worked out
//! when it is asked for and kept until something changes.

use super::eval::{Arg, DAY, Eval, Source, World};
use super::parse::{self, Node};
use super::value::{Day, Fail, Got, Marks, Value, marks, read_number, text, use_marks};
use crate::fields::Field;
use crate::inline::{self, link_at};
use crate::{Key, Workspace, dates, search};
use chrono::{NaiveDateTime, Timelike};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

const ZWSP: char = '\u{200B}';

/// What asks for a value: a formula's row, a property of a node, or a formula in its text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Asked {
    Row(Key),
    Field(Key, String),
    Inline(Key, String),
}

/// The values worked out since the last change.
#[derive(Default)]
pub struct Computed {
    kept: RefCell<HashMap<Asked, Arg>>,
    /// Those being worked out now: one met again reads itself.
    open: RefCell<Vec<(Asked, bool)>>,
    today: RefCell<Option<i64>>,
}

impl Computed {
    pub fn clear(&mut self) {
        self.kept.get_mut().clear();
    }
}

/// A text as a value: a date, yes or no, a number, or itself.
pub fn read_value(content: &str) -> Value {
    if let Some(m) = dates::read_org_date(content).and_then(|(from, _)| dates::read_moment(&from)) {
        let timed = content.contains(':');
        return Value::Date(Day { minutes: timed.then(|| m.hour() * 60 + m.minute()), ..Day::of(m.date()) });
    }
    let plain = inline::plain(content);
    let t = plain.trim();
    match t {
        "" => Value::Empty,
        t if t.eq_ignore_ascii_case("true") => Value::Bool(true),
        t if t.eq_ignore_ascii_case("false") => Value::Bool(false),
        t => read_number(t).map_or_else(|| text(plain.as_str()), Value::Number),
    }
}

/// The formulas written in a sentence, `{=…}`: where each stands and what it says.
pub fn spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(c) = s.get(i..).and_then(|r| r.chars().next()) {
        if let Some(l) = link_at(s, i) {
            i = l.end;
            continue;
        }
        if s[i..].starts_with("{=") && let Some(end) = closes(s, i + 2) {
            out.push((i, end));
            i = end;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

fn closes(s: &str, from: usize) -> Option<usize> {
    let mut i = from;
    let mut quoted = false;
    while let Some(c) = s[i..].chars().next() {
        if let Some(l) = link_at(s, i).filter(|_| !quoted) {
            i = l.end;
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '}' if !quoted => return Some(i + 1),
            _ => {}
        }
        i += c.len_utf8();
    }
    None
}

/// A formula as the file holds it: a mark that Org would read as bold or
/// italic is kept from it by a space of no width, which formulas read past.
pub fn stored(typed: &str) -> String {
    let typed = &with_marks(typed, marks(), Marks::FILE);
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = typed[i..].chars().next() {
        if let Some(l) = link_at(typed, i) {
            out.push_str(&typed[i..l.end]);
            i = l.end;
            continue;
        }
        i += c.len_utf8();
        if c == ZWSP {
            continue;
        }
        let before = out.chars().next_back().is_none_or(|p| p.is_whitespace() || "-('\"{".contains(p));
        let after = typed[i..].chars().next().is_some_and(|n| !n.is_whitespace());
        out.push(c);
        if "=~*/+_".contains(c) && before && after && typed[i..].contains(c) {
            out.push(ZWSP);
        }
    }
    out
}

/// A formula of the file as the workspace writes it, to be edited.
pub fn displayed(text: &str) -> String {
    with_marks(text, Marks::FILE, marks())
}

/// A formula with its decimals and what stands between a function's values in
/// other marks, one sign for one. A text, a link and a property's name stay.
fn with_marks(s: &str, from: Marks, to: Marks) -> String {
    let start = parse::split(s).map_or(s.len(), |(_, at)| at);
    let mut out = s[..start].to_string();
    let mut i = start;
    let mut quoted = false;
    // Whether the last sign was a number's whole part, or belongs to a name.
    let (mut number, mut name) = (false, false);
    while let Some(c) = s[i..].chars().next() {
        if !quoted && c == '[' {
            let end = link_at(s, i).map(|l| l.end).or_else(|| s[i..].find(']').map(|e| i + e + 1)).unwrap_or(s.len());
            out.push_str(&s[i..end]);
            (i, number, name) = (end, false, false);
            continue;
        }
        i += c.len_utf8();
        let digit_next = s[i..].starts_with(|n: char| n.is_ascii_digit());
        let mut put = c;
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && c == from.decimal && digit_next && !name && (number || from.decimal != ',' || !out.ends_with(|p: char| p.is_ascii_digit())) {
            put = to.decimal;
            // A second mark in a row of digits is no decimal.
            (number, name) = (false, true);
            out.push(put);
            continue;
        } else if !quoted && (c == ';' || (c == ',' && from.decimal != ',')) {
            put = to.between;
        }
        name = c.is_alphabetic() || c == '_' || (name && c.is_ascii_digit());
        number = c.is_ascii_digit() && !name;
        out.push(put);
    }
    out
}

/// Whether what was typed begins a formula: `=`, or a name and `=`.
pub fn begins(typed: &str) -> bool {
    let Some(name) = typed.strip_suffix('=') else { return false };
    name.is_empty() || (name.starts_with(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || " '’-".contains(c)))
}

/// The one node a text is nothing but a link to.
fn sole_link(ws: &Workspace, s: &str) -> Option<Key> {
    let s = s.trim();
    let l = link_at(s, 0).filter(|l| l.end == s.len())?;
    if let inline::Target::Node(id) = l.target { ws.find(&id) } else { None }
}

impl Workspace {
    /// Works every value out again when it is next asked for.
    pub fn forget_values(&mut self) {
        self.computed.clear();
    }

    /// What a node is worth to a formula that links it: a formula's result, or its own text's value.
    pub fn value_of(&self, key: Key) -> Arg {
        use_marks(self.settings.marks());
        let k = self.shown(key);
        let b = self.block(k);
        if b.kind.as_deref() == Some("formula") {
            return self.keep(Asked::Row(k));
        }
        if let Some(d) = dates::read_day(&b.content) {
            return Arg::read(Value::Date(Day::of(d)));
        }
        if let Some(to) = sole_link(self, &b.content).filter(|to| *to != k) {
            return stacker::maybe_grow(64 << 10, 1 << 20, || self.value_of(to));
        }
        Arg::read(read_value(&self.shown_text(k)))
    }

    /// A property's value on a node when a formula or the node itself sets it.
    pub fn set_value(&self, key: Key, def: &str) -> Option<Arg> {
        use_marks(self.settings.marks());
        let by = self.definition(def)?.set_by?;
        let moment = |at: Option<NaiveDateTime>| Arg::read(at.map_or(Value::Empty, |at| Value::Date(Day::of(at.date()))));
        Some(match by.as_str() {
            "formula" => self.keep(Asked::Field(key, def.to_string())),
            "created" => moment(search::created(self, key)),
            "edited" => moment(search::edited(self, key)),
            "done" => moment(search::closed(self, key)),
            _ => return None,
        })
    }

    /// What a formula in a node's text comes to.
    pub fn inline_value(&self, key: Key, body: &str) -> Arg {
        use_marks(self.settings.marks());
        self.keep(Asked::Inline(key, body.to_string()))
    }

    /// A node's text as it reads with its formulas worked out. A formula's row
    /// reads as its name and its value.
    pub fn shown_text(&self, key: Key) -> Cow<'_, str> {
        let b = self.block(key);
        let say = |a: &Arg| inline::escape_label(&a.show());
        if b.kind.as_deref() == Some("formula") {
            // One worked out for other nodes has no value here: it reads as it is written.
            if self.is_for_nodes(key) {
                return Cow::Borrowed(&b.content);
            }
            let value = say(&self.value_of(key));
            return Cow::Owned(match parse::split(&b.content) {
                Some((Some(name), _)) => format!("{name} = {value}"),
                _ => value,
            });
        }
        if b.is_code() || !b.content.contains("{=") {
            return Cow::Borrowed(&b.content);
        }
        let mut out = String::new();
        let mut at = 0;
        for (from, to) in spans(&b.content) {
            out.push_str(&b.content[at..from]);
            out.push_str(&say(&self.inline_value(key, &b.content[from + 2..to - 1])));
            at = to;
        }
        Cow::Owned(out + &b.content[at..])
    }

    /// A node's fields as they read, those a formula or the node itself sets worked out.
    pub fn shown_fields(&self, key: Key) -> Vec<(Field, bool)> {
        let of = |f: Field| match f.def.as_ref().and_then(|d| self.set_value(key, d)) {
            Some(Arg::One { value: Value::Empty, .. }) => (Field { values: vec![], ..f }, true),
            Some(v) => (Field { values: vec![v.show()], ..f }, true),
            None => (f, false),
        };
        self.fields(key).into_iter().map(of).collect()
    }

    /// What is wrong with a formula's row, in words.
    pub fn formula_error(&self, key: Key) -> Option<&'static str> {
        if self.is_tag_formula(key) {
            return None;
        }
        match self.value_of(key) {
            Arg::One { value: Value::Fail(f), .. } => Some(f.words()),
            _ => None,
        }
    }

    fn keep(&self, asked: Asked) -> Arg {
        let c = &self.computed;
        let today = Day::of(dates::today()).day;
        if c.today.replace(Some(today)) != Some(today) {
            c.kept.borrow_mut().clear();
        }
        if let Some(v) = c.kept.borrow().get(&asked) {
            return v.clone();
        }
        let again = c.open.borrow().iter().position(|o| o.0 == asked);
        if let Some(at) = again {
            // Everything on the way from it back to itself reads itself.
            c.open.borrow_mut()[at..].iter_mut().for_each(|o| o.1 = true);
            return Fail::Cycle.into();
        }
        c.open.borrow_mut().push((asked.clone(), false));
        let mut got = stacker::maybe_grow(128 << 10, 2 << 20, || self.work_out(&asked));
        if c.open.borrow_mut().pop().is_some_and(|o| o.1) {
            got = Fail::Cycle.into();
        }
        c.kept.borrow_mut().insert(asked, got.clone());
        got
    }

    fn work_out(&self, asked: &Asked) -> Arg {
        let run = |this: Key, body: Option<Node>| Eval::run(&At { ws: self, this }, body.as_ref());
        let row = |k: Key| {
            let s = &self.block(k).content;
            parse::split(s).and_then(|(_, at)| parse::body(&s[at..]))
        };
        match asked {
            Asked::Row(k) => {
                let above = self.path_to(*k);
                let root = self.path_of(self.root_of(*k));
                if root == Some("properties.org") && above.len() == 2 {
                    return Fail::PerNode.into();
                }
                if self.is_tag_formula(*k) {
                    return Fail::PerRow.into();
                }
                // A property's value is about the node that holds it.
                let holder = match above[..] {
                    [.., holder, _, _] if self.held_by_field(*k) => holder,
                    _ => *k,
                };
                run(holder, row(*k))
            }
            Asked::Field(k, def) => {
                let made = self.find(def).and_then(|d| self.node(d).children.iter().copied().find(|c| self.block(*c).kind.as_deref() == Some("formula")));
                run(*k, made.and_then(row))
            }
            Asked::Inline(k, body) => run(*k, parse::body(body)),
        }
    }

    /// The place a node is counted at: the first the user gave it, before the Library's filing.
    fn first_place(&self, key: Key) -> Key {
        let filed = self.in_library(key) && self.node(key).parent.is_some_and(|p| self.is_file(p));
        if filed { self.places(key).first().copied().unwrap_or(key) } else { key }
    }

    /// The nodes above one, the nearest first, up to the section it is in.
    fn above_all(&self, key: Key) -> Vec<Key> {
        let mut out = vec![];
        let mut seen = HashSet::from([key]);
        let mut at = key;
        while let Some(p) = self.node(self.first_place(at)).parent.map(|p| self.shown(p)).filter(|p| seen.insert(*p)) {
            if self.is_file(p) && self.path_of(p).is_some_and(|p| p.starts_with("library/")) {
                break;
            }
            out.push(p);
            at = p;
        }
        out
    }
}

/// A workspace as the formula of one node sees it.
struct At<'w> {
    ws: &'w Workspace,
    this: Key,
}

impl At<'_> {
    fn stored(&self, value: &str, holder: Key) -> Value {
        match inline::link_at(value.trim(), 0).filter(|l| l.end == value.trim().len()) {
            Some(inline::Link { target: inline::Target::Node(id), .. }) => match self.ws.find(&id) {
                Some(k) if k != holder => self.ws.value_of(k).one(),
                Some(_) => Fail::Cycle.into(),
                None => Fail::Trashed.into(),
            },
            _ => read_value(value),
        }
    }
}

impl At<'_> {
    /// A field's values when one of them is a formula, a row of its own in the field.
    fn formula_values(&self, k: Key, field: &str) -> Option<Vec<Value>> {
        let ws = self.ws;
        let is = |v: &Key| ws.block(*v).kind.as_deref() == Some("formula");
        let outline = ws.held(k, "properties")?;
        if !ws.node(outline).children.iter().any(|p| ws.node(*p).children.iter().any(is)) {
            return None;
        }
        let defs = ws.definitions();
        let p = ws.node(outline).children.iter().find(|p| ws.heading_field(**p, &defs).0.as_deref() == Some(field))?;
        let values = &ws.node(*p).children;
        values.iter().any(is).then(|| values.iter().map(|v| if is(v) { ws.value_of(*v).one() } else { self.stored(&ws.value_text(*v), self.this) }).collect())
    }
}

impl World for At<'_> {
    fn this(&self) -> Key {
        self.this
    }

    fn find(&self, id: &str) -> Option<Key> {
        self.ws.find(id).filter(|k| !self.ws.is_trashed(*k))
    }

    fn value(&self, node: Key) -> Arg {
        self.ws.value_of(node)
    }

    fn is_formula(&self, node: Key) -> bool {
        self.ws.block(self.ws.shown(node)).kind.as_deref() == Some("formula")
    }

    fn rows(&self, node: Key) -> Vec<Key> {
        let k = self.ws.shown(node);
        let b = self.ws.block(k);
        if b.kind.as_deref() == Some("search")
            && let Some(q) = self.ws.setting(k, "QUERY")
        {
            return search::run(self.ws, k, &q).unwrap_or_default();
        }
        self.ws.rows(k).map(|r| self.ws.shown(r)).collect()
    }

    fn above(&self) -> Vec<Key> {
        let at = self.ws.first_place(self.this);
        let Some(p) = self.ws.node(at).parent else { return vec![] };
        self.ws.rows(p).take_while(|k| *k != at).map(|k| self.ws.shown(k)).collect()
    }

    fn field(&self, node: Key, field: &str) -> Vec<Value> {
        let k = self.ws.shown(node);
        if field == DAY {
            return self.ws.above_all(k).into_iter().find_map(|k| dates::read_day(&self.ws.block(k).content)).map(|d| Value::Date(Day::of(d))).into_iter().collect();
        }
        if self.ws.find(field).is_none_or(|d| self.ws.is_trashed(d)) {
            return vec![Fail::FieldGone.into()];
        }
        match self.ws.set_value(k, field) {
            Some(Arg::Many(l)) => l.items.to_vec(),
            Some(Arg::One { value, .. }) => vec![value],
            None => self.formula_values(k, field).unwrap_or_else(|| {
                let held = self.ws.fields(k).into_iter().find(|f| f.def.as_deref() == Some(field));
                held.map_or(vec![], |f| f.values.iter().map(|v| self.stored(v, self.this)).collect())
            }),
        }
    }

    fn up(&self, levels: usize) -> Option<Key> {
        self.ws.above_all(self.this).get(levels - 1).copied()
    }

    fn tagged(&self, tag: Key) -> Option<Got<Key>> {
        if self.ws.path_of(self.ws.root_of(tag)) != Some("tags.org") || self.ws.path_to(tag).len() != 1 {
            return None;
        }
        let name = &self.ws.block(tag).content;
        let has = |k: &Key| self.ws.block(*k).tags.iter().any(|t| self.ws.lineage(t).contains(name));
        Some(self.ws.above_all(self.this).into_iter().find(has).ok_or(Fail::Untagged))
    }

    fn source(&self, source: Source, of: Key, field: Option<&str>) -> Vec<Key> {
        let ws = self.ws;
        let k = ws.shown(of);
        let mut out: Vec<Key> = match (source, field) {
            (Source::Refs, Some(f)) => ws.held_as_value(k).into_iter().filter(|(_, d)| d == f).map(|(h, _)| h).collect(),
            (Source::Refs, None) => ws.mentions(k),
            (Source::Links, _) => {
                let b = ws.block(k);
                let held = ws.own_fields(k).into_iter().flat_map(|f| f.values);
                [b.content.clone(), b.note.clone()].into_iter().chain(held).flat_map(|s| inline::node_ids(&s).filter_map(|id| ws.find(&id)).collect::<Vec<_>>()).collect()
            }
            (Source::Places, _) => ws.places(k).into_iter().chain([k]).filter_map(|p| ws.node(p).parent).filter(|p| !(ws.is_file(*p) && ws.in_library(*p))).map(|p| ws.shown(p)).collect(),
            (Source::Ancestors, _) => ws.above_all(k),
            (Source::Descendants, _) => {
                let (mut found, mut seen) = (vec![], HashSet::from([k]));
                let mut left: Vec<Key> = ws.rows(k).rev().collect();
                while let Some(r) = left.pop().map(|r| ws.shown(r)) {
                    if seen.insert(r) {
                        found.push(r);
                        left.extend(ws.rows(r).rev());
                    }
                }
                found
            }
        };
        let mut seen = HashSet::new();
        out.retain(|k| seen.insert(*k));
        out
    }

    fn today(&self) -> Day {
        Day::of(dates::today())
    }
}
