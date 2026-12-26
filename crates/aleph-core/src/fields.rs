//! Fields and tags: what `properties.org` and `tags.org` declare, the values
//! a node holds, and what carrying a tag does to it.
//!
//! A node's values are written as its Properties outline, the form Aleph
//! writes (`packages/org/src/properties-outline.ts`). Values on drawer lines,
//! the older form and the one typed in Emacs, are read too, and move to the
//! outline when that field is edited here.

use crate::doc::{Key, Workspace};
use crate::org::Task;
use crate::{dates, inline, org, when};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValuesMode {
    #[default]
    Freeform,
    Fixed,
    Nodes,
}

/// A field as `properties.org` defines it.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDef {
    pub key: Key,
    pub id: String,
    pub name: String,
    /// `free`, `number`, `date`, `checkbox`, `url`...
    pub kind: String,
    pub multi: bool,
    pub values: ValuesMode,
    pub default: Option<String>,
    pub set_by: Option<String>,
    pub inverse: Option<String>,
    pub part_of: bool,
    /// The tags that say themselves whether it is a part-of field.
    pub part_of_for: Vec<(String, bool)>,
    /// The tags that say themselves what heading their nodes are listed under.
    pub inverse_for: Vec<(String, String)>,
}

/// What a tag says of the tasks it makes.
#[derive(Clone, Debug, PartialEq)]
struct TagTask {
    /// The field that follows the box, with the options for ticked and not.
    field: Option<String>,
    done: Option<String>,
    todo: Option<String>,
}

/// One field of a node as its page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The definition's id, or `None` for a key no definition names.
    pub def: Option<String>,
    pub name: String,
    /// Each value's text as the file holds it: plain, a date, or a link.
    pub values: Vec<String>,
}

/// A name as a drawer key (`slugifyPropertyName`).
pub fn slug(name: &str) -> Option<String> {
    let mut out = String::new();
    for ch in name.trim().chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') && (!c.is_ascii() || c.is_ascii_punctuation() || c.is_whitespace()) {
            out.push('_');
        }
    }
    let out = out.trim_end_matches('_');
    (!out.is_empty()).then(|| out.to_string())
}

/// A drawer line's values: a run of links is one value each, any other text one value.
pub fn split_values(raw: &str) -> Vec<String> {
    let s = raw.trim();
    let mut out = vec![];
    let mut rest = s;
    while !rest.is_empty() {
        let end = rest.strip_prefix("[[id:").and_then(|r| {
            let id = r.find(']')?;
            r[id + 1..].starts_with('[').then_some(())?;
            Some(5 + id + r[id..].find("]]")? + 2)
        });
        let Some(end) = end else { return if s.is_empty() { vec![] } else { vec![s.to_string()] } };
        out.push(rest[..end].to_string());
        rest = rest[end..].trim_start();
    }
    out
}

impl Workspace {
    pub fn definitions(&self) -> Vec<FieldDef> {
        let Some(root) = self.root("properties.org") else { return vec![] };
        self.node(root)
            .children
            .iter()
            .filter_map(|k| {
                let b = self.block(*k);
                let set = |key: &str| self.setting(*k, key);
                Some(FieldDef {
                    key: *k,
                    id: b.id.clone()?,
                    name: inline::plain(&b.content),
                    kind: set("TYPE").unwrap_or_else(|| "free".into()),
                    multi: set("MULTI").as_deref() != Some("false"),
                    values: match set("VALUES").as_deref() {
                        Some("fixed") => ValuesMode::Fixed,
                        Some("nodes") => ValuesMode::Nodes,
                        _ => ValuesMode::Freeform,
                    },
                    default: set("DEFAULT"),
                    set_by: set("SET_BY"),
                    inverse: set("INVERSE"),
                    part_of: set("PART_OF").as_deref() == Some("t"),
                    part_of_for: crate::tags::per_tag(&set("PART_OF_FOR").unwrap_or_default()).into_iter().filter(|(_, v)| v == "t" || v == "nil").map(|(t, v)| (t, v == "t")).collect(),
                    inverse_for: crate::tags::per_tag(&set("INVERSE_FOR").unwrap_or_default()),
                })
            })
            .collect()
    }

