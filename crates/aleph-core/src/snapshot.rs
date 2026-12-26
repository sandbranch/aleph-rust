//! The workspace as Aleph's iPhone app reads it: `.aleph/snapshot.json`,
//! written whole beside the Org files, which the phone never opens. Its format
//! is Aleph's (`docs/formats/snapshot-and-captures.md` there), and the tests
//! hold what is written here to what Aleph itself writes of the same files.
//!
//! Left out, as the format allows: the icons and previews of web pages, and
//! the language of a code block that names none, which Aleph guesses.

use crate::doc::{HOME_ID, Key, LEVELS, Workspace};
use crate::fields::{FieldDef, split_values};
use crate::formula::eval::Arg;
use crate::formula::{Value as Worked, displayed, spans};
use crate::inline::{self, Target};
use crate::org::{self, Task};
use crate::view::{Layout, SortBy, View};
use crate::{dates, search, sentence, shape};
use chrono::{Datelike, Local, NaiveDateTime, TimeZone};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

pub const FILE: &str = ".aleph/snapshot.json";
const STOPPED: &str = ".aleph/snapshot-stopped.json";
/// With more nodes than this Aleph writes none, and the phone says why.
const MOST: usize = 400_000;
/// How many of a formula's items go with it.
const ITEMS: usize = 200;

const ROOT: &str = "00000000-0000-0000-0000-000000000001";
const LIBRARY: &str = "00000000-0000-0000-0000-000000000002";
const CALENDAR: &str = "00000000-0000-0000-0000-000000000003";
const TAGS: &str = "00000000-0000-0000-0000-000000000004";
const PROPERTIES: &str = "00000000-0000-0000-0000-000000000005";
const FAVORITES: &str = "00000000-0000-0000-0000-000000000006";

/// A row of a list: the node it shows, and whether it was put there with `@`.
#[derive(Clone)]
struct Row {
    id: String,
    named: bool,
}

/// One value of a field: a node, or a text that is no node's.
enum Held {
    Node(Key),
    Text(String),
}

/// What an entry is of.
#[derive(Clone)]
enum Of {
    Node(Key),
    /// A list no heading holds: the Library, the Calendar and its years, and the node over all.
    List(String, Option<Key>),
    /// A value written on its holder's line.
    Text(String, Key),
}

struct Entry {
    of: Of,
    rows: Vec<Row>,
    fields: Vec<(String, Vec<String>)>,
}

/// The hash Aleph knows the files by (`folderHash`): each path and its blob, as git names one.
pub fn hash_of(texts: &BTreeMap<String, String>) -> String {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let mut all = Sha256::new();
    for (path, text) in texts.iter().filter(|(p, _)| *p != crate::doc::TRASH) {
        let blob = Sha1::new().chain_update(format!("blob {}\0", text.len())).chain_update(text).finalize();
        all.update(format!("{path} {}\n", hex(&blob)));
    }
    hex(&all.finalize())
}

/// The files' hash that the snapshot in a folder was made from.
pub fn made_from(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
    let at = text.find("\"orgSha256\":\"")? + 13;
    text.get(at..at + 64).map(str::to_string)
}

/// Writes a workspace's snapshot beside its files, whole or not at all.
pub fn write(ws: &Workspace) -> std::io::Result<()> {
    let now = Local::now().timestamp_millis();
    let stopped = ws.dir.join(STOPPED);
    if ws.len() > MOST {
        let known = std::fs::read_to_string(&stopped).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if known.is_some_and(|k| k["limit"] == MOST) {
            return Ok(());
        }
        let said = json!({ "version": 1, "writtenAt": now, "blocks": ws.len(), "limit": MOST });
        return crate::doc::write_whole(&stopped, &format!("{said}\n"));
    }
    let mut out = build(ws);
    out["writtenAt"] = json!(now);
    crate::doc::write_whole(&ws.dir.join(FILE), &format!("{out}\n"))?;
    match std::fs::remove_file(&stopped) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The snapshot of a workspace as it stands. A search by meaning lists what
/// [`Workspace::answers`] holds for it, and nothing when it holds nothing.
pub fn build(ws: &Workspace) -> Value {
    let mut b = Build { ws, defs: ws.definitions(), ids: HashMap::new(), entries: BTreeMap::new(), order: vec![], lists: HashMap::new(), refs: HashMap::new(), stood: HashMap::new() };
    b.walk();
    b.write()
}

struct Build<'a> {
    ws: &'a Workspace,
    defs: Vec<FieldDef>,
    /// The ids given to headings that have none of their own.
    ids: HashMap<Key, String>,
    entries: BTreeMap<String, Entry>,
    order: Vec<String>,
    /// The lists each node is a row of.
    lists: HashMap<String, Vec<(String, bool)>>,
    /// How many values name each node.
    refs: HashMap<String, usize>,
    /// How many places a node has by rows that stand in for it.
    stood: HashMap<String, usize>,
}

/// An id made of what a heading says and where it stands, so that the next snapshot gives it the same.
fn made_id(above: &str, says: &str, nth: usize) -> String {
    let h = Sha1::new().chain_update(format!("{above}\n{says}\n{nth}")).finalize();
    let mut b: [u8; 16] = std::array::from_fn(|i| h[i]);
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    let s: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &s[..8], &s[8..12], &s[12..16], &s[16..20], &s[20..])
}

fn millis(at: NaiveDateTime) -> i64 {
    let ms = Local.from_local_datetime(&at).earliest().map_or_else(|| at.and_utc().timestamp_millis(), |t| t.timestamp_millis());
    ms.div_euclid(60_000) * 60_000
}

/// `Energy level` for `energy_level` (`formatPropertyName`).
fn label(name: &str) -> String {
    let words = name.split(|c: char| c.is_whitespace() || c == '-' || c == '_').filter(|w| !w.is_empty());
    let up = |w: &str| w.chars().next().into_iter().flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
    words.map(up).collect::<Vec<_>>().join(" ")
}

