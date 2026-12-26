//! A row's text built from its tag's formula: the heading holds what the
//! formula gives, and the drawer what was typed. After Aleph's
//! `built-text.ts`, `built-rows.ts` and `built-settle.ts`.
//!
//! `:TEXT_BY: formula` on a tag turns it on, the formula being a row under
//! the tag. On a row `:TEXT:` is the typed text where it differs from the
//! heading, and `:BUILT:` the heading's hash: another heading was written
//! outside Aleph, which stops the building.

use crate::doc::{Key, Workspace};
use crate::formula::eval::{Arg, DAY, Eval, Source, World};
use crate::formula::parse::{self, Node, Word};
use crate::formula::value::{Day, Fail, Got, Value, text};
use crate::formula::world::read_value;
use crate::{dates, inline, org};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Stands for the typed text when a row is built once more to find where it is.
const MARK: &str = "\u{E000}";

/// What a formula gives a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Build {
    Text {
        /// As the heading holds it.
        raw: String,
        /// What stands before the typed text and after it, when it is in there once.
        around: Option<(String, String)>,
        /// Whether the formula reads the typed text at all.
        typed: bool,
    },
    Failed(Fail),
}

/// A row a tag builds, as its lines say.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltRow {
    /// The tags on it whose formulas could build it, the first that does.
    pub tags: Vec<String>,
    pub typed: String,
    pub stopped: bool,
}

/// Eight hex digits of a heading's FNV-1a over its UTF-16 units, as Aleph takes it.
fn hash(heading: &str) -> String {
    let h = heading.trim_end().encode_utf16().fold(0x811c_9dc5_u32, |h, u| (h ^ u32::from(u)).wrapping_mul(0x0100_0193));
    format!("{h:08x}")
}

/// Plain text as a heading: its marks no marks, on one line, and no link in it.
fn as_heading(s: &str) -> String {
    let mut line = String::new();
    for (i, part) in s.split(['\r', '\n']).map(str::trim).filter(|p| !p.is_empty()).enumerate() {
        if i > 0 {
            line.push(' ');
        }
        line += part;
    }
    inline::from_text(&if s.contains(['\r', '\n']) { line } else { s.to_string() }.replace("[[", "[\u{2060}["))
}

/// Whether a formula reads more than its own row.
fn reads_beyond(n: &Node, names: &[(String, bool)]) -> bool {
    let any = |all: &[Node]| all.iter().any(|n| reads_beyond(n, names));
    let is_this = |n: &Node| match n {
        Node::Word(Word::This) => true,
        Node::Local(l) => names.iter().rev().find(|(n, _)| n == l).is_some_and(|x| x.1),
        _ => false,
    };
    match n {
        Node::Link(_) | Node::OtherLink | Node::Ancestor(_) => true,
        Node::Word(w) => *w != Word::This,
        Node::Call(name, args) => matches!(name.to_uppercase().as_str(), "REFS" | "LINKS" | "PLACES" | "DESCENDANTS" | "DAYOF" | "TODAY") || any(args),
        Node::Sign { of, .. } | Node::Percent(of) => reads_beyond(of, names),
        Node::Binary(_, a, b) => reads_beyond(a, names) || reads_beyond(b, names),
        Node::Field { of, .. } => reads_beyond(of, names) || !is_this(of),
        Node::Let { names: said, values, body } => {
            let mut scope = names.to_vec();
            for (name, v) in said.iter().zip(values) {
                if reads_beyond(v, &scope) {
                    return true;
                }
                let this = match v {
                    Node::Word(Word::This) => true,
                    Node::Local(l) => scope.iter().rev().find(|(n, _)| n == l).is_some_and(|x| x.1),
                    _ => false,
                };
                scope.push((name.clone(), this));
            }
            reads_beyond(body, &scope)
        }
        _ => false,
    }
}

/// The builds of one settle, each row built once.
struct Builds<'w> {
    ws: &'w Workspace,
    /// The formula of each tag that builds, by its name; `None` where it can't be read.
    tags: BTreeMap<String, Option<Node>>,
    done: RefCell<HashMap<Key, Build>>,
    open: RefCell<Vec<Key>>,
    looped: RefCell<HashSet<Key>>,
}

/// What a row's build may read: its typed text, its own properties, and the names of the nodes in them.
struct Own<'b, 'w> {
    builds: &'b Builds<'w>,
    this: Key,
    typed: String,
    read: Cell<bool>,
    refused: Cell<bool>,
}

