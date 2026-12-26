//! A tag under another name or gone into another, and what a node's page
//! lists of the nodes that name it: under a heading their field gives, or
//! as an unlinked mention. After Aleph's `tag-replace.ts`,
//! `tag-field-settings.ts` and `unlinked-mentions.ts`.

use crate::doc::{Key, Workspace};
use crate::fields::FieldDef;
use crate::search::{self, fold};
use crate::{formula, inline};
use serde_json::Value;
use std::collections::HashSet;
use unicode_normalization::char::is_combining_mark;

/// The words of a line, a quoted run being one, with `\` before a quote in it.
fn quoted(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut word = String::new();
        if c == '"' {
            while let Some(c) = chars.next().filter(|c| *c != '"') {
                word.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
            }
        } else {
            word.push(c);
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                word.push(c);
            }
        }
        out.push(word);
    }
    out
}

/// What a field's `:INVERSE_FOR:` or `:PART_OF_FOR:` line says of each tag.
pub(crate) fn per_tag(line: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut words = quoted(line).into_iter();
    while let Some(w) = words.next() {
        if let Some(tag) = w.strip_prefix('#').filter(|t| !t.is_empty())
            && let Some(v) = words.next()
        {
            out.push((tag.to_string(), v));
        }
    }
    out
}

/// Names `next` where a query names the tag `old`, once. Whether it did.
fn retag(q: &mut Value, old: &str, next: &str) -> bool {
    match q {
        Value::Array(a) => a.iter_mut().fold(false, |did, v| retag(v, old, next) || did),
        Value::Object(m) => {
            if m.get("kind").is_some_and(|k| k == "tag")
                && let Some(Value::Array(tags)) = m.get_mut("tags")
            {
                if !tags.iter().any(|t| t == old) {
                    return false;
                }
                let mut had = HashSet::new();
                tags.iter_mut().filter(|t| **t == old).for_each(|t| *t = next.into());
                tags.retain(|t| had.insert(t.to_string()));
                return true;
            }
            m.values_mut().fold(false, |did, v| retag(v, old, next) || did)
        }
        _ => false,
    }
}

