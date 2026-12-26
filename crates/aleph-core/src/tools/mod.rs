//! What an app may ask of a workspace: Aleph's own tools for the Model Context
//! Protocol (`services/connection-tools.ts`), by the same names, arguments and
//! answers, over the folder itself. A name in `tools.json` is a tool here.

pub mod http;
mod query;
mod serve;

use crate::doc::{Key, Workspace};
use crate::fields::{FieldDef, ValuesMode, slug};
use crate::formula::value::Value as Worth;
use crate::formula::{self, eval::Arg};
use crate::merge::id_of;
use crate::org::{self, Task};
use crate::{dates, inline, search};
use chrono::NaiveDate;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;
use std::sync::OnceLock;

pub use serve::serve;

/// How a workspace is organized and how to work in it, for an app to read first.
pub const GUIDE: &str = include_str!("guide.txt");
const TOOLS: &str = include_str!("tools.json");

/// The tools as the protocol lists them.
pub fn list() -> Value {
    serde_json::from_str(TOOLS).expect("tools.json is JSON")
}

type Said<T> = Result<T, String>;

/// Answers which nodes are nearest in meaning to a text, the nearest first.
/// The model is the program's, so this is given to the tools by it.
pub trait Nearest {
    fn nearest(&mut self, ws: &Workspace, text: &str) -> Said<Vec<(Key, f32)>>;
}

type Reader = Box<dyn Fn(&Path) -> Box<dyn Nearest> + Send + Sync>;
static MEANING: OnceLock<Reader> = OnceLock::new();

/// Gives the tools a model to search by meaning with, for whichever folder is opened.
pub fn use_meaning(reader: Reader) {
    let _ = MEANING.set(reader);
}

/// A workspace kept open for an app.
pub struct Desk {
    ws: Workspace,
    meaning: Option<Box<dyn Nearest>>,
    names: Option<Names>,
}

/// Every node by the name an app gives it: its id, or for one whose file
/// gives it none, an id made of what it says and where. One an app writes to
/// takes that id for good, so what it was told stays true.
#[derive(Default)]
struct Names {
    of: HashMap<Key, String>,
    by: BTreeMap<String, Key>,
}

impl Names {
    fn new(ws: &Workspace) -> Self {
        let mut out = Self::default();
        for (path, root) in ws.roots() {
            if path != ".aleph/trash.org" {
                out.add(ws, root, ws.id(root).map_or(path, str::to_string));
            }
        }
        out
    }

    fn add(&mut self, ws: &Workspace, key: Key, name: String) {
        let mut alike: HashMap<&str, usize> = HashMap::new();
        let mut below = vec![];
        for k in ws.rows(key) {
            let b = ws.block(k);
            if b.placement.is_some() && ws.shown(k) != k {
                continue;
            }
            let id = b.id.clone().unwrap_or_else(|| {
                let n = alike.entry(&b.content).or_default();
                *n += 1;
                id_of(&format!("{name}\u{1}{}\u{1}{n}", b.content))
            });
            below.push((k, id));
        }
        self.by.entry(name.clone()).or_insert(key);
        self.of.insert(key, name);
        for (k, id) in below {
            self.add(ws, k, id);
        }
    }
}

fn text<'a>(x: &'a Value, key: &str) -> Said<&'a str> {
    x[key].as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("{key} is needed."))
}

/// A text as a row holds it, on one line.
fn one_line(s: &str) -> String {
    s.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

fn number(x: &Value, key: &str, usual: usize, most: usize) -> usize {
    x[key].as_f64().map_or(usual, |n| (n.max(0.0) as usize).min(most))
}

/// A day an app names: "today", or its date.
fn day_of(name: &str) -> Said<Option<NaiveDate>> {
    if name == "today" {
        return Ok(Some(dates::today()));
    }
    let b = name.as_bytes();
    if b.len() != 10 || !b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() }) {
        return Ok(None);
    }
    name.parse().map(Some).map_err(|_| format!("“{name}” is no date in the Calendar: write YYYY-MM-DD."))
}

fn state(task: Option<Task>) -> Option<&'static str> {
    task.map(|t| if t == Task::Done { "done" } else { "open" })
}

/// Where a node goes among the others: first, or last.
fn end(x: &Value) -> usize {
    if x["at"] == "first" { 0 } else { usize::MAX }
}

/// The value of a property as an app gives it, checked: a line of the file, or the node whose link it will be.
enum Given {
    Line(String),
    Node(Key),
}

/// A node an app asks for, every name in it checked before anything is written.
struct New {
    text: String,
    note: Option<String>,
    tags: Vec<String>,
    fields: Vec<(FieldDef, Vec<Given>)>,
    task: Option<Task>,
    below: Vec<New>,
}