impl World for Own<'_, '_> {
    fn this(&self) -> Key {
        self.this
    }
    fn typed(&self) -> Option<Value> {
        self.read.set(true);
        Some(text(self.typed.as_str()))
    }
    fn find(&self, _: &str) -> Option<Key> {
        None
    }
    fn value(&self, _: Key) -> Arg {
        Fail::Beyond.into()
    }
    fn is_formula(&self, _: Key) -> bool {
        false
    }
    fn rows(&self, _: Key) -> Vec<Key> {
        vec![]
    }
    fn above(&self) -> Vec<Key> {
        vec![]
    }
    fn up(&self, _: usize) -> Option<Key> {
        None
    }
    fn tagged(&self, _: Key) -> Option<Got<Key>> {
        None
    }
    fn source(&self, _: Source, _: Key, _: Option<&str>) -> Vec<Key> {
        vec![]
    }
    fn today(&self) -> Day {
        Day::of(dates::today())
    }

    fn field(&self, node: Key, field: &str) -> Vec<Value> {
        let ws = self.builds.ws;
        let refuse = || {
            self.refused.set(true);
            vec![Fail::Beyond.into()]
        };
        let Some(d) = ws.definition(field) else { return vec![Fail::FieldGone.into()] };
        if node != self.this || field == DAY || d.set_by.is_some() {
            return refuse();
        }
        let held = ws.fields(node).into_iter().find(|f| f.def.as_deref() == Some(field)).map(|f| f.values).unwrap_or_default();
        let mut out = vec![];
        for v in held {
            let v = v.trim();
            let id = match inline::link_at(v, 0).filter(|l| l.end == v.len()).map(|l| l.target) {
                Some(inline::Target::Node(id)) => id,
                _ => {
                    out.push(read_value(v));
                    continue;
                }
            };
            out.push(match ws.find(&id).filter(|k| !ws.is_trashed(*k)) {
                None => Fail::Trashed.into(),
                Some(k) if ws.block(k).kind.as_deref() == Some("formula") => return refuse(),
                Some(k) => match self.builds.of(k) {
                    Some(Build::Text { raw, .. }) => read_value(&raw),
                    Some(Build::Failed(f)) => f.into(),
                    None => ws.value_of(k).one(),
                },
            });
        }
        out
    }
}

impl<'w> Builds<'w> {
    fn new(ws: &'w Workspace) -> Self {
        let mut tags = BTreeMap::new();
        for k in ws.root("tags.org").map(|r| ws.node(r).children.clone()).unwrap_or_default() {
            if ws.setting(k, "TEXT_BY").as_deref() == Some("formula") {
                let made = ws.tag_formula(k).map(|f| ws.block(f).content.clone());
                // With no formula written yet, a row reads as it was typed.
                let made = made.unwrap_or_else(|| "=THIS".into());
                tags.insert(ws.block(k).content.clone(), parse::split(&made).and_then(|(_, at)| parse::body(&made[at..])));
            }
        }
        Self { ws, tags, done: Default::default(), open: Default::default(), looped: Default::default() }
    }

    fn row(&self, key: Key) -> Option<BuiltRow> {
        let ws = self.ws;
        let b = ws.block(key);
        if self.tags.is_empty() || b.tags.is_empty() || b.kind.is_some() || b.placement.is_some() || ws.is_file(key) || ws.is_trashed(key) {
            return None;
        }
        let mut tags: Vec<String> = b.tags.iter().filter(|t| self.tags.contains_key(*t)).cloned().collect();
        if tags.is_empty() || dates::read_day(&b.content).is_some() || matches!(ws.path_of(ws.root_of(key)), Some("tags.org" | "properties.org")) {
            return None;
        }
        tags.sort();
        let body = &ws.node(key).body;
        let (typed, by) = (org::drawer_value(body, "TEXT"), org::drawer_value(body, "TEXT_BY"));
        if let Some(at) = by.as_ref().and_then(|b| b.strip_prefix('#')).and_then(|n| tags.iter().position(|t| t == n)) {
            tags[..=at].rotate_right(1);
        }
        let stopped = by.as_deref() == Some("typed") || typed.is_some() && org::drawer_value(body, "BUILT").as_deref() != Some(&hash(&b.content));
        Some(BuiltRow { tags, typed: typed.unwrap_or_else(|| b.content.clone()), stopped })
    }