/// A date value's point, `2026-10-08T14:00`, or the two of a range joined by `/`.
fn date_value(text: &str) -> Option<String> {
    let (from, to) = dates::read_org_date(text)?;
    Some(if from == to { from } else { format!("{from}/{to}") })
}

/// The one file a text is nothing but a link to.
fn sole_file(text: &str) -> Option<String> {
    let t = text.trim();
    match inline::link_at(t, 0).filter(|l| l.end == t.len())?.target {
        Target::File(path) => Some(path),
        _ => None,
    }
}

fn ends_in(path: &str, kinds: &[&str]) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| kinds.contains(&e.to_lowercase().as_str()))
}

fn is_image(path: &str) -> bool {
    ends_in(path, &["png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "bmp", "ico", "heic", "heif", "tif", "tiff"])
}

fn is_video(path: &str) -> bool {
    ends_in(path, &["mp4", "mov", "webm", "m4v", "mkv", "ogv"])
}

/// The language the phone colors a code block with, by the word its header holds.
fn code_language(header: Option<&str>) -> Option<&'static str> {
    Some(match header?.split_whitespace().next()?.to_lowercase().as_str() {
        "sh" | "shell" | "bash" | "zsh" => "bash",
        "c" => "c",
        "c++" | "cpp" => "cpp",
        "css" => "css",
        "emacs-lisp" | "elisp" | "lisp" => "lisp",
        "go" | "golang" => "go",
        "html" | "xml" | "nxml" | "mhtml" | "svg" => "xml",
        "java" => "java",
        "js" | "javascript" | "jsx" | "node" => "javascript",
        "json" => "json",
        "markdown" | "md" => "markdown",
        "python" | "py" | "python3" => "python",
        "rust" | "rs" => "rust",
        "sql" | "sqlite" | "postgresql" | "mysql" => "sql",
        "typescript" | "ts" | "tsx" => "typescript",
        "yaml" | "yml" => "yaml",
        _ => return None,
    })
}

/// A formula as it reads: its links by their names, in brackets when it is a row of its own.
fn formula_text(text: &str, brackets: bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        if let Some(l) = inline::link_at(text, i) {
            out += &if brackets && matches!(l.target, Target::Node(_)) { format!("[[{}]]", l.label) } else { l.label };
            i = l.end;
            continue;
        }
        if c != inline::ZWSP {
            out.push(c);
        }
        i += c.len_utf8();
    }
    out
}

/// The nodes a formula links, each once.
fn links_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in inline::node_ids(text) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// What a formula came to, as its row or its sentence shows it.
fn worked(value: &Arg, out: &mut Map<String, Value>) {
    match value {
        Arg::One { value: Worked::Fail(f), .. } => out.insert("error".into(), json!({ "token": f.code(), "words": f.words() })),
        v => out.insert("value".into(), json!(v.show())),
    };
}

fn put(out: &mut Map<String, Value>, key: &str, value: impl Into<Value>) {
    out.insert(key.to_string(), value.into());
}

fn put_list(out: &mut Map<String, Value>, key: &str, list: Vec<String>) {
    if !list.is_empty() {
        put(out, key, list);
    }
}