impl Desk {
    pub fn open(dir: &Path) -> io::Result<Self> {
        Ok(Self { ws: Workspace::open(dir)?, meaning: MEANING.get().map(|m| m(dir)), names: None })
    }

    /// Runs a tool for an app. What it writes is in the files when this
    /// returns; a tool that fails writes nothing.
    pub fn run(&mut self, app: &str, tool: &str, x: &Value) -> Said<String> {
        let failed = |e: io::Error| format!("The workspace's files couldn't be read or written: {e}.");
        if self.ws.changed_outside() {
            *self = Self::open(&self.ws.dir.clone()).map_err(failed)?;
        }
        self.names = None;
        self.ws.actor = Some(app.to_string());
        let said = self.tool(app, tool, x);
        if said.is_err() {
            // Nothing of a tool that stopped half way is kept.
            self.ws.commit(None);
            if self.ws.is_dirty() {
                *self = Self::open(&self.ws.dir.clone()).map_err(failed)?;
            }
            return said;
        }
        self.ws.settle_built(None);
        self.ws.commit(None);
        if self.ws.is_dirty() {
            let saved = self.ws.save().map_err(failed);
            if saved.is_err() || saved.as_ref().is_ok_and(|s| !s.merged.is_empty() || !s.conflicts.is_empty()) {
                *self = Self::open(&self.ws.dir.clone()).map_err(failed)?;
            }
            if let Some((_, c)) = saved?.conflicts.first() {
                return Err(format!("Another program changed the workspace at the same moment, and this change couldn't be put in with it. It is in the file {c}, beside the others. Tell the person."));
            }
        }
        said
    }

    fn tool(&mut self, app: &str, tool: &str, x: &Value) -> Said<String> {
        let out = match tool {
            "workspace_guide" => return Ok(GUIDE.to_string()),
            "search" => {
                let found = search::find(&self.ws, text(x, "query")?, number(x, "limit", 20, 100).max(1));
                found.into_iter().map(|k| self.row(k)).collect()
            }
            "search_by_meaning" => {
                let n = number(x, "limit", 20, 100).max(1);
                let query = json!({ "filter": { "kind": "meaning", "text": text(x, "text")?, "count": n } }).to_string();
                let root = self.ws.home();
                let found = self.found(root, &query)?;
                found.into_iter().take(n).map(|k| self.row(k)).collect()
            }
            "read_node" => self.read_node(x)?,
            "today" => self.read_node(&json!({ "id": "today" }))?,
            "references" => self.references(x)?,
            "tagged" => {
                let tag = self.tag_in(text(x, "tag")?);
                let found = self.ws.tagged(&tag);
                found.into_iter().take(number(x, "limit", 50, 200).max(1)).map(|k| self.row(k)).collect()
            }
            "tags_and_properties" => self.tags_and_properties(),
            "property_values" => self.property_values(text(x, "property")?)?,
            "read_search_node" => {
                let k = self.search_node(x)?;
                self.search_page(k, number(x, "offset", 0, usize::MAX), number(x, "limit", 50, 200).max(1))?
            }
            "add_nodes" => self.add_nodes(app, x)?,
            "edit_node" => self.edit_node(x)?,
            "move_node" => self.move_node(x)?,
            "delete_node" => self.delete_node(x)?,
            "set_property" => self.set_property(x)?,
            "clear_property" => {
                let k = self.changing(x)?;
                let (field, name) = self.property_in(text(x, "property")?)?;
                self.ws.set_field(k, &field, &[]);
                Value::String(format!("{name} of {}: empty", self.label(k)))
            }
            "tag" | "untag" => {
                let k = self.changing(x)?;
                let tag = self.tag_in(text(x, "tag")?);
                if tag.is_empty() {
                    return Err("tag is needed.".into());
                }
                if tool == "tag" { self.ws.add_tag(k, &tag) } else { self.ws.remove_tag(k, &tag) }
                Value::String(format!("{}ged {} #{tag}", tool, self.label(k)))
            }
            "tick" | "untick" => {
                let k = self.changing(x)?;
                let to = if tool == "tick" { Task::Done } else { Task::Todo };
                self.ws.set_box(k, Some(to));
                let still = to == Task::Done && self.ws.block(k).task == Some(Task::Todo);
                Value::String(format!("{}ed {}{}", tool, self.label(k), if still { ". It repeats: its date moved on, and it is open again" } else { "" }))
            }
            "add_search_node" => self.add_search_node(app, x)?,
            "edit_search_node" => {
                let k = self.search_node(x)?;
                let filter = query::read(self, &x["query"])?;
                self.own_id(k);
                self.ws.set_filter(k, &filter);
                self.search_page(k, 0, 20)?
            }
            _ => {
                let now = [("add_rows", "add_nodes"), ("edit_row", "edit_node"), ("move_row", "move_node"), ("trash_row", "delete_node"), ("set_field", "set_property"), ("clear_field", "clear_property"), ("field_values", "property_values")];
                let now = now.iter().find(|n| n.0 == tool).map_or(String::new(), |n| format!(" {} replaced it.", n.1));
                let names: Vec<String> = list().as_array().into_iter().flatten().filter_map(|t| Some(t["name"].as_str()?.to_string())).collect();
                return Err(format!("no tool named “{tool}”.{now} The tools are {}.", names.join(", ")));
            }
        };
        Ok(match out {
            Value::String(s) => s,
            v => serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?,
        })
    }