    /// A row's build, or `None` when no tag builds it now.
    fn of(&self, key: Key) -> Option<Build> {
        let row = self.row(key).filter(|r| !r.stopped)?;
        if let Some(b) = self.done.borrow().get(&key) {
            return Some(b.clone());
        }
        let again = self.open.borrow().iter().position(|k| *k == key);
        if let Some(at) = again {
            self.looped.borrow_mut().extend(&self.open.borrow()[at..]);
            return Some(Build::Failed(Fail::Cycle));
        }
        self.open.borrow_mut().push(key);
        let mut b = stacker::maybe_grow(128 << 10, 2 << 20, || self.build(key, &row.tags[0], &row.typed));
        self.open.borrow_mut().pop();
        if self.looped.borrow().contains(&key) {
            b = Build::Failed(Fail::Cycle);
        }
        self.done.borrow_mut().insert(key, b.clone());
        Some(b)
    }

    fn build(&self, key: Key, tag: &str, typed: &str) -> Build {
        let Some(Some(body)) = self.tags.get(tag) else { return Build::Failed(Fail::Parse) };
        if reads_beyond(body, &[]) {
            return Build::Failed(Fail::Beyond);
        }
        let run = |typed: String| {
            let world = Own { builds: self, this: key, typed, read: Cell::new(false), refused: Cell::new(false) };
            // An empty result is an empty text here, not a nought.
            let v = Eval::text(&world, body).one();
            let v = if world.refused.get() { Fail::Beyond.into() } else { v };
            (v, world.read.get())
        };
        let plain = inline::plain(typed);
        let (value, read) = run(plain.clone());
        let said = match value {
            Value::Fail(f) => return Build::Failed(f),
            v => v.show(),
        };
        let raw = as_heading(&said);
        let said = inline::plain(&raw);
        let around = read.then(|| run(MARK.into()).0).filter(|v| !matches!(v, Value::Fail(_))).and_then(|v| {
            let marked = v.show();
            let (a, b) = marked.split_once(MARK).filter(|(_, b)| !b.contains(MARK))?;
            (format!("{a}{plain}{b}") == said).then(|| (a.to_string(), b.to_string()))
        });
        Build::Text { raw, around, typed: read }
    }
}

/// What a settle writes on a row.
struct Plan {
    key: Key,
    text: Option<String>,
    lines: [Option<String>; 3],
}

impl Workspace {
    /// The row under a tag that holds its formula.
    pub fn tag_formula(&self, tag: Key) -> Option<Key> {
        self.node(tag).children.iter().copied().find(|k| self.block(*k).kind.as_deref() == Some("formula"))
    }

    /// Whether a row is the formula that builds the text of a tag's rows.
    pub fn is_tag_formula(&self, key: Key) -> bool {
        self.node(key).parent.is_some_and(|t| self.setting(t, "TEXT_BY").as_deref() == Some("formula") && self.under(t, "tags.org") && self.tag_formula(t) == Some(key))
    }

    /// Whether a formula is worked out for each node with a tag or a property, and has no value of its own.
    pub fn is_for_nodes(&self, key: Key) -> bool {
        self.is_tag_formula(key) || self.node(key).parent.is_some_and(|d| self.under(d, "properties.org") && self.tag_formula(d) == Some(key))
    }

    fn under(&self, key: Key, file: &str) -> bool {
        self.node(key).parent.is_some_and(|r| self.path_of(r) == Some(file))
    }

    /// What a tag's formula builds for the last edited row that has the tag, to show beside the formula.
    pub fn build_shown(&self, formula: Key) -> Option<Build> {
        let tag = self.node(formula).parent.filter(|_| self.is_tag_formula(formula))?;
        let mut rows = self.tagged(&self.title(tag));
        self.newest_first(&mut rows);
        rows.into_iter().filter(|k| self.built_row(*k).is_some_and(|b| !b.stopped)).find_map(|k| self.build_of(k))
    }

    /// Whether any tag builds text, or did since the workspace was opened.
    fn builds_text(&self) -> bool {
        if !self.builds.get() {
            let is = self.root("tags.org").is_some_and(|r| self.node(r).children.iter().any(|k| self.node(*k).body.contains(":TEXT_BY:")));
            self.builds.set(is);
        }
        self.builds.get()
    }

    /// The row as a tag builds it, stopped or not.
    pub fn built_row(&self, key: Key) -> Option<BuiltRow> {
        if self.block(key).tags.is_empty() || !self.builds_text() { None } else { Builds::new(self).row(key) }
    }

    /// What the formula of a row's tag gives it now.
    pub fn build_of(&self, key: Key) -> Option<Build> {
        if self.block(key).tags.is_empty() || !self.builds_text() { None } else { Builds::new(self).of(key) }
    }