impl Build<'_> {
    // --- what the workspace holds --------------------------------------------------

    /// The id a node goes by here: its own, its file's, or one made for it.
    fn id(&mut self, key: Key) -> String {
        if let Some(id) = self.ids.get(&key) {
            return id.clone();
        }
        let ws = self.ws;
        let id = match (ws.id(key), ws.node(key).parent) {
            (Some(id), _) if ws.find(id) == Some(key) => id.to_string(),
            (_, None) => ws.path_of(key).and_then(|p| p.strip_prefix("calendar/")?.strip_suffix(".org")).and_then(dates::read_month).map_or_else(|| ROOT.into(), dates::month_id),
            (_, Some(parent)) => {
                let day = ws.level_of_calendar(key).and_then(|_| dates::read_day(&ws.block(key).content)).map(dates::day_id).filter(|id| ws.find(id).is_none());
                day.unwrap_or_else(|| {
                    let above = self.id(parent);
                    let says = |k: Key| (ws.block(k).content.as_str(), ws.block(k).kind.as_deref());
                    let nth = ws.node(parent).children.iter().take_while(|k| **k != key).filter(|k| says(**k) == says(key)).count();
                    made_id(&above, &format!("{:?}", says(key)), nth)
                })
            }
        };
        self.ids.insert(key, id.clone());
        id
    }

    /// The rows under a heading, each node once: its own row, or the last line that names it.
    fn rows_of(&mut self, lines: Vec<Key>) -> (Vec<Row>, Vec<Key>) {
        let ws = self.ws;
        let lines: Vec<Key> = lines.into_iter().filter(|k| ws.block(*k).kind.as_deref() != Some("properties") || ws.id(*k).is_some()).collect();
        let shown: Vec<Key> = lines.iter().map(|k| ws.shown(*k)).collect();
        let (mut rows, mut nodes) = (vec![], vec![]);
        for (i, (line, node)) in lines.iter().zip(&shown).enumerate() {
            let own = lines.contains(node);
            if (own && line != node) || (!own && shown[i + 1..].contains(node)) {
                continue;
            }
            rows.push(Row { id: self.id(*node), named: line != node && ws.block(*line).content.trim_start().starts_with("[[ref:") });
            nodes.push(*node);
        }
        (rows, nodes)
    }

    /// The values a node holds, by the field's id, or by its key when no definition names it.
    fn values_of(&self, key: Key) -> Vec<(String, Vec<Held>)> {
        let ws = self.ws;
        let mut out: Vec<(String, Vec<Held>)> = vec![];
        let mut add = |field: String, values: Vec<Held>| match out.iter_mut().find(|f| f.0 == field) {
            Some(f) => f.1.extend(values),
            None => out.push((field, values)),
        };
        let read = |text: String| match org::sole_link(&text) {
            Some(id) => ws.find(id).map(Held::Node),
            None => (!text.trim().is_empty()).then_some(Held::Text(text)),
        };
        for (k, v) in &ws.block(key).properties {
            let field = ws.resolve_key(k, &self.defs).map_or_else(|| format!("key:{k}"), |d| d.id.clone());
            add(field, split_values(v).into_iter().filter_map(read).collect());
        }
        if let Some(outline) = ws.held(key, "properties") {
            for p in &ws.node(outline).children {
                let (def, name) = ws.heading_field(*p, &self.defs);
                let values = ws.node(*p).children.iter().filter_map(|v| {
                    let b = ws.block(*v);
                    if b.id.is_some() || !ws.node(*v).children.is_empty() {
                        return (!b.content.trim().is_empty()).then_some(Held::Node(*v));
                    }
                    read(b.content.clone())
                });
                add(def.unwrap_or_else(|| format!("key:{name}")), values.collect());
            }
        }
        // A task's box is the truth, and the field its tag maps to it follows.
        if let Some((field, value)) = ws.box_value(key) {
            let values: Vec<Held> = read(value).into_iter().collect();
            match out.iter_mut().find(|f| f.0 == field) {
                Some(f) => f.1 = values,
                None => out.push((field, values)),
            }
        }
        // What a formula sets is worked out, whatever the node held before.
        out.retain(|(f, v)| !v.is_empty() && !self.defs.iter().any(|d| d.id == *f && d.set_by.as_deref() == Some("formula")));
        out
    }

    fn enter(&mut self, id: String, of: Of, lines: Vec<Key>) -> Vec<Key> {
        let (rows, mut next) = self.rows_of(lines);
        let mut fields = vec![];
        if let Of::Node(key) = of {
            for (field, held) in self.values_of(key) {
                let mut values = vec![];
                for (n, v) in held.into_iter().enumerate() {
                    let vid = match v {
                        Held::Node(k) => {
                            next.push(k);
                            self.id(k)
                        }
                        Held::Text(text) => {
                            let vid = made_id(&id, &format!("{field}\n{text}"), n);
                            self.order.push(vid.clone());
                            self.entries.insert(vid.clone(), Entry { of: Of::Text(text, key), rows: vec![], fields: vec![] });
                            vid
                        }
                    };
                    *self.refs.entry(vid.clone()).or_default() += 1;
                    values.push(vid);
                }
                fields.push((field, values));
            }
        }
        for r in &rows {
            self.lists.entry(r.id.clone()).or_default().push((id.clone(), r.named));
        }
        self.order.push(id.clone());
        self.entries.insert(id, Entry { of, rows, fields });
        next
    }

    fn walk(&mut self) {
        let ws = self.ws;
        let files = ws.roots();
        let of = |path: &str| ws.root(path);
        let under = |path: &str| of(path).map(|k| ws.node(k).children.clone()).unwrap_or_default();
        let mut open: Vec<Key> = vec![];

        // The Calendar's years hold its months, and a month's file its days.
        let mut years: BTreeMap<i32, Vec<Key>> = BTreeMap::new();
        for (path, root) in &files {
            let Some(stem) = path.strip_prefix("calendar/").and_then(|p| p.strip_suffix(".org")) else { continue };
            match dates::read_month(stem) {
                Some(m) => years.entry(m.year()).or_default().push(*root),
                None => drop(stem.parse().map(|y| years.entry(y).or_default())),
            }
        }
        let mut calendar = vec![];
        for (year, months) in years.into_iter().rev() {
            let file = of(&format!("calendar/{year:04}.org"));
            let id = file.and_then(|k| ws.id(k)).map_or_else(|| dates::year_id(year), str::to_string);
            let own = file.map(|k| ws.node(k).children.clone()).unwrap_or_default();
            open.extend(self.enter(id.clone(), Of::List(format!("{year}"), file), months.into_iter().chain(own).collect()));
            calendar.insert(0, Row { id: id.clone(), named: false });
            self.lists.entry(id).or_default().push((CALENDAR.into(), false));
        }
        self.order.push(CALENDAR.into());
        self.entries.insert(CALENDAR.into(), Entry { of: Of::List("Calendar".into(), of("calendar.org")), rows: calendar, fields: vec![] });

        let library: Vec<Key> = files.iter().filter(|(p, _)| p.starts_with("library")).flat_map(|(_, r)| ws.node(*r).children.clone()).collect();
        open.extend(self.enter(LIBRARY.into(), Of::List("Library".into(), of("library.org")), library));
        for (id, name, path) in [(TAGS, "Tags", "tags.org"), (PROPERTIES, "Properties", "properties.org"), (FAVORITES, "Favorites", "favorites.org")] {
            open.extend(self.enter(id.into(), Of::List(name.into(), of(path)), under(path)));
        }
        open.push(ws.home());
        let tops = [HOME_ID, LIBRARY, CALENDAR, TAGS, PROPERTIES, FAVORITES].map(|id| Row { id: id.into(), named: false }).to_vec();
        self.order.push(ROOT.into());
        self.entries.insert(ROOT.into(), Entry { of: Of::List("Root".into(), None), rows: tops, fields: vec![] });

        while let Some(key) = open.pop() {
            let id = self.id(key);
            if !self.entries.contains_key(&id) {
                open.extend(self.enter(id, Of::Node(key), ws.node(key).children.clone()));
            }
        }
    }

    fn holds(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    fn key_of(&self, id: &str) -> Option<Key> {
        match self.entries.get(id)?.of {
            Of::Node(k) => Some(k),
            _ => None,
        }
    }

    /// The file a picture's setting links to.
    fn cover(&self, key: Key) -> Option<String> {
        let said = self.ws.setting(key, "COVER")?;
        Some(sole_file(&said).unwrap_or(said))
    }

    /// The node a list or a node is of.
    fn head(&self, id: &str) -> Option<Key> {
        match self.entries.get(id)?.of {
            Of::Node(k) => Some(k),
            Of::List(_, k) => k,
            Of::Text(..) => None,
        }
    }

    // --- a node --------------------------------------------------------------------

    fn created(&self, key: Key) -> i64 {
        let ws = self.ws;
        let mut at = Some(key);
        while let Some(k) = at {
            // The Calendar's own nodes are as old as what they stand for.
            let b = ws.block(k);
            let of = match ws.level_of_calendar(k) {
                Some("day") => dates::read_day(&b.content),
                Some(level) => ws.path_of(k).and_then(|p| p.strip_prefix("calendar/")?.strip_suffix(".org")).and_then(|s| if level == "month" { dates::read_month(s) } else { chrono::NaiveDate::from_ymd_opt(s.parse().ok()?, 1, 1) }),
                None => None,
            };
            if let Some(d) = of.filter(|_| b.created.is_none()) {
                return millis(d.and_time(chrono::NaiveTime::MIN));
            }
            let read = dates::read_moment(&dates::created_order(b.created.as_deref(), b.id.as_deref())).or_else(|| search::created(ws, k));
            if let Some(m) = read {
                return millis(m);
            }
            at = ws.node(k).parent;
        }
        ws.block(ws.home()).created.as_deref().and_then(|c| dates::read_moment(&dates::created_order(Some(c), None))).map_or(0, millis)
    }

    fn updated(&self, key: Key) -> Option<i64> {
        self.ws.setting(key, "UPDATED").and_then(|t| dates::read_moment(&dates::created_order(Some(&t), None))).map(millis)
    }

    fn title(&self, id: &str) -> String {
        match &self.entries[id].of {
            Of::List(name, _) => name.clone(),
            Of::Text(text, _) => self.title_of(text),
            Of::Node(k) => {
                let b = self.ws.block(*k);
                if b.is_code() {
                    return b.content.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").into();
                }
                if b.kind.as_deref() == Some("formula") {
                    return formula_text(&displayed(&b.content), true);
                }
                let t = self.title_of(&b.content);
                if b.is_search() && t.trim().is_empty() { "Untitled search".into() } else { t }
            }
        }
    }

    fn title_of(&self, text: &str) -> String {
        dates::org_date_label(text).unwrap_or_else(|| self.runs(None, text).iter().map(|r| r["s"].as_str().unwrap_or("")).collect())
    }

    /// A text in its pieces, a formula in it one of its own.
    fn runs(&self, of: Option<Key>, text: &str) -> Vec<Value> {
        // Each formula stands as one sign while the marks around it are read.
        let formulas = spans(text);
        let sign = |i: usize| char::from_u32(0xF0000 + i as u32).unwrap_or('\u{F0000}');
        let mut plain = String::new();
        let mut at = 0;
        for (i, (from, to)) in formulas.iter().enumerate() {
            plain += &text[at..*from];
            plain.push(sign(i));
            at = *to;
        }
        plain += &text[at..];
        let mut out: Vec<Value> = vec![];
        for p in inline::pieces(&plain) {
            let s = p.style;
            let em: Vec<&str> = [(s.bold, "bold"), (s.italic, "italic"), (s.underline, "underline"), (s.strike, "strike"), (s.highlight, "highlight")].into_iter().filter(|e| e.0).map(|e| e.1).collect();
            let mut run = |mut r: Value| {
                if !em.is_empty() {
                    r["em"] = json!(em);
                }
                match out.last_mut() {
                    Some(l) if [&*l, &r].iter().all(|r| r["t"] == "text" && r["formula"].is_null()) && l["em"] == r["em"] => l["s"] = json!(format!("{}{}", l["s"].as_str().unwrap_or(""), r["s"].as_str().unwrap_or(""))),
                    _ => out.push(r),
                }
            };
            let label = p.text;
            match p.link {
                Some(Target::Node(id)) if self.holds(&id) => run(json!({ "t": "link", "s": if label.is_empty() { self.name(&id) } else { label }, "id": id })),
                // An address in the text is a link only in brackets.
                Some(Target::Web(href)) if href != label || plain.contains(&format!("[[{href}]")) => run(json!({ "t": "web", "s": label, "href": href })),
                Some(Target::File(path)) => run(json!({ "t": "file", "s": label, "path": path })),
                _ if s.code => run(json!({ "t": "code", "s": label })),
                _ => {
                    let mut rest = label.as_str();
                    while let Some((i, at)) = (0..formulas.len()).filter_map(|i| Some((i, rest.find(sign(i))?))).min_by_key(|f| f.1) {
                        if at > 0 {
                            run(json!({ "t": "text", "s": &rest[..at] }));
                        }
                        rest = &rest[at + sign(i).len_utf8()..];
                        let body = &text[formulas[i].0 + 2..formulas[i].1 - 1];
                        let mut f = Map::new();
                        if let Some(k) = of {
                            worked(&self.ws.inline_value(k, body), &mut f);
                        }
                        put_list(&mut f, "links", links_of(body));
                        run(json!({ "t": "text", "s": format!("{{={}}}", formula_text(&displayed(&format!("={body}"))[1..], false)), "formula": f }));
                    }
                    if !rest.is_empty() {
                        run(json!({ "t": "text", "s": rest }));
                    }
                }
            }
        }
        out
    }

    /// A node's name, its links read no further: two that name each other end here.
    fn name(&self, id: &str) -> String {
        match &self.entries[id].of {
            Of::Node(k) => self.ws.title(*k),
            _ => self.title(id),
        }
    }

    /// Whether a node keeps to itself: a tag, a field, what they keep inside, and the Calendar.
    fn apart(&self, id: &str) -> bool {
        let Some(k) = self.key_of(id) else { return true };
        let ws = self.ws;
        let b = ws.block(k);
        let Some(parent) = ws.node(k).parent else { return true };
        matches!(ws.path_of(parent), Some("tags.org" | "properties.org"))
            || matches!(b.kind.as_deref(), Some("fields" | "template" | "options"))
            || ws.block(parent).kind.as_deref() == Some("options")
            || ws.level_of_calendar(k).is_some()
    }

    /// The node a row stands in for: its whole text is a link to it, with nothing else about it.
    fn stands_for(&self, id: &str) -> Option<String> {
        let k = self.key_of(id)?;
        let b = self.ws.block(k);
        let to = org::sole_link(&b.content).filter(|to| *to != id && !b.is_code() && b.tags.is_empty() && self.entries[id].rows.is_empty())?;
        self.holds(to).then(|| to.to_string())
    }

    fn rows_outside(&self, id: &str) -> usize {
        self.lists.get(id).map_or(0, |l| l.iter().filter(|(p, _)| p != LIBRARY && p != FAVORITES).count())
    }

    fn takes_look(&self, id: &str, key: Key) -> bool {
        let file = sole_file(&self.ws.block(key).content);
        let kept = self.ws.node(key).parent.is_some_and(|p| matches!(self.ws.path_of(p), Some("tags.org" | "properties.org")));
        !kept && self.ws.level_of_calendar(key).is_none() && !matches!(id, CALENDAR | TAGS | PROPERTIES) && !file.is_some_and(|f| is_image(&f) || is_video(&f))
    }

    fn view(&self, id: &str, key: Key, view: &View) -> Option<Value> {
        let known = |f: &str| self.defs.iter().any(|d| d.id == f);
        let mut out = Map::new();
        if let Some((by, desc)) = &view.sort
            && !(id == LIBRARY && *by == SortBy::Created && *desc)
        {
            let mut sort = Map::new();
            let word = match by {
                SortBy::Text => "text",
                SortBy::Created => "created",
                SortBy::Edited => "edited",
                SortBy::Field(f) => {
                    if known(f) {
                        put(&mut sort, "field", f.as_str());
                    }
                    "field"
                }
            };
            put(&mut sort, "by", word);
            if *desc {
                put(&mut sort, "desc", true);
            }
            put(&mut out, "sort", sort);
        }
        if let Some(g) = view.group.as_ref().filter(|g| known(g)) {
            put(&mut out, "group", g.as_str());
        }
        if let Some(show) = &view.show {
            put(&mut out, "show", show.iter().filter(|f| known(f)).cloned().collect::<Vec<_>>());
        }
        let numbered = !matches!(view.layout, Layout::Tabs | Layout::Cards) && self.ws.setting(key, "NUMBERED").is_some_and(|v| v.trim() == "t");
        for (name, yes) in [("hideDone", view.hide_done), ("paths", view.show_path), ("numbered", numbered)] {
            if yes {
                put(&mut out, name, true);
            }
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }

    /// What a Cards list's cards draw beside their text: a picture, and the fields they show.
    fn cards(&self, key: Key, view: &View, cards: &[String]) -> Option<Value> {
        let said = self.ws.setting(key, "CARD_PICTURE").unwrap_or_default();
        let mut words: Vec<&str> = said.split_whitespace().collect();
        let fit = words.last().is_some_and(|w| w.eq_ignore_ascii_case("fit"));
        if fit {
            words.pop();
        }
        let field = match words[..] {
            [f, key] if f.eq_ignore_ascii_case("field") => self.ws.resolve_key(key, &self.defs).map(|d| d.id.clone()),
            _ => None,
        };
        let (mut pictures, mut fields) = (Map::new(), Map::new());
        for id in cards {
            let Some(k) = self.key_of(id) else { continue };
            let held = &self.entries[id].fields;
            let picture = match (&field, &words[..]) {
                (Some(f), _) => held.iter().filter(|h| h.0 == *f).flat_map(|h| &h.1).find_map(|v| match &self.entries[v].of {
                    Of::Node(k) => sole_file(&self.ws.block(*k).content),
                    Of::Text(t, _) => sole_file(t),
                    Of::List(..) => None,
                }.filter(|p| is_image(p))),
                (None, ["none"]) => None,
                (None, _) => self.cover(k).filter(|_| self.takes_look(id, k)),
            };
            if let Some(p) = picture {
                put(&mut pictures, id, p);
            }
            let shown: Vec<String> = match &view.show {
                Some(show) => show.iter().filter(|f| held.iter().any(|h| h.0 == **f) || self.computed(k, f).is_some()).cloned().collect(),
                None => held.iter().map(|h| h.0.clone()).filter(|f| !f.starts_with("key:")).take(3).collect(),
            };
            put_list(&mut fields, id, shown);
        }
        let mut out = Map::new();
        if fit {
            put(&mut out, "fit", true);
        }
        for (name, map) in [("pictures", pictures), ("fields", fields)] {
            if !map.is_empty() {
                put(&mut out, name, map);
            }
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }

    /// What a formula gives a node for a field, when it gives any.
    fn computed(&self, key: Key, field: &str) -> Option<String> {
        let def = self.defs.iter().find(|d| d.id == field && d.set_by.as_deref() == Some("formula"))?;
        self.ws.node(def.key).children.iter().find(|k| self.ws.block(**k).kind.as_deref() == Some("formula"))?;
        let given = || self.ws.carried(key).any(|t| self.ws.tag_fields(t).contains(&def.id));
        let has = || self.ws.own_fields_in(key, &self.defs).iter().any(|f| f.def.as_ref() == Some(&def.id));
        if !given() && !has() {
            return None;
        }
        match self.ws.set_value(key, field)? {
            Arg::One { value: Worked::Empty, .. } => None,
            Arg::One { value: Worked::Fail(f), .. } => Some(f.code().into()),
            v => Some(v.show()),
        }
    }

    /// A list's filter: how many rows match, of how many, and those shown under each node.
    fn filter(&self, id: &str, filter: &Value) -> Option<Value> {
        let list = self.head(id)?;
        let test = search::Test::new(self.ws, Some(list), filter).ok()?;
        let matches = |id: &str| self.key_of(id).is_some_and(|k| test.holds(k));
        if id == LIBRARY {
            let rows = &self.entries[id].rows;
            let shown: Vec<&str> = rows.iter().map(|r| r.id.as_str()).filter(|r| matches(r)).collect();
            return Some(json!({ "matched": shown.len(), "total": rows.len(), "shown": if shown.is_empty() { json!({}) } else { json!({ LIBRARY: shown }) }, "ownRows": true }));
        }
        // Each row under the list once, however many ways lead to it.
        let mut rows: Vec<(&str, &str)> = vec![];
        let (mut lists, mut seen) = (vec![id], HashSet::from([id]));
        while let Some(parent) = lists.pop() {
            for r in &self.entries[parent].rows {
                rows.push((parent, &r.id));
                if seen.insert(&r.id) {
                    lists.push(&r.id);
                }
            }
        }
        let matched: Vec<&(&str, &str)> = rows.iter().filter(|r| matches(r.1)).collect();
        let mut shown: HashSet<(&str, &str)> = HashSet::new();
        let mut open: Vec<(&str, &str)> = matched.iter().map(|r| **r).collect();
        while let Some(r) = open.pop() {
            if shown.insert(r) && r.0 != id {
                open.extend(rows.iter().filter(|up| up.1 == r.0));
            }
        }
        let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for r in rows.iter().filter(|r| shown.contains(*r)) {
            by.entry(r.0).or_default().push(r.1);
        }
        Some(json!({ "matched": matched.len(), "total": rows.len(), "shown": by }))
    }

    fn orphan(&self, id: &str, key: Key, asked: &HashSet<String>) -> bool {
        self.rows_outside(id) == 0 && !self.refs.contains_key(id) && !asked.contains(id) && self.ws.mentions(key).is_empty()
    }

    fn node(&self, id: &str, orphans: &HashSet<String>) -> Value {
        let ws = self.ws;
        let entry = &self.entries[id];
        let mut out = Map::new();
        put(&mut out, "title", self.title(id));
        let (key, text) = match &entry.of {
            Of::Node(k) => (*k, None),
            Of::List(_, Some(k)) => (*k, None),
            Of::List(name, None) => {
                let at = name.parse().ok().and_then(|y| chrono::NaiveDate::from_ymd_opt(y, 1, 1)).and_then(|d| d.and_hms_opt(0, 0, 0)).map_or_else(|| self.created(ws.home()), millis);
                put(&mut out, "created", at);
                put(&mut out, "updated", at);
                self.lay_out(id, None, &mut out);
                return Value::Object(out);
            }
            Of::Text(text, holder) => (*holder, Some(text)),
        };
        let created = self.created(key);
        put(&mut out, "created", created);
        put(&mut out, "updated", if text.is_some() { created } else { self.updated(key).unwrap_or(created) });
        let own = matches!(entry.of, Of::Node(_));
        let b = ws.block(key);
        let content = text.unwrap_or(&b.content);
        let kind = b.kind.as_deref().filter(|k| own && ["search", "code", "quote", "trail", "formula", "options", "fields", "template"].contains(k));
        if kind.is_none()
            && let Some(date) = date_value(content)
        {
            put(&mut out, "date", date);
        }
        if kind == Some("code") {
            if !content.is_empty() {
                put(&mut out, "runs", json!([{ "t": "code", "s": content }]));
            }
            if let Some(l) = code_language(b.code_header.as_deref()) {
                put(&mut out, "codeLanguage", l);
            }
        } else if kind != Some("formula") && (own || text.is_some()) && !out.contains_key("date") {
            let runs = self.runs(own.then_some(key), content);
            if runs.iter().any(|r| r["t"] != "text" || !r["em"].is_null() || !r["formula"].is_null()) {
                put(&mut out, "runs", runs);
            }
        }
        if text.is_some() {
            return Value::Object(out);
        }
        if let Some(k) = kind {
            put(&mut out, "kind", k);
        }
        if !b.note.is_empty() {
            put(&mut out, "note", b.note.as_str());
        }
        if let Some(t) = b.task {
            put(&mut out, "task", if t == Task::Done { "done" } else { "todo" });
            if let Some(at) = search::closed(ws, key) {
                put(&mut out, "closedAt", millis(at));
            }
        }
        put_list(&mut out, "tags", b.tags.clone());
        put_list(&mut out, "aliases", ws.other_names(key));
        if self.takes_look(id, key) {
            for (name, set) in [("icon", ws.setting(key, "ICON")), ("cover", self.cover(key))] {
                if let Some(v) = set {
                    put(&mut out, name, v);
                }
            }
        }
        self.write_fields(entry, key, &mut out);
        if kind == Some("formula") {
            self.formula(key, &mut out);
        }
        if kind == Some("search") {
            let names = |id: &str| self.holds(id).then(|| self.title(id));
            put(&mut out, "searchLine", sentence::of(b.query.as_deref(), &names));
        }
        self.lay_out(id, Some(key), &mut out);
        if orphans.contains(id) {
            put(&mut out, "orphan", true);
        }
        self.belongs(id, key, &mut out);
        Value::Object(out)
    }

    fn write_fields(&self, entry: &Entry, key: Key, out: &mut Map<String, Value>) {
        let mut fields: Vec<Value> = vec![];
        for (field, values) in &entry.fields {
            let mut f = json!({ "field": field, "values": values });
            let section = self.defs.iter().find(|d| d.id == *field).and_then(|d| self.ws.heading_for(key, d));
            if let Some(s) = section {
                f["section"] = json!(s);
            }
            fields.push(f);
        }
        let mut formulas: Vec<&str> = self.defs.iter().filter(|d| d.set_by.as_deref() == Some("formula")).map(|d| d.id.as_str()).collect();
        formulas.sort_unstable();
        fields.extend(formulas.into_iter().filter_map(|f| Some(json!({ "field": f, "values": [self.computed(key, f)?] }))));
        if !fields.is_empty() {
            put(out, "fields", fields);
        }
    }

    fn formula(&self, key: Key, out: &mut Map<String, Value>) {
        let ws = self.ws;
        let content = &ws.block(key).content;
        let mut f = Map::new();
        if let Some((Some(name), _)) = crate::formula::parse::split(content) {
            put(&mut f, "name", formula_text(&name, false));
        }
        let value = ws.value_of(key);
        worked(&value, &mut f);
        if let Arg::Many(list) = &value {
            let first = list.items.len().min(ITEMS);
            let mut more = list.items.len() - first;
            match &list.nodes {
                Some(nodes) => {
                    let held: Vec<String> = nodes[..first].iter().filter_map(|k| ws.id(*k).or_else(|| self.ids.get(k).map(String::as_str))).filter(|id| self.holds(id)).map(str::to_string).collect();
                    more += first - held.len();
                    put_list(out, "results", held);
                }
                None => put_list(&mut f, "items", list.items[..first].iter().map(Worked::show).collect()),
            }
            if more > 0 {
                put(&mut f, "more", more);
            }
        }
        put_list(&mut f, "links", links_of(content));
        put(out, "formula", f);
    }

    /// A list's rows, what a search finds, and the view they are in.
    fn lay_out(&self, id: &str, key: Option<Key>, out: &mut Map<String, Value>) {
        let ws = self.ws;
        let rows = &self.entries[id].rows;
        let view = key.map(|k| ws.view(k)).unwrap_or_default();
        let bare = View { filter: None, ..view.clone() };
        let order = |ids: Vec<String>| -> Vec<String> {
            let Some(list) = key.filter(|_| bare.sort.is_some() || bare.group.is_some() || bare.hide_done) else { return ids };
            // Only a node takes a place in a view; every row under a sorted list is one.
            let by: HashMap<Key, &String> = ids.iter().filter_map(|i| Some((self.key_of(i)?, i))).collect();
            let keys: Vec<Key> = ids.iter().filter_map(|i| self.key_of(i)).collect();
            match ws.in_view(list, keys, &bare) {
                Ok(groups) => groups.into_iter().flat_map(|g| g.1).filter_map(|k| by.get(&k).map(|i| (*i).clone())).collect(),
                Err(_) => ids,
            }
        };
        let mut ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
        if id == LIBRARY && view.sort.is_none() {
            let at: HashMap<&String, i64> = ids.iter().map(|i| (i, self.key_of(i).map_or(0, |k| self.created(k)))).collect();
            let mut newest = ids.clone();
            newest.sort_by_key(|i| std::cmp::Reverse(at[i]));
            ids = newest;
        }
        let shown = order(ids);
        let named: HashMap<&str, bool> = rows.iter().map(|r| (r.id.as_str(), r.named)).collect();
        let list: Vec<Value> = shown
            .iter()
            .map(|r| {
                let many = |of: &str| self.rows_outside(of) + self.stood.get(of).copied().unwrap_or(0) + self.refs.get(of).copied().unwrap_or(0) >= 2;
                let own = many(r) && (!self.apart(r) || named[r.as_str()]);
                let other = self.stands_for(r).is_some_and(|t| many(&t) && !self.apart(&t));
                if id != LIBRARY && (own || other) { json!({ "id": r, "clone": true }) } else { json!({ "id": r }) }
            })
            .collect();
        if !list.is_empty() {
            put(out, "rows", list);
        }
        let kept: HashSet<&String> = shown.iter().collect();
        put_list(out, "hiddenRows", rows.iter().map(|r| &r.id).filter(|r| !kept.contains(r)).cloned().collect());
        let Some(key) = key else { return };
        let search = ws.block(key).is_search();
        let mut cards = shown;
        if search {
            let found = ws.block(key).query.as_deref().and_then(|q| search::run(ws, key, q).ok()).unwrap_or_default();
            let known: HashMap<Key, &str> = self.entries.iter().filter_map(|(i, e)| if let Of::Node(k) = e.of { Some((k, i.as_str())) } else { None }).collect();
            cards = order(found.iter().filter_map(|k| known.get(k).map(|i| i.to_string())).collect());
            put_list(out, "results", cards.clone());
        }
        match view.layout {
            Layout::Outline => {}
            Layout::Document => put(out, "layout", "document"),
            Layout::Tabs => put(out, "layout", "tabs"),
            Layout::Cards => {
                put(out, "layout", "cards");
                if let Some(c) = self.cards(key, &view, &cards) {
                    put(out, "cards", c);
                }
            }
        }
        if let Some(v) = self.view(id, key, &view) {
            put(out, "view", v);
        }
        if let Some(f) = view.filter.as_ref().filter(|_| !search).and_then(|f| self.filter(id, f)) {
            put(out, "filter", f);
        }
    }

    /// Where a node stands, where it was made, and what its tags and the Calendar's say of it.
    fn belongs(&self, id: &str, key: Key, out: &mut Map<String, Value>) {
        let ws = self.ws;
        let mut places: Vec<(i64, &String)> = self.lists.get(id).into_iter().flatten().filter(|(p, _)| p != LIBRARY && p != FAVORITES).map(|(p, _)| (self.head(p).map_or(0, |k| self.created(k)), p)).collect();
        if places.len() >= 2 {
            places.sort();
            put_list(out, "places", places.into_iter().map(|p| p.1.clone()).collect());
        }
        if let Some((lat, lon)) = ws.point(key) {
            put(out, "coordinates", json!([lat, lon]));
        } else if let Some(at) = ws.setting(key, "MADE_AT").and_then(|v| inline::node_ids(&v).next()).filter(|at| self.holds(at)) {
            put(out, "madeAt", at);
        }
        if let Some(tag) = ws.level_of_calendar(key).and_then(|l| ws.calendar_tag(l)) {
            put(out, "implied", json!([tag]));
        }
        let hidden = ws.setting(key, "HIDDEN").unwrap_or_default();
        put_list(out, "hidden", hidden.split_whitespace().filter_map(|k| ws.resolve_key(k, &self.defs)).map(|d| d.id.clone()).collect());
        if let Some(from) = ws.setting(key, "TEMPLATE_SOURCE").map(|v| links_of(&v).pop().unwrap_or(v)).filter(|s| self.holds(s)) {
            put(out, "templateSource", from);
        }
        put_list(out, "templateDeleted", ws.setting(key, "TEMPLATE_DELETED").iter().flat_map(|v| inline::node_ids(v)).filter(|s| self.holds(s)).collect());
    }

    // --- the whole -----------------------------------------------------------------

    /// A tag's fields and whether each is required: those of the tags it
    /// extends first, the farthest before the nearest, then its own.
    fn tag_fields(&self, tag: &str) -> Vec<Value> {
        let ws = self.ws;
        let mut line: Vec<(String, usize)> = vec![(tag.into(), 0)];
        let mut at = 0;
        while at < line.len() {
            let (t, depth) = line[at].clone();
            for up in ws.tag_node(&t).map(|k| ws.repeated(k, "EXTENDS")).unwrap_or_default().iter().flat_map(|e| e.split_whitespace()) {
                if !line.iter().any(|l| l.0 == up) {
                    line.push((up.into(), depth + 1));
                }
            }
            at += 1;
        }
        // The nearest tag that names a field says where it is listed and whether it is required.
        let mut near: Vec<(String, usize, bool)> = vec![];
        for (t, depth) in &line {
            let Some(held) = ws.tag_node(t).and_then(|k| ws.held(k, "fields")) else { continue };
            let required = ws.setting(held, "REQUIRED").unwrap_or_default();
            let required: Vec<&str> = required.split_whitespace().filter_map(|k| ws.resolve_key(k, &self.defs)).map(|d| d.id.as_str()).collect();
            for f in ws.node(held).children.iter().filter_map(|k| ws.block(*k).placement.clone()) {
                let must = required.contains(&f.as_str());
                match near.iter_mut().find(|n| n.0 == f) {
                    Some(n) => n.2 |= must && n.1 == *depth,
                    None => near.push((f, *depth, must)),
                }
            }
        }
        near.sort_by_key(|n| std::cmp::Reverse(n.1));
        let def = |id: &str| self.defs.iter().find(|d| d.id == id);
        near.into_iter()
            .filter_map(|(f, _, must)| {
                let free = def(&f)?.set_by.is_none();
                Some(if must && free { json!({ "field": f, "required": true }) } else { json!({ "field": f }) })
            })
            .collect()
    }

    fn write(mut self) -> Value {
        let ws = self.ws;
        for id in &self.order {
            if let Some(to) = self.stands_for(id) {
                *self.stood.entry(to).or_default() += self.rows_outside(id);
            }
        }

        let mut tags = Map::new();
        for r in &self.entries[TAGS].rows {
            let Some(b) = self.key_of(&r.id).map(|k| ws.block(k)) else { continue };
            if b.content.is_empty() || tags.contains_key(&b.content) {
                continue;
            }
            let color = b.color.as_deref().map(str::to_lowercase).unwrap_or_else(|| shape::color_of_name(&b.content).into());
            let mut t = Map::new();
            put(&mut t, "id", r.id.as_str());
            if shape::COLORS.contains(&color.as_str()) || color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|c| c.is_ascii_hexdigit()) {
                put(&mut t, "color", color);
            }
            put_list(&mut t, "extends", self.key_of(&r.id).map(|k| ws.repeated(k, "EXTENDS")).unwrap_or_default().iter().flat_map(|e| e.split_whitespace()).map(str::to_string).collect());
            let fields = self.tag_fields(&b.content);
            if !fields.is_empty() {
                put(&mut t, "fields", fields);
            }
            tags.insert(b.content.clone(), Value::Object(t));
        }

        let mut fields = Map::new();
        for d in &self.defs {
            let kind = if ["number", "date", "boolean"].contains(&d.kind.as_str()) { d.kind.as_str() } else { "free" };
            let mut f = json!({ "name": d.name, "label": label(&d.name), "type": kind, "multi": d.multi });
            if kind == "date" {
                let show = ws.setting(d.key, "DATE_SHOW").filter(|s| s == "day" || s == "time");
                f["dateShow"] = json!(show.as_deref().unwrap_or("both"));
                if let Some(by) = d.set_by.as_ref().filter(|s| ["created", "edited", "done"].contains(&s.as_str())) {
                    f["setBy"] = json!(by);
                }
            }
            fields.insert(d.id.clone(), f);
        }
        for key in self.entries.values().flat_map(|e| &e.fields).filter_map(|f| f.0.strip_prefix("key:")) {
            fields.entry(format!("key:{key}")).or_insert_with(|| json!({ "name": key, "label": label(key), "type": "free", "multi": true }));
        }

        let mut days = Map::new();
        for (date, key) in ws.days() {
            let id = self.id(key);
            if self.holds(&id) {
                days.entry(date.format("%Y-%m-%d").to_string()).or_insert(json!(id));
            }
        }

        // What a search or a trail names, or a note was made at, stands for something.
        let mut asked: HashSet<String> = HashSet::new();
        for k in ws.keys() {
            let body = &ws.node(k).body;
            if [":QUERY:", ":FROM:", ":TO:", ":MADE_AT:"].iter().any(|s| body.contains(s)) {
                for name in ["QUERY", "FROM", "TO", "MADE_AT"] {
                    if let Some(v) = ws.setting(k, name) {
                        asked.extend(v.split(|c: char| !c.is_ascii_hexdigit() && c != '-').filter(|w| w.len() == 36).map(str::to_string));
                    }
                }
            }
        }
        let library: Vec<String> = self.entries[LIBRARY].rows.iter().map(|r| r.id.clone()).collect();
        let orphans: HashSet<String> = library.into_iter().filter(|id| self.key_of(id).is_some_and(|k| self.orphan(id, k, &asked))).collect();

        let texts = ws.texts();
        let hash = hash_of(&texts);
        let held: BTreeSet<&String> = self.order.iter().collect();
        let nodes: Map<String, Value> = held.into_iter().map(|id| (id.clone(), self.node(id, &orphans))).collect();
        let pinned: Vec<&str> = self.entries[FAVORITES].rows.iter().map(|r| r.id.as_str()).collect();
        let mut out = json!({
            "version": 1,
            "writtenAt": 0,
            "orgSha256": hash,
            "resultsSha256": hash,
            "roots": { "home": HOME_ID, "library": LIBRARY, "calendar": CALENDAR, "tags": TAGS, "pinned": pinned },
            "days": days,
        });
        let levels: Map<String, Value> = LEVELS.iter().filter_map(|l| Some((l.to_string(), json!(ws.calendar_tag(l).filter(|t| tags.contains_key(*t))?)))).collect();
        if !levels.is_empty() {
            out["calendarTags"] = Value::Object(levels);
        }
        out["tags"] = Value::Object(tags);
        out["fields"] = Value::Object(fields);
        out["nodes"] = Value::Object(nodes);
        out
    }
}