    pub fn definition(&self, id: &str) -> Option<FieldDef> {
        self.definitions().into_iter().find(|d| d.id == id)
    }

    /// The definition a drawer key names (`resolveDrawerKey`).
    pub fn resolve_key<'a>(&self, key: &str, defs: &'a [FieldDef]) -> Option<&'a FieldDef> {
        if let Some(id) = key.strip_prefix("prop@") {
            return defs.iter().find(|d| d.id == id);
        }
        let (name, prefix) = key.rsplit_once('@').unwrap_or((key, ""));
        let mut named = defs.iter().filter(|d| slug(&d.name).as_deref() == Some(name));
        if !prefix.is_empty() {
            return named.find(|d| d.id.starts_with(prefix));
        }
        let first = named.next()?;
        named.next().is_none().then_some(first)
    }

    /// The options of a field whose values are fixed, or that keeps a list.
    pub fn options(&self, def: &FieldDef) -> Vec<Key> {
        self.held(def.key, "options").map(|k| self.rows(k).collect()).unwrap_or_default()
    }

    /// The child a node keeps its fields, template, options or properties in.
    pub(crate) fn held(&self, key: Key, kind: &str) -> Option<Key> {
        self.node(key).children.iter().copied().find(|k| {
            let b = self.block(*k);
            b.kind.as_deref() == Some(kind) && (kind != "properties" || b.id.is_none())
        })
    }

    /// The definition a property heading names, or the name it has with none.
    pub(crate) fn heading_field(&self, key: Key, defs: &[FieldDef]) -> (Option<String>, String) {
        let b = self.block(key);
        let id = self.setting(key, "PROPERTY").or_else(|| b.placement.clone());
        let def = match &id {
            Some(id) => defs.iter().find(|d| d.id == *id),
            None => self.resolve_key(b.content.trim(), defs),
        };
        match def {
            Some(d) => (Some(d.id.clone()), d.name.clone()),
            None => (None, inline::plain(&b.content)),
        }
    }

    pub(crate) fn value_text(&self, key: Key) -> String {
        let b = self.block(key);
        match (&b.id, b.placement.is_some()) {
            (Some(id), _) if !self.node(key).children.is_empty() => inline::node_link(id, &inline::plain(&b.content)),
            _ => b.content.clone(),
        }
    }

    /// The values a node holds, in the order its file has them.
    pub fn own_fields(&self, key: Key) -> Vec<Field> {
        self.own_fields_in(key, &self.definitions())
    }

    /// The same, for a caller that asks it of many nodes and read the definitions once.
    pub fn own_fields_in(&self, key: Key, defs: &[FieldDef]) -> Vec<Field> {
        let mut out: Vec<Field> = vec![];
        let mut add = |def: Option<String>, name: String, values: Vec<String>| {
            match out.iter_mut().find(|f| if def.is_some() { f.def == def } else { f.def.is_none() && f.name == name }) {
                Some(f) => f.values.extend(values),
                None => out.push(Field { def, name, values }),
            }
        };
        for (k, v) in &self.block(key).properties {
            let def = self.resolve_key(k, defs);
            add(def.map(|d| d.id.clone()), def.map_or_else(|| k.clone(), |d| d.name.clone()), split_values(v));
        }
        if let Some(outline) = self.held(key, "properties") {
            for p in &self.node(outline).children {
                let (def, name) = self.heading_field(*p, defs);
                add(def, name, self.node(*p).children.iter().map(|v| self.value_text(*v)).collect());
            }
        }
        // A task's keyword is the truth, and the field its tag maps to it follows.
        if let Some((field, value)) = self.box_value(key)
            && !out.iter().any(|f| f.def.as_ref() == Some(&field) && f.values.contains(&value))
        {
            out.retain(|f| f.def.as_ref() != Some(&field));
            let name = defs.iter().find(|d| d.id == field).map_or_else(String::new, |d| d.name.clone());
            out.push(Field { def: Some(field), name, values: vec![value] });
        }
        out
    }

    /// Whether a tag gives its nodes a checkbox.
    pub fn makes_tasks(&self, tag: &str) -> bool {
        self.tag_task(&[tag.to_string()]).is_some()
    }

    fn tag_task(&self, tags: &[String]) -> Option<TagTask> {
        if tags.is_empty() {
            return None;
        }
        tags.iter().find_map(|t| {
            self.lineage(t).iter().find_map(|t| {
                let k = self.tag_node(t)?;
                (self.setting(k, "TASK")? == "on").then(|| {
                    let id = |name: &str| self.setting(k, name).filter(|v| v.starts_with("[[id:"));
                    TagTask { field: id("TASK_FIELD").and_then(|v| inline::node_ids(&v).next()), done: id("TASK_DONE"), todo: id("TASK_TODO") }
                })
            })
        })
    }

    /// The field that follows a task's box, and the value the box gives it.
    pub(crate) fn box_value(&self, key: Key) -> Option<(String, String)> {
        let b = self.block(key);
        let state = b.task?;
        let t = self.tag_task(&b.tags)?;
        Some((t.field?, if state == Task::Done { t.done? } else { t.todo? }))
    }

    /// Ticks a task or unticks it, and its tag's field with it.
    /// One that repeats moves its dates on and stays to do.
    pub fn set_box(&mut self, key: Key, task: Option<Task>) {
        if task == Some(Task::Done) && self.block(key).task == Some(Task::Todo) && self.move_dates_on(key) {
            return;
        }
        self.set_task(key, task);
        if let Some((field, value)) = self.box_value(key) {
            self.write_field(key, &field, &[value]);
        }
    }

    /// The stamps a done task moves: on its planning line, in its fields and in its note.
    pub fn repeats(&self, key: Key) -> bool {
        self.dates_moved(key).is_some()
    }

    fn dates_moved(&self, key: Key) -> Option<(String, Vec<(Key, String)>)> {
        let now = chrono::Local::now().naive_local();
        let kind = self.block(key).kind.clone();
        let was = &self.node(key).body;
        let body = org::map_lines(was, kind.as_deref(), |l| when::move_on(l, now));
        let outline = self.held(key, "properties").map_or(&[][..], |o| &self.node(o).children);
        let values = outline.iter().flat_map(|f| &self.node(*f).children).filter(|v| self.block(**v).placement.is_none());
        let values: Vec<(Key, String)> = values.filter_map(|v| Some((*v, when::move_on(&self.block(*v).content, now)?))).collect();
        (body != *was || !values.is_empty()).then_some((body, values))
    }

    fn move_dates_on(&mut self, key: Key) -> bool {
        let Some((body, values)) = self.dates_moved(key) else { return false };
        self.rewrite(key, None, body);
        for (k, text) in values {
            self.set_text(k, &text);
        }
        self.set_setting(key, "LAST_REPEAT", Some(&crate::dates::timestamp(chrono::Local::now())));
        true
    }

    /// A node's fields as its page lists them: its tags' first, filled or
    /// empty, then those only it holds.
    pub fn fields(&self, key: Key) -> Vec<Field> {
        let mut own = self.own_fields(key);
        let defs = self.definitions();
        let hidden = self.setting(key, "HIDDEN").unwrap_or_default();
        let hidden: Vec<&str> = hidden.split_whitespace().filter_map(|k| self.resolve_key(k, &defs)).map(|d| d.id.as_str()).collect();
        let mut out: Vec<Field> = vec![];
        for tag in self.carried(key) {
            for id in self.tag_fields(tag) {
                if out.iter().any(|f| f.def.as_ref() == Some(&id)) {
                    continue;
                }
                match own.iter().position(|f| f.def.as_ref() == Some(&id)) {
                    Some(at) => out.push(own.remove(at)),
                    None if hidden.contains(&id.as_str()) => {}
                    None => {
                        if let Some(d) = defs.iter().find(|d| d.id == id) {
                            out.push(Field { def: Some(id), name: d.name.clone(), values: vec![] });
                        }
                    }
                }
            }
        }
        out.extend(own);
        out
    }

    /// The nodes that hold `key` as a value, each with the field.
    pub fn held_as_value(&self, key: Key) -> Vec<(Key, String)> {
        let Some(id) = self.id(key).map(str::to_string) else { return vec![] };
        let mut out = vec![];
        let mut holders = self.mentions(key);
        // An option a tag maps to its box is held by the tasks whose box says so.
        if let Some(root) = self.root("tags.org") {
            for t in &self.node(root).children {
                if ["TASK_DONE", "TASK_TODO"].iter().filter_map(|k| self.setting(*t, k)).any(|v| inline::node_ids(&v).any(|i| i == id)) {
                    holders.extend(self.extended_by(&self.block(*t).content).iter().flat_map(|t| self.tagged(t)));
                }
            }
        }
        holders.sort();
        holders.dedup();
        for holder in holders {
            for f in self.own_fields(holder) {
                if f.values.iter().any(|v| inline::node_ids(v).any(|i| i == id)) {
                    out.push((holder, f.def.unwrap_or(f.name)));
                }
            }
        }
        out
    }

    /// Gives a node a field's values, whole; none takes the field away.
    /// `field` is a definition's id, or the key itself when none names it.
    pub fn set_field(&mut self, key: Key, field: &str, values: &[String]) {
        self.write_field(key, field, values);
        // The option a tag maps to the box ticks it.
        let Some(t) = self.tag_task(&self.block(key).tags).filter(|t| t.field.as_deref() == Some(field)) else { return };
        let names = |option: &Option<String>| {
            let id = option.as_ref().and_then(|o| inline::node_ids(o).next());
            id.is_some() && values.iter().any(|v| inline::node_ids(v).next() == id)
        };
        if self.block(key).task.is_some() {
            self.set_task(key, Some(if names(&t.done) { Task::Done } else { Task::Todo }));
        }
    }

    fn write_field(&mut self, key: Key, field: &str, values: &[String]) {
        let defs = self.definitions();
        let def = defs.iter().find(|d| d.id == field).cloned();
        let is_it = |id: &Option<String>, name: &str| if def.is_some() { id.as_deref() == Some(field) } else { id.is_none() && name == field };
        let values: Vec<String> = values.iter().map(|v| v.replace('\n', " ").trim().to_string()).filter(|v| !v.is_empty()).collect();
        // The drawer's lines for it, which the outline takes over.
        let named: Vec<String> = self
            .block(key)
            .properties
            .iter()
            .map(|(k, _)| k.clone())
            .filter(|k| is_it(&self.resolve_key(k, &defs).map(|d| d.id.clone()), k))
            .collect();
        for k in named {
            self.set_setting(key, &k, None);
        }
        let outline = self.held(key, "properties");
        let heading = outline.and_then(|o| {
            self.node(o).children.iter().copied().find(|p| {
                let (id, name) = self.heading_field(*p, &defs);
                is_it(&id, &name)
            })
        });
        if values.is_empty() {
            if let Some(h) = heading {
                self.remove(h);
            }
            if let Some(o) = outline.filter(|o| self.node(*o).children.is_empty()) {
                self.remove(o);
            }
            return;
        }
        let outline = outline.unwrap_or_else(|| self.insert_bare(key, 0, "Properties", ":PROPERTIES:\n:KIND: properties\n:END:\n"));
        let heading = heading.unwrap_or_else(|| {
            let title = def.as_ref().map_or_else(|| field.to_string(), |d| inline::node_link(&d.id, &d.name));
            self.insert_bare(outline, usize::MAX, &title, "")
        });
        // A value that stays keeps its heading, and the rows and note under it.
        let mut old: Vec<(Key, String)> = self.node(heading).children.iter().map(|v| (*v, self.value_text(*v))).collect();
        for (i, v) in values.iter().enumerate() {
            match old.iter().position(|(_, t)| t == v) {
                Some(at) => {
                    let (k, _) = old.remove(at);
                    self.move_to(k, heading, i);
                }
                None => {
                    self.insert_bare(heading, i, v, "");
                }
            }
        }
        for (k, _) in old {
            self.remove(k);
        }
    }

    /// The name in `name::` typed first in a row, and what stands after it.
    pub fn field_prefix(raw: &str) -> Option<(&str, &str)> {
        let (name, rest) = raw.split_once("::")?;
        // Longer than this it is a sentence; a link or markup is no name.
        let plain = !name.contains([':', '[', ']']) && inline::plain(name) == name;
        (plain && !name.trim().is_empty() && name.trim().chars().count() <= 64).then_some((name.trim(), rest.trim()))
    }

    /// Makes a row the first value of its parent's field, with the rows and the
    /// note it has. False when the field takes no text, or has a value there.
    pub fn row_into_field(&mut self, row: Key, field: &str, text: &str) -> bool {
        let Some((parent, _)) = self.place(row) else { return false };
        let defs = self.definitions();
        let takes = defs.iter().find(|d| d.id == field).is_none_or(|d| match d.values {
            ValuesMode::Nodes => true,
            ValuesMode::Freeform => matches!(d.kind.as_str(), "free" | "number"),
            ValuesMode::Fixed => false,
        });
        let filled = self.own_fields_in(parent, &defs).iter().any(|f| f.def.as_deref() == Some(field) && f.values.iter().any(|v| !v.is_empty()));
        if !takes || filled || self.is_file(parent) {
            return false;
        }
        // A line of its own holds the field's place until the row is there.
        self.write_field(parent, field, &["value".into()]);
        let heading = self.held(parent, "properties").and_then(|o| self.node(o).children.iter().copied().find(|p| self.heading_field(*p, &defs).0.as_deref() == Some(field)));
        let Some(heading) = heading else { return false };
        self.set_text(row, text);
        self.move_to(row, heading, 0);
        for k in self.node(heading).children.iter().copied().filter(|k| *k != row).collect::<Vec<_>>() {
            self.remove(k);
        }
        true
    }

    /// The field a name means, made as a plain one when no definition has it.
    pub fn ensure_field(&mut self, name: &str, kind: &str) -> String {
        let name = name.trim();
        if let Some(d) = self.definitions().into_iter().find(|d| d.name.eq_ignore_ascii_case(name)) {
            return d.id;
        }
        let root = self.ensure_anchor("properties.org");
        let key = self.insert(root, usize::MAX, name);
        if kind != "free" {
            self.set_setting(key, "TYPE", Some(kind));
        }
        self.set_setting(key, "MULTI", Some("false"));
        self.id(key).unwrap_or_default().to_string()
    }

    // --- tags ------------------------------------------------------------------

    pub fn tag_node(&self, tag: &str) -> Option<Key> {
        let root = self.root("tags.org")?;
        self.node(root).children.iter().copied().find(|k| self.block(*k).content == tag)
    }

    /// A tag and the tags it extends, the nearest first.
    pub fn lineage(&self, tag: &str) -> Vec<String> {
        let mut out = vec![tag.to_string()];
        let mut at = 0;
        while at < out.len() {
            let up = self.tag_node(&out[at]).and_then(|k| self.setting(k, "EXTENDS")).unwrap_or_default();
            for t in up.split_whitespace() {
                if !out.iter().any(|x| x == t) {
                    out.push(t.to_string());
                }
            }
            at += 1;
        }
        out
    }

    /// A tag and every tag that extends it, near or far.
    pub fn extended_by(&self, tag: &str) -> Vec<String> {
        let Some(root) = self.root("tags.org") else { return vec![tag.to_string()] };
        let mut out: Vec<String> =
            self.node(root).children.iter().map(|k| self.block(*k).content.clone()).filter(|t| self.lineage(t).iter().any(|x| x == tag)).collect();
        if !out.iter().any(|t| t == tag) {
            out.push(tag.to_string());
        }
        out
    }

    /// The definitions a tag gives its nodes, what it extends included.
    pub fn tag_fields(&self, tag: &str) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for t in self.lineage(tag) {
            let Some(fields) = self.tag_node(&t).and_then(|k| self.held(k, "fields")) else { continue };
            for k in &self.node(fields).children {
                if let Some(id) = self.block(*k).placement.clone().filter(|id| !out.contains(id)) {
                    out.push(id);
                }
            }
        }
        out
    }

    fn template(&self, tag: &str) -> Vec<Key> {
        self.tag_node(tag).and_then(|k| self.held(k, "template")).map(|t| self.node(t).children.clone()).unwrap_or_default()
    }

    /// A name as a tag may be written: Org ends one at a space.
    pub fn tag_name(raw: &str) -> String {
        let name: String = raw.trim().trim_start_matches('#').chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '@' | '%' | '-') { c } else { '_' }).collect();
        name.trim_matches('_').to_string()
    }

    pub fn ensure_tag(&mut self, tag: &str) -> Key {
        if let Some(k) = self.tag_node(tag) {
            return k;
        }
        let root = self.ensure_anchor("tags.org");
        self.insert(root, usize::MAX, tag)
    }

    /// Tags a node: the tag is made when it's new, its template's rows and its
    /// fields' defaults come to the node, and the Library files it.
    pub fn add_tag(&mut self, key: Key, tag: &str) {
        let tag = Self::tag_name(tag);
        let mut tags = self.block(key).tags.clone();
        if tag.is_empty() || tags.contains(&tag) || self.is_file(key) {
            return;
        }
        // A draft only names it: what the tag brings comes when the row lands.
        if self.is_loose(key) {
            tags.push(tag);
            return self.set_tags(key, &tags);
        }
        self.ensure_tag(&tag);
        let boxed = self.tag_task(&tags).is_some();
        let had: Vec<String> = tags.iter().flat_map(|t| self.lineage(t)).collect();
        tags.push(tag.clone());
        self.set_tags(key, &tags);
        for t in self.lineage(&tag).into_iter().filter(|t| !had.contains(t)).collect::<Vec<_>>() {
            for source in self.template(&t) {
                self.copy_template(source, key, &t);
            }
        }
        for id in self.tag_fields(&tag) {
            let Some(default) = self.definition(&id).and_then(|d| d.default) else { continue };
            if self.own_fields(key).iter().all(|f| f.def.as_ref() != Some(&id)) {
                self.set_field(key, &id, &split_values(&default));
            }
        }
        if !boxed && self.tag_task(&tags).is_some() {
            let state = self.block(key).task.unwrap_or(Task::Todo);
            self.set_box(key, Some(state));
        }
        self.settle_filing(key);
    }

    pub fn remove_tag(&mut self, key: Key, tag: &str) {
        let tags: Vec<String> = self.block(key).tags.iter().filter(|t| *t != tag).cloned().collect();
        if tags.len() != self.block(key).tags.len() {
            let boxed = self.tag_task(&self.block(key).tags).is_some();
            self.set_tags(key, &tags);
            if boxed && self.tag_task(&tags).is_none() {
                self.set_task(key, None);
            }
            self.settle_filing(key);
        }
    }

    /// One row of a tag's template, and all under it, copied to a node.
    fn copy_template(&mut self, source: Key, under: Key, tag: &str) {
        let b = self.block(source).clone();
        if let Some(id) = &b.placement {
            if self.find(id) != Some(under) {
                self.insert_bare(under, usize::MAX, &b.content, "");
            }
            return;
        }
        let from = self.ensure_id(source);
        let copy = self.insert(under, usize::MAX, "");
        self.copy_lines(source, copy);
        let id = dates::new_block_id();
        for (k, v) in [("ID", Some(id.as_str())), ("CREATED", None), ("UPDATED", None), ("TEMPLATE_TAG", Some(tag)), ("TEMPLATE_SOURCE", Some(from.as_str()))] {
            self.set_setting(copy, k, v);
        }
        for child in self.node(source).children.clone() {
            self.copy_template(child, copy, tag);
        }
    }

    // --- the Library ------------------------------------------------------------

    pub(crate) fn library_month(&mut self, key: Key) -> Key {
        let b = self.block(key);
        let made = dates::created_order(b.created.as_deref(), b.id.as_deref());
        let month = made.get(..7).filter(|m| m.len() == 7).map_or_else(|| dates::today().format("%Y-%m").to_string(), str::to_string);
        self.ensure_file(&format!("library/{month}.org"), "")
    }

    pub fn in_library(&self, key: Key) -> bool {
        self.node(key).parent.is_some_and(|p| self.path_of(p).is_some_and(|f| f.starts_with("library")))
    }

    /// Whether the Library may hold a node: never the calendar's days, a tag,
    /// a field, or what is kept inside one.
    pub fn is_fileable(&self, key: Key) -> bool {
        let root = self.root_of(key);
        let path = self.path_of(root).unwrap_or("");
        key != root
            && !matches!(path, "tags.org" | "properties.org" | "favorites.org")
            && dates::read_day(&self.block(key).content).is_none()
            && self.block(key).placement.is_none()
    }

    /// Files a node as Aleph would: one with a tag, or in two places, has its
    /// home in the Library and a line that names it in each place; one with
    /// neither lives where it stands.
    pub fn settle_filing(&mut self, key: Key) {
        if !self.is_fileable(key) || self.is_trashed(key) {
            return;
        }
        let tagged = !self.block(key).tags.is_empty();
        let places = self.places(key);
        let filed = self.in_library(key);
        if !filed && (tagged || !places.is_empty()) {
            let line = self.link_to(key);
            let month = self.library_month(key);
            let Some((parent, at)) = self.place(key) else { return };
            self.move_to(key, month, usize::MAX);
            self.insert_bare(parent, at, &line, "");
        } else if filed && !tagged && places.len() == 1 {
            let Some((parent, at)) = self.place(places[0]) else { return };
            self.remove(places[0]);
            self.move_to(key, parent, at);
        }
    }

    /// Puts a node in one more place.
    pub fn place_also(&mut self, key: Key, parent: Key, at: usize) -> Option<Key> {
        let node = self.shown(key);
        if node == parent || self.path_to(parent).contains(&node) || !self.is_fileable(node) {
            return None;
        }
        let line = self.link_to(node);
        let new = self.insert_bare(parent, at, &line, "");
        self.read_placed(new);
        self.settle_filing(node);
        Some(new)
    }

    // --- the Trash ----------------------------------------------------------------

    pub fn trash(&self) -> Vec<Key> {
        self.root(".aleph/trash.org").map(|r| self.node(r).children.clone()).unwrap_or_default()
    }

    /// Deletes a row as Aleph does: a line that names a node goes and the node
    /// stays; an empty row leaves nothing; any other goes to the Trash with
    /// where it stood.
    pub fn delete(&mut self, key: Key) {
        let b = self.block(key).clone();
        if self.is_file(key) || self.is_trashed(key) {
            return;
        }
        if let Some(id) = &b.placement {
            let node = self.find(id);
            self.remove(key);
            if let Some(node) = node {
                let last = self.places(node).is_empty() && self.in_library(node) && self.block(node).tags.is_empty();
                if last && self.mentions(node).is_empty() { self.bin(node) } else { self.settle_filing(node) }
            }
            return;
        }
        let empty = b.content.trim().is_empty() && b.note.is_empty() && b.tags.is_empty() && b.properties.is_empty() && b.kind.is_none();
        if empty && self.node(key).children.is_empty() { self.remove(key) } else { self.bin(key) }
    }

    fn bin(&mut self, key: Key) {
        let Some((parent, at)) = self.place(key) else { return };
        let lines = self.places(key);
        self.ensure_id(key);
        let link = |ws: &mut Self, k: Key| {
            let id = ws.block(k).placement.clone().unwrap_or_else(|| ws.ensure_id(k));
            let title = if ws.is_file(k) { ws.block(k).content.clone() } else { ws.title(k) };
            inline::node_link(&id, &title)
        };
        let mut from = vec![];
        if self.in_library(key) {
            // The Library is one node to Aleph, whichever month's file it is.
            from.push("[[id:00000000-0000-0000-0000-000000000002][Library]]".to_string());
        } else {
            let mut line = link(self, parent);
            if at > 0 {
                let before = self.node(parent).children[at - 1];
                if self.block(before).kind.as_deref() != Some("properties") {
                    line += &format!(" after {}", link(self, before));
                }
            }
            from.push(line);
        }
        for l in lines {
            if let Some((p, _)) = self.place(l) {
                from.push(link(self, p));
            }
            self.remove(l);
        }
        let bin = self.ensure_file(".aleph/trash.org", "");
        self.move_to(key, bin, 0);
        self.set_setting(key, "TRASHED", Some(&dates::timestamp(chrono::Local::now())));
        self.set_repeated(key, "TRASHED_FROM", &from);
    }

    /// Takes a node out of the Trash, back to where it stood when that is
    /// still there, else to the end of the Notebook.
    pub fn restore(&mut self, key: Key) {
        let from = self.repeated(key, "TRASHED_FROM");
        let place = |ws: &Self, line: &str| {
            let mut ids = inline::node_ids(line);
            let parent = ids.next()?;
            let after = ids.next();
            let parent = ws.find(&parent)?;
            let at = after.and_then(|a| ws.node(parent).children.iter().position(|k| ws.id(*k) == Some(&a) || ws.block(*k).placement.as_deref() == Some(&a)));
            Some((parent, at.map_or(if line.contains(" after ") { usize::MAX } else { 0 }, |i| i + 1)))
        };
        let library = from.iter().any(|l| l.contains("0000-000000000002]"));
        for k in ["TRASHED", "TRASHED_FROM", "TRASHED_MENTION", "TRASHED_VALUE", "TRASHED_FIELD"] {
            self.set_setting(key, k, None);
        }
        let mut places: Vec<(Key, usize)> = from.iter().filter_map(|l| place(self, l)).collect();
        if library {
            let month = self.library_month(key);
            self.move_to(key, month, usize::MAX);
        } else {
            let (parent, at) = if places.is_empty() { (self.home(), usize::MAX) } else { places.remove(0) };
            self.move_to(key, parent, at);
        }
        for (parent, at) in places {
            let line = self.link_to(key);
            self.insert_bare(parent, at, &line, "");
        }
        self.commit(None);
        self.settle_filing(key);
    }

    pub fn delete_for_good(&mut self, key: Key) {
        if self.is_trashed(key) {
            self.remove(key);
        }
    }

    // --- the drawer ----------------------------------------------------------------

    /// One of Aleph's own keys on a node.
    pub fn setting(&self, key: Key, name: &str) -> Option<String> {
        self.repeated(key, name).into_iter().next()
    }

    pub fn repeated(&self, key: Key, name: &str) -> Vec<String> {
        org::drawer_values(&self.node(key).body, name)
    }

    /// The favorites, as `favorites.org` lists them.
    pub fn is_pinned(&self, key: Key) -> bool {
        let id = self.id(key);
        self.root("favorites.org").is_some_and(|r| self.node(r).children.iter().any(|k| id.is_some() && self.block(*k).placement.as_deref() == id))
    }

    pub fn toggle_pin(&mut self, key: Key) {
        let id = self.ensure_id(key);
        let root = self.ensure_anchor("favorites.org");
        match self.node(root).children.iter().copied().find(|k| self.block(*k).placement.as_deref() == Some(&id)) {
            Some(line) => self.remove(line),
            None => {
                let line = self.link_to(key);
                self.insert_bare(root, usize::MAX, &line, "");
            }
        }
    }
}