    /// The text to edit in a row: what was typed where a tag builds it.
    pub fn typed_text(&self, key: Key) -> String {
        self.built_row(key).filter(|r| !r.stopped).map_or_else(|| self.block(key).content.clone(), |r| r.typed)
    }

    /// Sets a row's text; in one a tag builds, the typed text, and builds it.
    pub fn set_text(&mut self, key: Key, raw: &str) {
        if self.built_row(key).is_none_or(|r| r.stopped) {
            return self.write_text(key, raw);
        }
        let raw = raw.trim();
        if self.typed_text(key) != raw {
            // The hash stays the heading's, so that the row goes on being built.
            let now = hash(&self.block(key).content);
            self.set_setting(key, "TEXT", Some(raw));
            self.set_setting(key, "BUILT", Some(&now));
        }
        self.settle_built(Some(key));
    }

    /// Has a tag build its rows' text from a formula, `=THIS` to start with, or gives them back what was typed.
    pub fn toggle_built(&mut self, tag: &str) {
        let key = self.ensure_tag(tag);
        let on = self.setting(key, "TEXT_BY").as_deref() == Some("formula");
        self.builds.set(true);
        self.set_setting(key, "TEXT_BY", (!on).then_some("formula"));
        if !on && self.tag_formula(key).is_none() {
            let row = self.insert(key, usize::MAX, "=THIS");
            self.set_setting(row, "KIND", Some("formula"));
        }
        self.settle_built(None);
    }

    /// Builds a row again whose heading was written outside Aleph.
    pub fn build_again(&mut self, key: Key) {
        if self.built_row(key).is_some_and(|r| r.stopped) {
            let now = hash(&self.block(key).content);
            self.set_setting(key, "TEXT_BY", None);
            if org::drawer_value(&self.node(key).body, "TEXT").is_some() {
                self.set_setting(key, "BUILT", Some(&now));
            }
            self.settle_built(Some(key));
        }
    }

    /// Writes what the formulas give, on one row or on every one, and gives a
    /// row no tag builds any more the text that was typed.
    pub fn settle_built(&mut self, only: Option<Key>) {
        if !self.builds_text() {
            return;
        }
        let builds = Builds::new(self);
        let mut plans = vec![];
        for key in only.map_or_else(|| self.keys().collect(), |k| vec![k]) {
            let n = self.node(key);
            // Text a tag typed as Org does (`:tag:`) is no tag until it is read again.
            let had = !self.is_file(key) && n.parent != self.root("tags.org") && n.body.contains(":TEXT");
            if self.block(key).tags.is_empty() && !had {
                continue;
            }
            let row = builds.row(key);
            if row.is_none() && !had {
                continue;
            }
            let content = &self.block(key).content;
            let old = |name: &str| org::drawer_value(&n.body, name);
            let plan = match row {
                None if self.is_trashed(key) => continue,
                None => Plan { key, text: old("TEXT").filter(|_| old("TEXT_BY").as_deref() != Some("typed") && old("BUILT").is_some()), lines: [None, None, None] },
                Some(r) => {
                    let text = match builds.of(key) {
                        Some(Build::Text { raw, .. }) if raw != *content => Some(raw),
                        _ => None,
                    };
                    let heading = text.as_ref().unwrap_or(content);
                    let by = if r.stopped { Some("typed".to_string()) } else { (r.tags.len() > 1).then(|| format!("#{}", r.tags[0])) };
                    let typed = (r.typed != *heading).then(|| r.typed.clone());
                    let built = typed.as_ref().filter(|_| !r.stopped).map(|_| hash(heading));
                    Plan { key, text, lines: [by, typed, built] }
                }
            };
            plans.push(plan);
        }
        drop(builds);
        for p in plans {
            if let Some(t) = &p.text {
                self.write_text(p.key, t);
            }
            for (name, v) in ["TEXT_BY", "TEXT", "BUILT"].into_iter().zip(p.lines) {
                if org::drawer_value(&self.node(p.key).body, name) != v {
                    self.set_setting(p.key, name, v.as_deref());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_reads_back_as_the_text_and_holds_no_link() {
        for s in ["a *b* c", "=x= and ~y~", "Kickoff \u{2014} Ada Brook · 16 Oct"] {
            assert_eq!(inline::plain(&as_heading(s)), s);
        }
        assert_eq!(as_heading("one\ntwo"), "one two");
        assert!(inline::node_ids(&as_heading("see [[id:x][Ada]]")).next().is_none());
    }
}