    // --- names -----------------------------------------------------------------

    fn names(&mut self) -> &Names {
        if self.names.is_none() {
            self.names = Some(Names::new(&self.ws));
        }
        self.names.as_ref().expect("made just now")
    }

    fn id(&mut self, key: Key) -> String {
        let k = self.ws.shown(key);
        if let Some(id) = self.ws.id(k) {
            return id.to_string();
        }
        self.names().of.get(&k).cloned().unwrap_or_default()
    }

    fn node(&mut self, name: &str) -> Said<Key> {
        if name == "home" {
            return Ok(self.ws.home());
        }
        if name.chars().count() < 8 {
            return Err(format!("“{name}” is too short for an id: give 8 characters or more."));
        }
        let by = &self.names().by;
        let mut found = by.range(name.to_string()..).take_while(|(id, _)| id.starts_with(name));
        match (found.next(), found.next()) {
            (None, _) => Err(format!("no node has an id starting “{name}”.")),
            (Some((id, k)), _) if id == name => Ok(*k),
            (Some((_, k)), None) => Ok(*k),
            _ => Err(format!("more than one node has an id starting “{name}”: give more of it.")),
        }
    }

    /// A node by its id, or a day that has something on it.
    fn node_or_day(&mut self, name: &str) -> Said<Key> {
        match day_of(name)? {
            Some(d) => self.ws.day(d).ok_or_else(|| format!("nothing is on {d} yet.")),
            None => self.node(name),
        }
    }

    /// The node a tool changes, with an id of its own from now on.
    fn changing(&mut self, x: &Value) -> Said<Key> {
        let k = self.node_or_day(text(x, "id")?)?;
        if self.ws.is_file(k) {
            return Err("Aleph keeps that page itself: name a node on it.".into());
        }
        self.own_id(k);
        Ok(k)
    }

    fn own_id(&mut self, key: Key) {
        if self.ws.id(key).is_none() && !self.ws.is_file(key) {
            let id = self.id(key);
            self.ws.give_id(key, &id);
        }
    }

    /// The node others go under. A day is made when `make` says so.
    fn parent(&mut self, name: &str, make: bool) -> Said<Option<Key>> {
        if let Some(d) = day_of(name)? {
            return Ok(if make { Some(self.ws.ensure_day(d)) } else { self.ws.day(d) });
        }
        let k = self.node(name)?;
        let path = self.ws.path_of(self.ws.root_of(k)).unwrap_or("").to_string();
        if self.ws.is_file(k) && k != self.ws.home() {
            return Err(match path.split('/').next() {
                Some("calendar") => "In the Calendar only days hold nodes: give a date as YYYY-MM-DD.",
                Some("library") => "Aleph keeps the Library itself: put the node on a day, or under a node of Home.",
                _ => "Aleph keeps that page itself: put the node on a day, or under a node of Home.",
            }
            .into());
        }
        if matches!(path.as_str(), "tags.org" | "properties.org" | "favorites.org") {
            return Err("Tags, properties and favorites are set up in Aleph: put the node on a day, or under a node of Home.".into());
        }
        Ok(Some(k))
    }

    fn label(&self, key: Key) -> String {
        let t = self.ws.title(key);
        if t.trim().is_empty() { "a node".into() } else { t.chars().take(60).collect() }
    }

    /// A tag as the workspace writes it, whatever its capitals.
    fn tag_in(&self, name: &str) -> String {
        let name = Workspace::tag_name(name);
        let known = self.ws.tags().map(|t| t.0.to_string()).chain(self.tag_nodes().into_iter().map(|k| self.ws.block(k).content.clone()));
        let mut near = None;
        for t in known {
            if t == name {
                return name;
            }
            if t.to_lowercase() == name.to_lowercase() {
                near = Some(t);
            }
        }
        near.unwrap_or(name)
    }

    fn tag_nodes(&self) -> Vec<Key> {
        self.ws.root("tags.org").map(|r| self.ws.rows(r).collect()).unwrap_or_default()
    }

    fn definition(&self, name: &str) -> Option<FieldDef> {
        let defs = self.ws.definitions();
        let near = |d: &&FieldDef| d.name.to_lowercase() == name.trim().to_lowercase();
        defs.iter().find(|d| d.name == name).or_else(|| defs.iter().find(near)).cloned()
    }