/// `text` with each link to `old` one to `to`, under `label`.
fn relinked(text: &str, old: &str, to: &str, label: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        if let Some(l) = inline::link_at(text, i) {
            match &l.target {
                inline::Target::Node(id) if id == old => out += &inline::node_link(to, label),
                _ => out += &text[i..l.end],
            }
            i = l.end;
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The words of a text, folded, each with where it stands. A link, an
/// address and a formula hold none.
fn words_at(text: &str) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = vec![];
    let formulas = formula::world::spans(text);
    let mut i = 0;
    let mut open = false;
    while let Some(c) = text[i..].chars().next() {
        let past = inline::link_at(text, i).map(|l| l.end).or_else(|| formulas.iter().find(|s| s.0 == i).map(|s| s.1)).or_else(|| (!open).then(|| address(text, i)).flatten());
        if let Some(end) = past {
            (i, open) = (end, false);
            continue;
        }
        let end = i + c.len_utf8();
        if c.is_alphanumeric() || (open && is_combining_mark(c)) {
            match out.last_mut().filter(|_| open) {
                Some(w) => w.2 = end,
                None => out.push((String::new(), i, end)),
            }
            open = true;
        } else {
            open = false;
        }
        i = end;
    }
    out.iter_mut().for_each(|w| w.0 = fold(&text[w.1..w.2]));
    out
}

/// Where a bare address that starts at `i` ends.
fn address(text: &str, i: usize) -> Option<usize> {
    let rest = &text[i..];
    let is = |p: &str| rest.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    (is("http://") || is("https://") || is("www.")).then(|| i + rest.find(char::is_whitespace).unwrap_or(rest.len()))
}

/// The first run of `words` that is one of `names`, the longer where two start at one place.
fn run_of(words: &[(String, usize, usize)], names: &[Vec<String>]) -> Option<(usize, usize)> {
    (0..words.len()).find_map(|i| {
        let n = names.iter().filter(|n| i + n.len() <= words.len() && n.iter().zip(&words[i..]).all(|(a, b)| *a == b.0)).map(Vec::len).max()?;
        Some((words[i].1, words[i + n - 1].2))
    })
}

impl Workspace {
    /// Names a tag otherwise wherever a query, a field's setting or a template's copy names it.
    fn retag_all(&mut self, old: &str, next: &str) {
        for k in self.keys().collect::<Vec<_>>() {
            for name in ["QUERY", "FILTER_QUERY"] {
                if let Some(q) = self.setting(k, name).filter(|q| q.contains(old))
                    && let Ok(mut q) = serde_json::from_str::<Value>(&q)
                    && retag(&mut q, old, next)
                {
                    self.set_setting(k, name, Some(&q.to_string()));
                }
            }
        }
    }

    /// A field's settings for a tag, kept under its new name or dropped.
    fn retag_fields(&mut self, old: &str, next: Option<&str>) {
        for d in self.definitions() {
            for name in ["INVERSE_FOR", "PART_OF_FOR"] {
                let Some(mut all) = self.setting(d.key, name).map(|l| per_tag(&l)).filter(|a| a.iter().any(|(t, _)| t == old)) else { continue };
                match next {
                    Some(n) => all.iter_mut().filter(|a| a.0 == old).for_each(|a| a.0 = n.to_string()),
                    None => all.retain(|a| a.0 != old),
                }
                let line: Vec<String> = all.iter().map(|(t, v)| if name == "PART_OF_FOR" { format!("#{t} {v}") } else { format!("#{t} \"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"")) }).collect();
                self.set_setting(d.key, name, (!line.is_empty()).then(|| line.join(" ")).as_deref());
            }
        }
    }

    fn copies_of(&self, tag: &str) -> Vec<Key> {
        self.keys().filter(|k| self.node(*k).body.contains(":TEMPLATE_TAG:") && self.setting(*k, "TEMPLATE_TAG").as_deref() == Some(tag)).collect()
    }

    /// What names a tag beside the nodes that carry it, when it takes another name.
    pub(crate) fn follow_tag(&mut self, old: &str, next: &str) {
        self.retag_all(old, next);
        self.retag_fields(old, Some(next));
        for k in self.copies_of(old) {
            self.set_setting(k, "TEMPLATE_TAG", Some(next));
        }
    }

    /// Replaces a tag with another, made when it's new: what carries it, asks
    /// for it, extends it or links to it takes the other, and it goes to the
    /// Trash. A copy of its template goes too, unless it was written in.
    pub fn replace_tag(&mut self, old: &str, next: &str) -> bool {
        let next = Self::tag_name(next);
        let Some(was) = self.tag_node(old).filter(|_| !next.is_empty() && next != old) else { return false };
        let to = self.ensure_tag(&next);
        let (was_id, to_id) = (self.ensure_id(was), self.ensure_id(to));

        let copies: HashSet<Key> = self.copies_of(old).into_iter().collect();
        let tops: Vec<Key> = copies.iter().copied().filter(|k| self.node(*k).parent.is_none_or(|p| !copies.contains(&p))).collect();
        let (gone, kept): (Vec<Key>, Vec<Key>) = tops.into_iter().partition(|k| self.is_as_copied(*k, &copies));

        for k in self.keys().filter(|k| self.block(*k).tags.iter().any(|t| t == old)).collect::<Vec<_>>() {
            self.add_tag(k, &next);
            self.remove_tag(k, old);
        }
        gone.into_iter().for_each(|k| self.delete(k));
        for top in kept {
            let mut open = vec![top];
            while let Some(k) = open.pop().filter(|k| copies.contains(k)) {
                self.set_setting(k, "TEMPLATE_TAG", None);
                self.set_setting(k, "TEMPLATE_SOURCE", None);
                open.extend(self.node(k).children.iter().copied().filter(|c| copies.contains(c)));
            }
        }
        self.retag_all(old, &next);
        self.retag_fields(old, None);

        for t in self.root("tags.org").map(|r| self.node(r).children.clone()).unwrap_or_default() {
            let name = self.block(t).content.clone();
            let extends: Vec<String> = self.repeated(t, "EXTENDS").iter().flat_map(|e| e.split_whitespace()).map(str::to_string).collect();
            if extends.iter().any(|e| e == old) {
                let keeps = name != next && !self.lineage(&next).contains(&name);
                let mut now: Vec<String> = vec![];
                for e in extends {
                    let e = if e == old { next.clone() } else { e };
                    if (e != next || keeps) && !now.contains(&e) {
                        now.push(e);
                    }
                }
                self.set_setting(t, "EXTENDS", (!now.is_empty()).then(|| now.join(" ")).as_deref());
            }
            if self.setting(t, "CHILDREN").as_deref() == Some(old) && t != was {
                self.set_setting(t, "CHILDREN", Some(&next));
            }
        }

        for k in self.mentions(was) {
            let (text, note) = (self.block(k).content.clone(), self.block(k).note.clone());
            let now = relinked(&text, &was_id, &to_id, &next);
            if now != text {
                self.set_text(k, &now);
            }
            let now = relinked(&note, &was_id, &to_id, &next);
            if now != note {
                self.set_note(k, &now);
            }
            for f in self.own_fields(k) {
                let now: Vec<String> = f.values.iter().map(|v| relinked(v, &was_id, &to_id, &next)).collect();
                if now != f.values {
                    self.set_field(k, f.def.as_deref().unwrap_or(&f.name), &now);
                }
            }
        }

        // What Aleph uses it for goes with it.
        for name in ["CLIPPINGS", "ALEPH_ROLE"] {
            if let Some(v) = self.setting(was, name) {
                self.set_setting(was, name, None);
                self.set_setting(to, name, Some(&v));
            }
        }
        if let Some(child) = self.setting(was, "CHILDREN").filter(|c| *c != next && self.setting(to, "CHILDREN").is_none()) {
            self.set_setting(to, "CHILDREN", Some(&child));
        }
        self.delete(was);
        true
    }

    /// Whether a copy of a template's row still says what the template does, with nothing written under it.
    fn is_as_copied(&self, key: Key, copies: &HashSet<Key>) -> bool {
        let b = self.block(key);
        let same = self.setting(key, "TEMPLATE_SOURCE").and_then(|id| self.find(&id)).is_some_and(|s| self.block(s).content == b.content);
        same && b.note.is_empty() && self.places(key).is_empty() && self.own_fields(key).is_empty() && self.node(key).children.iter().all(|c| copies.contains(c) && self.is_as_copied(*c, copies))
    }

    // --- what names a node ---------------------------------------------------------

    /// The heading a holder is listed under on its value's page: the one its
    /// tag gives the field, else the field's own; none leaves it a mention.
    pub(crate) fn heading_for(&self, holder: Key, d: &FieldDef) -> Option<String> {
        let (mut name, mut part) = (d.inverse.clone(), d.part_of);
        if !d.inverse_for.is_empty() || !d.part_of_for.is_empty() {
            let mut tags = self.block(holder).tags.clone();
            tags.sort();
            if let Some(t) = tags.iter().find(|t| self.tag_fields(t).contains(&d.id)) {
                if let Some((_, n)) = d.inverse_for.iter().find(|(x, _)| x == t) {
                    name = Some(n.clone());
                }
                if let Some((_, p)) = d.part_of_for.iter().find(|(x, _)| x == t) {
                    part = *p;
                }
            }
        }
        name.filter(|n| !n.is_empty()).or_else(|| part.then(|| "Parts".to_string()))
    }

    /// The nodes that hold a node as a field's value, under the headings the
    /// fields give, and the other nodes that mention it.
    pub fn referring(&self, key: Key) -> (Vec<(String, Vec<Key>)>, Vec<Key>) {
        let mut mentions = self.mentions(key);
        let mut out: Vec<(String, Vec<Key>)> = vec![];
        let Some(id) = self.id(key).map(str::to_string) else { return (out, mentions) };
        let held = self.held_as_value(key);
        if held.is_empty() {
            return (out, mentions);
        }
        let defs = self.definitions();
        for (holder, field) in held {
            let Some(d) = defs.iter().find(|d| d.id == field) else { continue };
            // Beside other words a link only mentions the node.
            let whole = self.own_fields_in(holder, &defs).iter().filter(|f| f.def.as_ref() == Some(&d.id)).any(|f| {
                f.values.iter().any(|v| inline::link_at(v.trim(), 0).is_some_and(|l| l.end == v.trim().len() && l.target == inline::Target::Node(id.clone())))
            });
            let Some(name) = self.heading_for(holder, d).filter(|_| whole) else { continue };
            let list = match out.iter().position(|o| o.0 == name) {
                Some(i) => &mut out[i].1,
                None => {
                    out.push((name, vec![]));
                    &mut out.last_mut().expect("the one just made").1
                }
            };
            if !list.contains(&holder) {
                list.push(holder);
            }
            // Its text may still mention the node.
            let b = self.block(holder);
            if !inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).any(|i| i == id) {
                mentions.retain(|k| *k != holder);
            }
        }
        out.iter_mut().for_each(|(_, l)| self.newest_first(l));
        (out, mentions)
    }

    /// A node's names as a text would say them, each its words.
    fn said_names(&self, key: Key) -> Vec<Vec<String>> {
        [self.title(key)].into_iter().chain(self.other_names(key)).filter(|n| n.trim().len() >= 4).map(|n| words_at(&n).into_iter().map(|w| w.0).collect::<Vec<_>>()).filter(|n| !n.is_empty()).collect()
    }

    /// The nodes whose text says a node's name with no link to it, the last edited first.
    pub fn unlinked(&self, key: Key) -> Vec<Key> {
        let schema = |k: Key| matches!(self.path_of(self.root_of(k)), Some("tags.org" | "properties.org"));
        if self.is_file(key) || schema(key) || search::is_day(self, key) {
            return vec![];
        }
        let names = self.said_names(key);
        if names.is_empty() {
            return vec![];
        }
        let id = self.id(key).unwrap_or("\n");
        let mut out: Vec<Key> = self
            .keys()
            .filter(|k| {
                let b = self.block(*k);
                // Most texts hold no name's longest word, which is told at once.
                *k != key && !b.is_code() && b.placement.is_none() && !b.content.is_empty() && {
                    let folded = fold(&b.content);
                    names.iter().any(|n| n.iter().all(|w| folded.contains(w.as_str())))
                }
            })
            .filter(|k| !inline::node_ids(&self.block(*k).content).any(|i| i == id) && search::is_listed(self, *k) && !schema(*k))
            // In a row a tag builds, only what was typed can take a link.
            .filter(|k| run_of(&words_at(&self.typed_text(*k)), &names).is_some())
            .collect();
        self.newest_first(&mut out);
        out
    }

    /// Makes a link of the first place a row says a node's name. Whether it does.
    pub fn link_mention(&mut self, row: Key, to: Key) -> bool {
        let text = self.typed_text(row);
        let Some((from, end)) = run_of(&words_at(&text), &self.said_names(to)) else { return false };
        let id = self.ensure_id(to);
        self.set_text(row, &format!("{}{}{}", &text[..from], inline::node_link(&id, &text[from..end]), &text[end..]));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_each_tags_setting() {
        let of = |s: &str| per_tag(s).into_iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join(" ");
        assert_eq!(of(r#"#reunião "As reuniões" #nota "" x #a "say \"hi\"" #b"#), r#"reunião=As reuniões nota= a=say "hi""#);
        assert_eq!(of("#x nil #y t"), "x=nil y=t");
    }

    #[test]
    fn words_stand_outside_links_addresses_and_formulas() {
        let w: Vec<String> = words_at("Ácme - Web [[id:x][Acme Web]] https://acme.web/x {=ACME} nai\u{308}ve").into_iter().map(|w| w.0).collect();
        assert_eq!(w, ["acme", "web", "naive"]);
    }
}
