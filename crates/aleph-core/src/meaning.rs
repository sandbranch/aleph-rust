//! What an embedding model reads of each node, and what the nearest nodes it
//! names are good for: a search by meaning, and a page's related nodes. The
//! model itself is the caller's (`aleph-meaning`); the rules are Aleph's
//! (`services/semantic-documents.ts`, `services/related.ts`).

use crate::doc::{Key, Workspace};
use crate::{dates, inline};
use std::collections::{BTreeSet, HashMap, HashSet};

/// How near is near. Aleph's number is 0.88, for its own model; at 0.55 this
/// one lets as many strangers through, and more of what belongs together
/// (`models/README.md` has how that was measured).
pub const NEAR: f32 = 0.55;
/// Aleph's numbers (`packages/shared/src/types/related.ts`).
const LISTED: usize = 5;
const LEAST: usize = 12;

/// What was asked of a model and what it answered: a search asks by naming its
/// text, and finds nothing until the caller has put the answer here.
#[derive(Default)]
pub struct Answers {
    /// A text's nearest nodes, the nearest first.
    pub found: HashMap<String, Vec<(Key, f32)>>,
    pub asked: BTreeSet<String>,
}

fn letters(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
}

impl Workspace {
    fn said(&self, key: Key) -> (String, String) {
        let b = self.block(key);
        let head = if b.is_code() { b.content.clone() } else { inline::plain(&b.content) };
        (head.trim().to_string(), b.note.trim().to_string())
    }

    /// The rows above a node, where it was first put. A tagged node, and one some
    /// field holds, is filed in the Library, and there nothing is above it.
    fn above(&self, key: Key) -> Vec<Key> {
        let order = |k: &Key| match self.path_of(self.root_of(*k)).unwrap_or("") {
            "home.org" => 0,
            p if p.starts_with("calendar") => 1,
            _ => 2,
        };
        let at = std::iter::once(key).chain(self.places(key)).min_by_key(order).unwrap_or(key);
        let filed = self.in_library(key) && self.node(key).parent.is_some_and(|p| self.is_file(p));
        if filed || self.id(key).is_some_and(|id| self.is_value(id)) || self.held_by_field(at) {
            return vec![];
        }
        let path: Vec<Key> = self.path_to(at).into_iter().filter(|k| !self.is_file(*k)).collect();
        // Under a field's value, the value is the top.
        let top = path.iter().rposition(|k| self.held_by_field(*k)).unwrap_or(0);
        path[top..].to_vec()
    }

    /// Whether a heading is a field's value, standing right under the field.
    pub(crate) fn held_by_field(&self, key: Key) -> bool {
        let kind = |k: Option<Key>| k.and_then(|k| Some((k, self.node(k).parent?)));
        kind(self.node(key).parent).is_some_and(|(_, p)| self.block(p).kind.as_deref() == Some("properties"))
    }

    fn value_words(&self, value: &str) -> String {
        let whole = value.starts_with("[[id:") && value.matches("[[").count() == 1 && value.ends_with("]]");
        match inline::node_ids(value).next().and_then(|id| self.find(&id)).filter(|_| whole) {
            Some(k) => inline::plain(&self.block(k).content),
            None => inline::plain(value),
        }
    }