    /// The keys nodes hold that no property defines.
    fn bare_keys(&self) -> Vec<String> {
        let defs = self.ws.definitions();
        let mut out = std::collections::BTreeSet::new();
        for k in self.ws.keys().filter(|k| self.holds_fields(*k)) {
            out.extend(self.ws.own_fields_in(k, &defs).into_iter().filter(|f| f.def.is_none()).map(|f| f.name));
        }
        out.into_iter().collect()
    }

    fn holds_fields(&self, k: Key) -> bool {
        !self.ws.block(k).properties.is_empty() || self.ws.held(k, "properties").is_some()
    }

    /// A property there is, or a key nodes hold: what `set_field` takes, and its name.
    fn property_in(&self, name: &str) -> Said<(String, String)> {
        if let Some(d) = self.definition(name) {
            if d.set_by.is_some() {
                return Err(format!("{} works out its own value, so nothing can be written in it.", d.name));
            }
            return Ok((d.id, d.name));
        }
        let key = self.bare_keys().into_iter().find(|k| k.to_lowercase() == name.trim().to_lowercase());
        key.map(|k| (k.clone(), k)).ok_or_else(|| no_property(name))
    }

    // --- what an app reads -----------------------------------------------------

    fn mentions(content: &str) -> Vec<Value> {
        let mut out: Vec<Value> = vec![];
        for (at, _) in content.match_indices("[[") {
            let Some(l) = inline::link_at(content, at) else { continue };
            let inline::Target::Node(id) = l.target else { continue };
            if out.iter().all(|m| m["id"] != id.as_str()) {
                let label = inline::plain(&content[at..l.end]);
                out.push(json!({ "id": id, "text": label }));
            }
        }
        out
    }

    /// A formula's value, or what is wrong with it.
    fn worth(of: &Arg) -> Value {
        match of {
            Arg::One { value: Worth::Fail(f), .. } => json!({ "error": f.words() }),
            a => json!(a.show()),
        }
    }

    fn row(&mut self, key: Key) -> Value {
        let k = self.ws.shown(key);
        let b = self.ws.block(k).clone();
        let mut out = Map::new();
        out.insert("id".into(), json!(self.id(k)));
        out.insert("text".into(), json!(self.said(k)));
        if b.kind.as_deref() == Some("formula") && !self.ws.is_for_nodes(k) {
            let v = self.ws.value_of(k);
            out.insert("value".into(), Self::worth(&v));
        }
        let tags: Vec<&str> = self.ws.carried(k).collect();
        if !tags.is_empty() {
            out.insert("tags".into(), json!(tags));
        }
        if let Some(t) = state(b.task) {
            out.insert("task".into(), json!(t));
        }
        let mentions = if b.is_code() { vec![] } else { Self::mentions(&b.content) };
        if !mentions.is_empty() {
            out.insert("mentions".into(), json!(mentions));
        }
        Value::Object(out)
    }

    /// A node's text as Aleph shows it, a formula as it is written.
    fn said(&self, k: Key) -> String {
        let b = self.ws.block(k);
        if b.is_code() || b.is_quote() {
            b.content.clone()
        } else if b.kind.as_deref() == Some("formula") {
            inline::plain(&b.content)
        } else {
            self.ws.title(k)
        }
    }

    fn rows(&mut self, key: Key, depth: usize) -> Vec<Value> {
        let below: Vec<Key> = self.ws.rows(key).collect();
        let mut out = vec![];
        for k in below {
            let mut row = self.row(k);
            let node = self.ws.shown(k);
            if depth > 1 && self.ws.rows(node).next().is_some() {
                row["rows"] = json!(self.rows(node, depth - 1));
            }
            out.push(row);
        }
        out
    }

    fn path(&self, key: Key) -> String {
        let mut out: Vec<String> = vec![];
        for k in self.ws.path_to(key) {
            let file = self.ws.path_of(k).unwrap_or("");
            if file.starts_with("library/") { out.push("Library".into()) } else { out.push(self.ws.title(k)) }
        }
        out.join(" › ")
    }

    fn read_node(&mut self, x: &Value) -> Said<Value> {
        let name = text(x, "id")?;
        let depth = number(x, "depth", 2, 4).max(1);
        let day = day_of(name)?;
        let k = match day {
            Some(d) => match self.ws.day(d) {
                Some(k) => k,
                None => return Ok(json!({ "date": d.to_string(), "text": dates::day_label(d), "rows": [] })),
            },
            None => self.node(name)?,
        };
        let k = self.ws.shown(k);
        let b = self.ws.block(k).clone();
        let mut out = self.row(k);
        if let Some(d) = dates::read_day(&b.content).filter(|_| self.ws.path_of(self.ws.root_of(k)).is_some_and(|p| p.starts_with("calendar/"))) {
            out["date"] = json!(d.to_string());
        }
        if let Some(r) = self.ws.built_row(k).filter(|r| !r.stopped) {
            out["typed"] = json!(r.typed);
        }
        if !b.is_code() && b.kind.as_deref() != Some("formula") {
            let mut formulas = vec![];
            for (from, to) in formula::world::spans(&b.content) {
                let v = self.ws.inline_value(k, &b.content[from + 2..to - 1]);
                formulas.push(json!({ "formula": &b.content[from..to], "value": Self::worth(&v) }));
            }
            if !formulas.is_empty() {
                out["formulas"] = json!(formulas);
            }
        }
        if !b.note.is_empty() {
            out["note"] = json!(b.note);
        }
        let defs = self.ws.definitions();
        let mut fields = Map::new();
        for (f, worked_out) in self.ws.shown_fields(k) {
            let fixed = defs.iter().any(|d| Some(&d.id) == f.def.as_ref() && d.values == ValuesMode::Fixed);
            let mut values = vec![];
            for v in &f.values {
                let node = org::sole_link(v).filter(|_| !fixed && !worked_out).and_then(|id| self.ws.find(id)).filter(|n| !self.ws.in_properties(*n));
                values.push(node.map_or_else(|| json!(inline::plain(v)), |n| json!({ "node": self.ws.id(n), "text": self.ws.title(n) })));
            }
            fields.insert(f.name, json!(values));
        }
        out["properties"] = Value::Object(fields);
        out["places"] = json!(self.places(k).len());
        if b.kind.as_deref() == Some("search") {
            out["search"] = query::write(&search::filter_of(b.query.as_deref().unwrap_or("")).unwrap_or_default());
            out["lists"] = search::run(&self.ws, k, b.query.as_deref().unwrap_or("{}")).map_or_else(|e| json!(format!("not worked out here: {e}")), |l| json!(l.len()));
        }
        out["rows"] = json!(self.rows(k, depth));
        Ok(out)
    }

    /// The rows a node stands in: its lines, and where it lives when that is no list of Aleph's.
    fn places(&self, k: Key) -> Vec<Key> {
        let own = (!self.ws.in_library(k) && !self.ws.is_file(k)).then_some(k);
        own.into_iter().chain(self.ws.places(k)).collect()
    }