    /// The text a model reads of a node: where it is, what it says, its tags
    /// and its fields. `None` for what is no node of its own, or says nothing.
    pub fn meaning_text(&self, key: Key, defs: &[crate::fields::FieldDef]) -> Option<String> {
        let n = self.node(key);
        let b = self.block(key);
        n.parent?;
        let root = self.path_of(self.root_of(key))?;
        if self.is_trashed(key) || b.id.is_none() || b.placement.is_some() || matches!(root, "tags.org" | "properties.org" | "favorites.org") {
            return None;
        }
        if dates::read_day(&b.content).is_some() || matches!(b.kind.as_deref(), Some("fields" | "template" | "options" | "properties")) {
            return None;
        }
        // A field's value is read with its holder, unless it is a node of its own:
        // one with something in it, or that stands in a list too.
        let value = self.in_properties(key) && self.held_by_field(key);
        if value && n.children.is_empty() && b.note.is_empty() && self.places(key).is_empty() {
            return None;
        }
        let (head, note) = self.said(key);
        if !letters(&head) && !letters(&note) {
            return None;
        }
        let mut fields = self.own_fields_in(key, defs);
        fields.sort_by(|a, b| a.name.cmp(&b.name));
        let bare = note.is_empty() && b.tags.is_empty() && fields.is_empty() && self.rows(key).next().is_some();
        if bare && head.split_whitespace().count() <= 2 {
            return None;
        }
        // The two rows above it, the nearer last. A file is no row.
        let mut above = self.above(key);
        if above.len() > 2 {
            above.drain(..above.len() - 2);
        }
        let path: Vec<String> = above.into_iter().map(|k| dates::read_day(&self.block(k).content).map_or_else(|| self.title(k), dates::day_label)).filter(|t| !t.trim().is_empty()).collect();
        let mut lines = vec![];
        if !path.is_empty() {
            lines.push(path.join(" › "));
        }
        lines.push(head);
        if !note.is_empty() {
            lines.push(note);
        }
        if !b.tags.is_empty() {
            lines.push(b.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
        }
        for f in fields {
            let values: Vec<String> = f.values.iter().map(|v| self.value_words(v)).filter(|v| !v.trim().is_empty()).collect();
            if !values.is_empty() {
                lines.push(format!("{}: {}", f.name, values.join(", ")));
            }
        }
        Some(lines.join("\n"))
    }

    /// The nodes under one, a level a list, three down: a page's vector takes
    /// some of theirs, half as much each level.
    pub fn levels(&self, key: Key) -> Vec<Vec<Key>> {
        let mut seen = HashSet::from([key]);
        let mut out = vec![];
        let mut now = vec![key];
        for _ in 0..3 {
            now = now.iter().flat_map(|k| self.rows(*k).map(|r| self.shown(r)).collect::<Vec<_>>()).filter(|k| seen.insert(*k)).collect();
            if now.is_empty() {
                break;
            }
            out.push(now.clone());
        }
        out
    }

    /// Whether a page says enough to have related nodes: a few words are near everything.
    pub fn has_related(&self, key: Key) -> bool {
        if self.is_file(key) || dates::read_day(&self.block(key).content).is_some() {
            return false;
        }
        let long: usize = std::iter::once(key).chain(self.levels(key).into_iter().flatten()).map(|k| self.said(k)).map(|(a, b)| a.chars().count() + b.chars().count()).sum();
        long >= 48
    }

    /// Whether a node says enough to be offered for its meaning, whatever asks.
    pub fn is_suggestible(&self, key: Key) -> bool {
        let text = self.block(key).content.trim();
        let only_link = inline::link_at(text, 0).is_some_and(|l| l.end == text.len());
        !self.is_file(key) && dates::read_day(text).is_none() && !only_link && inline::plain(text).trim().chars().count() >= LEAST
    }

    /// Of the nodes nearest a page, those nothing ties to it yet. A row of a
    /// tagged node stands for that node, and of two inside each other the
    /// nearer is kept.
    pub fn related(&self, page: Key, near: &[(Key, f32)]) -> Vec<Key> {
        let mut tied: HashSet<Key> = self.subtree(page).into_iter().map(|k| self.shown(k)).collect();
        let mut links = vec![];
        for k in self.subtree(page) {
            let b = self.block(k);
            links.extend(inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).chain(b.properties.iter().flat_map(|p| inline::node_ids(&p.1).collect::<Vec<_>>())));
        }
        tied.extend(links.iter().filter_map(|id| self.find(id)));
        tied.extend(self.mentions(page).into_iter().flat_map(|k| self.path_to(k).into_iter().filter(|p| !self.is_file(*p)).chain([k])));
        for place in self.places(page).into_iter().chain([page]) {
            tied.extend(self.path_to(place));
            // What stands beside it in a list; the Library's list is only a filing.
            if let Some(p) = self.node(place).parent.filter(|_| place != page || !self.in_library(page)) {
                tied.extend(self.rows(p).map(|k| self.shown(k)));
            }
        }
        let mut out: Vec<Key> = vec![];
        for (k, score) in near {
            if *score < NEAR || out.len() == LISTED {
                break;
            }
            if self.get(*k).is_none() || tied.contains(k) {
                continue;
            }
            let path = self.path_to(*k);
            let k = std::iter::once(*k).chain(path.into_iter().rev()).find(|a| !self.block(*a).tags.is_empty()).unwrap_or(*k);
            let (head, note) = self.said(k);
            let only_file = self.block(k).content.starts_with("[[file:");
            let inside = |a: Key, b: Key| self.path_to(a).contains(&b);
            if tied.contains(&k) || only_file || head.chars().count() + note.chars().count() < LEAST || out.iter().any(|o| *o == k || inside(*o, k) || inside(k, *o)) {
                continue;
            }
            out.push(k);
        }
        out
    }
}