    fn references(&mut self, x: &Value) -> Said<Value> {
        let k = self.node_or_day(text(x, "id")?)?;
        let k = self.ws.shown(k);
        let mut places = vec![];
        for p in self.places(k).into_iter().take(50) {
            if let Some((parent, _)) = self.ws.place(p) {
                places.push(json!({ "parent": { "id": self.id(parent), "text": self.ws.title(parent) }, "path": self.path(p) }));
            }
        }
        let held = self.ws.held_as_value(k);
        let defs = self.ws.definitions();
        let mut values = vec![];
        for (holder, field) in held.iter().take(50) {
            let name = defs.iter().find(|d| d.id == *field).map_or(field.clone(), |d| d.name.clone());
            values.push(json!({ "property": name, "holder": self.row(*holder), "path": self.path(*holder) }));
        }
        let id = self.ws.id(k).unwrap_or_default().to_string();
        let mut mentions = vec![];
        for m in self.ws.mentions(k) {
            let b = self.ws.block(m);
            if mentions.len() < 50 && inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).any(|i| i == id) {
                let mut row = self.row(m);
                row["path"] = json!(self.path(m));
                mentions.push(row);
            }
        }
        Ok(json!({ "places": places, "mentions": mentions, "values": values }))
    }

    fn tags_and_properties(&mut self) -> Value {
        let defs = self.ws.definitions();
        let named = |id: &String| defs.iter().find(|d| d.id == *id).map(|d| d.name.clone());
        let mut tags = vec![];
        for k in self.tag_nodes() {
            let name = self.ws.block(k).content.clone();
            let mut t = json!({ "name": name, "nodes": self.ws.tagged(&name).len() });
            let fields: Vec<String> = self.ws.tag_fields(&name).iter().filter_map(named).collect();
            let above: Vec<String> = self.ws.lineage(&name).into_iter().filter(|t| *t != name).collect();
            if !fields.is_empty() {
                t["properties"] = json!(fields);
            }
            if !above.is_empty() {
                t["extends"] = json!(above);
            }
            if self.ws.makes_tasks(&name) {
                t["tasks"] = json!(true);
            }
            tags.push(t);
        }
        tags.sort_by_key(|t| std::cmp::Reverse(t["nodes"].as_u64()));
        tags.truncate(200);
        let mut fields = vec![];
        for d in defs.iter().take(200) {
            let values = match (d.values, d.kind.as_str()) {
                (ValuesMode::Nodes, _) => "node",
                (_, "free" | "url") => "text",
                (_, "number") => "number",
                (_, "date") => "date",
                (_, "checkbox" | "boolean") => "yes or no",
                _ => "text",
            };
            let mut p = json!({ "name": d.name, "values": values, "several": d.multi });
            if d.values == ValuesMode::Fixed {
                let options = self.options(d);
                let more = options.len().saturating_sub(30);
                p["options"] = options.into_iter().take(30).chain((more > 0).then(|| format!("and {more} more"))).collect();
            }
            if let Some(by) = &d.set_by {
                p["set_by"] = json!(by);
            }
            fields.push(p);
        }
        let mut out = json!({ "tags": tags, "properties": fields });
        let keys = self.bare_keys();
        if !keys.is_empty() {
            out["keys"] = keys.into_iter().take(200).collect();
        }
        out
    }

    fn options(&self, d: &FieldDef) -> Vec<String> {
        self.ws.options(d).into_iter().map(|k| self.ws.title(k)).collect()
    }

    fn property_values(&mut self, name: &str) -> Said<Value> {
        let d = self.definition(name).ok_or_else(|| no_property(name))?;
        let defs = self.ws.definitions();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for k in self.ws.keys().filter(|k| self.holds_fields(*k)) {
            for f in self.ws.own_fields_in(k, &defs).into_iter().filter(|f| f.def.as_ref() == Some(&d.id)) {
                for v in f.values {
                    let said = org::sole_link(&v).and_then(|id| self.ws.find(id)).map_or_else(|| inline::plain(&v), |n| self.ws.title(n));
                    *counts.entry(said).or_default() += 1;
                }
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.1));
        Ok(out.into_iter().map(|(v, n)| json!({ "value": v, "nodes": n })).collect())
    }

    fn search_node(&mut self, x: &Value) -> Said<Key> {
        let name = text(x, "id")?;
        let k = self.node(name)?;
        let is = self.ws.block(k).kind.as_deref() == Some("search");
        is.then_some(k).ok_or_else(|| format!("{name} is no search node: add_search_node makes one."))
    }

    /// What a query finds from a node; what it asks by meaning is answered first.
    fn found(&mut self, from: Key, query: &str) -> Said<Vec<Key>> {
        // What was near before may have changed since.
        *self.ws.answers.borrow_mut() = Default::default();
        loop {
            let said = search::run(&self.ws, from, query);
            let asked = std::mem::take(&mut self.ws.answers.borrow_mut().asked);
            if asked.is_empty() {
                return said.map_err(|e| format!("This search asks for something not worked out here: {e}."));
            }
            for text in asked {
                let near = self.meaning.as_mut().ok_or("Search by meaning isn't in this build: search the words with search.")?.nearest(&self.ws, &text)?;
                self.ws.answers.borrow_mut().found.insert(text, near);
            }
        }
    }

    fn search_page(&mut self, k: Key, from: usize, limit: usize) -> Said<Value> {
        let query = self.ws.block(k).query.clone().unwrap_or_else(|| "{}".into());
        let found = self.found(k, &query)?;
        let mut rows = vec![];
        for f in found.iter().skip(from).take(limit) {
            let mut row = self.row(*f);
            row["path"] = json!(self.path(*f));
            rows.push(row);
        }
        Ok(json!({
            "id": self.id(k), "text": self.said(k), "search": query::write(&search::filter_of(&query).unwrap_or_default()),
            "total": found.len(), "offset": from, "more": from.saturating_add(rows.len()) < found.len(), "rows": rows,
        }))
    }

    // --- what an app writes ----------------------------------------------------

    fn value_for(&mut self, d: &FieldDef, given: &Value) -> Said<Given> {
        if let Some(name) = given.get("node") {
            let k = self.node(name.as_str().filter(|n| !n.is_empty()).ok_or("node is needed.")?)?;
            return Ok(Given::Node(self.ws.shown(k)));
        }
        let said = match given {
            Value::String(s) => one_line(s),
            Value::Number(n) => n.to_string(),
            _ => return Err("a value is text, a number or {\"node\": id}.".into()),
        };
        if d.values == ValuesMode::Fixed {
            let options = self.ws.options(d);
            let named = |k: &&Key| self.ws.title(**k).to_lowercase() == said.trim().to_lowercase();
            return options.iter().find(named).map(|k| Given::Node(*k)).ok_or_else(|| {
                let names: Vec<String> = self.options(d).into_iter().take(10).collect();
                format!("“{said}” is none of {}’s options: {}.", d.name, names.join(", "))
            });
        }
        if d.values == ValuesMode::Nodes {
            return Err(format!("“{said}” is text, and {} takes a node: give its id as node.", d.name));
        }
        if d.kind == "number" && said.trim().parse::<f64>().is_err() {
            return Err(format!("“{said}” is no number, and {} takes one.", d.name));
        }
        if d.kind == "date" {
            let day = day_of(said.trim())?.map(dates::org_date).or_else(|| dates::read_org_date(&said).map(|_| said.clone()));
            return day.map(Given::Line).ok_or_else(|| format!("“{said}” is no date: write YYYY-MM-DD."));
        }
        Ok(Given::Line(said))
    }

    fn lines(&mut self, values: Vec<Given>) -> Vec<String> {
        let mut out = vec![];
        for v in values {
            out.push(match v {
                Given::Line(l) => l,
                Given::Node(k) => {
                    self.own_id(k);
                    self.ws.link_to(k)
                }
            });
        }
        out
    }

    fn new_nodes(&mut self, given: &Value, depth: usize) -> Said<Vec<New>> {
        if depth > 4 {
            return Err("children go 4 levels deep at most.".into());
        }
        let mut out = vec![];
        for n in given.as_array().into_iter().flatten() {
            let mut fields = vec![];
            for (name, v) in n["properties"].as_object().into_iter().flatten() {
                let (id, _) = self.property_in(name)?;
                let d = self.definition(name).filter(|d| d.id == id).ok_or_else(|| no_property(name))?;
                let list = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
                if list.len() > 1 && !d.multi {
                    return Err(format!("{} holds one value.", d.name));
                }
                let values = list.iter().map(|v| self.value_for(&d, v)).collect::<Said<_>>()?;
                fields.push((d, values));
            }
            out.push(New {
                text: one_line(text(n, "text")?),
                note: n["note"].as_str().map(str::to_string),
                tags: n["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| self.tag_in(t)).filter(|t| !t.is_empty()).collect(),
                fields,
                task: match n["task"].as_str() {
                    None => None,
                    Some("open") => Some(Task::Todo),
                    Some("done") => Some(Task::Done),
                    _ => return Err("task takes one of: open, done.".into()),
                },
                below: self.new_nodes(&n["children"], depth + 1)?,
            });
        }
        Ok(out)
    }

    /// Makes nodes under a parent. A node that is one link to another is one more place of it.
    fn make(&mut self, app: &str, parent: Key, at: usize, new: Vec<New>, made: &mut Vec<Value>) {
        for (i, n) in new.into_iter().enumerate() {
            let at = at.saturating_add(i);
            let bare = n.note.is_none() && n.tags.is_empty() && n.fields.is_empty() && n.task.is_none() && n.below.is_empty();
            if let Some(node) = org::sole_link(&n.text).filter(|_| bare).and_then(|id| self.ws.find(id))
                && self.ws.place_also(node, parent, at).is_some()
            {
                made.push(json!({ "id": self.ws.id(node), "text": self.ws.title(node), "newPlace": true }));
                continue;
            }
            let k = self.ws.new_row(parent, at, &n.text);
            self.ws.set_setting(k, "ORIGIN", Some(&format!("mcp {app}")));
            made.push(json!({ "id": self.ws.id(k), "text": inline::plain(&n.text) }));
            if let Some(note) = &n.note {
                self.ws.set_note(k, note);
            }
            if n.task.is_some() {
                self.ws.set_box(k, n.task);
            }
            for t in &n.tags {
                self.ws.add_tag(k, t);
            }
            for (d, values) in n.fields {
                let lines = self.lines(values);
                self.ws.set_field(k, &d.id, &lines);
            }
            self.make(app, k, usize::MAX, n.below, made);
        }
    }

    fn add_nodes(&mut self, app: &str, x: &Value) -> Said<Value> {
        let new = self.new_nodes(&x["nodes"], 1)?;
        if new.is_empty() {
            return Err("nodes is needed.".into());
        }
        let parent = self.under(x)?;
        let mut made = vec![];
        self.make(app, parent, end(x), new, &mut made);
        Ok(json!({ "parent": { "id": self.id(parent), "text": self.ws.title(parent) }, "made": made }))
    }

    /// The parent a tool names, with an id of its own, its day made.
    fn under(&mut self, x: &Value) -> Said<Key> {
        let parent = self.parent(text(x, "parent")?, true)?.ok_or("parent is needed.")?;
        let parent = self.ws.shown(parent);
        self.own_id(parent);
        Ok(parent)
    }

    fn edit_node(&mut self, x: &Value) -> Said<Value> {
        let (new, note) = (x["text"].as_str(), x["note"].as_str());
        if new.is_none() && note.is_none() {
            return Err("text or note is needed.".into());
        }
        let k = self.changing(x)?;
        let path = self.ws.path_of(self.ws.place(k).map_or(k, |p| p.0)).unwrap_or("").to_string();
        if new.is_some() && (path.starts_with("calendar/") || matches!(path.as_str(), "tags.org" | "properties.org")) {
            return Err("A day, a tag and a property are named in Aleph, not here.".into());
        }
        if let Some(t) = new {
            let code = self.ws.block(k).is_code() || self.ws.block(k).is_quote();
            self.ws.set_text(k, &if code { t.to_string() } else { one_line(t) });
        }
        if let Some(n) = note {
            self.ws.set_note(k, n);
        }
        Ok(self.row(k))
    }

    fn move_node(&mut self, x: &Value) -> Said<Value> {
        let k = self.node(text(x, "id")?)?;
        self.not_kept(k, "moved")?;
        let to = text(x, "to")?.to_string();
        self.parent(&to, false)?;
        let mut places = self.places(k);
        if let Some(from) = x["from"].as_str() {
            let from = self.node_or_day(from)?;
            places.retain(|p| self.ws.place(*p).is_some_and(|p| self.ws.shown(p.0) == from));
        }
        let [place] = places[..] else {
            let n = places.len();
            return Err(format!("{} has {n} places{}", self.label(k), if x["from"].is_string() { " there." } else { ": name the one it leaves with from." }));
        };
        self.own_id(k);
        let to = self.parent(&to, true)?.ok_or("to is needed.")?;
        let to = self.ws.shown(to);
        self.own_id(to);
        if !self.ws.move_to(place, to, end(x)) {
            return Err("A node can't go under itself.".into());
        }
        self.ws.settle_filing(k);
        Ok(Value::String(format!("moved {} under {}", self.label(k), self.label(to))))
    }

    /// Refuses a node that Aleph keeps where it is.
    fn not_kept(&self, k: Key, what: &str) -> Said<()> {
        let path = self.ws.path_of(self.ws.root_of(k)).unwrap_or("");
        let day = path.starts_with("calendar/") && dates::read_day(&self.ws.block(k).content).is_some();
        if self.ws.is_file(k) || day || matches!(path, "tags.org" | "properties.org" | "favorites.org") {
            return Err(format!("A page, a day, a tag and a property are {what} in Aleph, not here."));
        }
        Ok(())
    }

    fn delete_node(&mut self, x: &Value) -> Said<Value> {
        let k = self.node(text(x, "id")?)?;
        self.not_kept(k, "deleted")?;
        let said = format!("deleted {}: it is in the Trash", self.label(k));
        self.own_id(k);
        self.ws.delete(k);
        Ok(Value::String(said))
    }

    fn set_property(&mut self, x: &Value) -> Said<Value> {
        let name = text(x, "property")?.trim().to_string();
        let given = if x["node"].is_string() { json!({ "node": x["node"] }) } else { x["value"].clone() };
        if given.is_null() || given == "" {
            return Err("value or node is needed.".into());
        }
        self.node_or_day(text(x, "id")?)?;
        let known = self.definition(&name);
        if let Some(d) = &known {
            self.property_in(&d.name)?;
        } else if slug(&name).is_none() {
            return Err(format!("“{name}” is no name for a property."));
        }
        // One no property has is made, a Text one that holds several values.
        let plain = FieldDef { key: self.ws.home(), id: String::new(), name: name.clone(), kind: "free".into(), multi: true, values: ValuesMode::Freeform, default: None, set_by: None, inverse: None, part_of: false, part_of_for: vec![], inverse_for: vec![] };
        let value = self.value_for(known.as_ref().unwrap_or(&plain), &given)?;
        let k = self.changing(x)?;
        let id = match &known {
            Some(d) => d.id.clone(),
            None => {
                let id = self.ws.ensure_field(&name, "free");
                if let Some(d) = self.ws.find(&id) {
                    self.ws.set_setting(d, "MULTI", None);
                }
                id
            }
        };
        let mut values = self.lines(vec![value]);
        if known.as_ref().is_none_or(|d| d.multi) {
            let had = self.ws.own_fields(k).into_iter().find(|f| f.def.as_ref() == Some(&id)).map(|f| f.values).unwrap_or_default();
            if had.contains(&values[0]) {
                values.clear();
            }
            values.splice(0..0, had);
        }
        self.ws.set_field(k, &id, &values);
        let values: Vec<String> = values.iter().map(|v| inline::plain(v)).collect();
        Ok(Value::String(format!("{} of {}: {}", known.map_or(name, |d| d.name), self.label(k), values.join(", "))))
    }

    fn add_search_node(&mut self, app: &str, x: &Value) -> Said<Value> {
        let filter = query::read(self, &x["query"])?;
        let parent = self.under(x)?;
        let k = self.ws.new_row(parent, end(x), &one_line(x["title"].as_str().unwrap_or("")));
        self.ws.set_setting(k, "ORIGIN", Some(&format!("mcp {app}")));
        self.ws.turn_into(k, Some("search"));
        self.ws.set_filter(k, &filter);
        let mut out = self.search_page(k, 0, 20)?;
        out["parent"] = json!({ "id": self.id(parent), "text": self.ws.title(parent) });
        Ok(out)
    }
}

fn no_property(name: &str) -> String {
    format!("no property named “{name}”. tags_and_properties lists the workspace’s properties.")
}
