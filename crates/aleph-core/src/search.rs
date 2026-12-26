//! Finding nodes: the words typed in the search box, and a search node's own
//! query, after Aleph's `services/search.ts`.

use crate::doc::{Key, Workspace};
use crate::fields::FieldDef;
use crate::org::Task;
use crate::{dates, inline};
use chrono::{Days, Local, NaiveDate, NaiveDateTime};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::HashSet;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Kinds that are containers of Aleph's and no nodes of the user's.
const CONTAINERS: [&str; 5] = ["properties", "fields", "template", "options", "value"];

/// Text as a search compares it: no case, no accents.
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect()
}

/// Text as a list is sorted: spaces, then signs, then numbers by their size,
/// then letters, no case and no accents; what is alike by that, as written.
pub fn collate(text: &str) -> (Vec<(u8, u64)>, String) {
    let folded = fold(text);
    let mut key = vec![];
    let mut chars = folded.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(d) = c.to_digit(10) {
            let mut n = u64::from(d);
            while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(u64::from(d));
                chars.next();
            }
            key.push((2, n));
        } else {
            let class = if c.is_whitespace() { 0 } else if c.is_alphabetic() { 3 } else { 1 };
            key.push((class, u64::from(u32::from(c))));
        }
    }
    (key, text.to_string())
}

fn words(text: &str) -> Vec<String> {
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A word's singulars and plurals that English and Portuguese share an ending for.
fn variants(word: &str) -> Vec<String> {
    const ENDINGS: [(&str, &str); 9] =
        [("oes", "ao"), ("aes", "ao"), ("ais", "al"), ("eis", "el"), ("ois", "ol"), ("uis", "ul"), ("ns", "m"), ("ies", "y"), ("s", "")];
    let mut out = vec![];
    if !word.ends_with("ss") {
        for (plural, singular) in ENDINGS {
            if let Some(stem) = word.strip_suffix(plural).filter(|s| s.len() >= 2 && s.len() + singular.len() >= 3) {
                out.push(format!("{stem}{singular}"));
            }
        }
        if let Some(stem) = word.strip_suffix("es").filter(|s| s.ends_with(['r', 'z', 's', 'x']) || s.ends_with("ch") || s.ends_with("sh")) {
            out.push(stem.to_string());
        }
    }
    out
}

fn holds_words(text: &[String], asked: &[String]) -> bool {
    asked.iter().all(|w| {
        let others = variants(w);
        text.iter().any(|t| t.starts_with(w.as_str()) || others.contains(t))
    })
}

/// What a text search reads of a node: its text, its other names and its note.
fn said(ws: &Workspace, key: Key) -> Vec<String> {
    let b = ws.block(key);
    let text = if b.is_code() { b.content.clone() } else { inline::plain(&b.content) };
    let names = ws.setting(key, "ALIASES").unwrap_or_default();
    words(&format!("{text}\n{names}\n{}", inline::plain(&b.note)))
}

/// Whether a heading is a node a search may show: no line that names another,
/// no value that stands nowhere else, no day, tag or field's definition.
pub fn is_listed(ws: &Workspace, key: Key) -> bool {
    let n = ws.node(key);
    let Some(parent) = n.parent else { return false };
    if n.block.placement.is_some() || n.block.kind.as_deref().is_some_and(|k| CONTAINERS.contains(&k)) || (ws.in_properties(key) && ws.places(key).is_empty()) {
        return false;
    }
    !matches!(ws.path_of(parent), Some("tags.org" | "properties.org")) && dates::read_day(&n.block.content).is_none()
}

/// Whether a node is a day of the Calendar.
pub(crate) fn is_day(ws: &Workspace, key: Key) -> bool {
    dates::read_day(&ws.block(key).content).is_some()
}

/// The nodes whose text or note holds every word of `text`, the best first.
pub fn find(ws: &Workspace, text: &str, limit: usize) -> Vec<Key> {
    let query = fold(text.trim());
    let asked = words(&query);
    if asked.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u8, usize, Key)> = vec![];
    // Most nodes hold none of the words in any form, which their lines as they are written tell at once.
    let forms: Vec<Vec<String>> = asked.iter().map(|w| variants(w).into_iter().chain([w.clone()]).collect()).collect();
    let mut raw = String::new();
    for key in ws.keys() {
        let b = ws.block(key);
        if b.kind.as_deref() != Some("formula") && !b.content.contains("{=") {
            let body = &ws.node(key).body;
            raw.clear();
            for part in [&b.content, &b.note].into_iter().chain(body.contains(":ALIASES:").then_some(body)) {
                if part.is_ascii() { raw.extend(part.chars().map(|c| c.to_ascii_lowercase())) } else { raw += &fold(part) }
                raw.push('\n');
            }
            let held = |raw: &str| forms.iter().all(|f| f.iter().any(|w| raw.contains(w.as_str())));
            // A word may run on past the edge of a link.
            if !(held(&raw) || joins_a_link(&b.content) && held(&fold(&ws.title(key)))) {
                continue;
            }
        }
        if !is_listed(ws, key) {
            continue;
        }
        let title = fold(&ws.title(key));
        let rank = if title == query {
            0
        } else if title.starts_with(&query) {
            1
        } else if asked.iter().all(|w| title.contains(w.as_str())) {
            2
        } else if (!b.note.is_empty() || b.is_code() || b.has_drawer) && holds_words(&said(ws, key), &asked) {
            3
        } else {
            continue;
        };
        hits.push((rank, title.chars().count(), key));
    }
    hits.sort();
    hits.into_iter().take(limit).map(|h| h.2).collect()
}

/// Whether a letter touches a link from outside.
fn joins_a_link(text: &str) -> bool {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.contains("[[") && (text.match_indices("[[").any(|(i, _)| letter(text[..i].chars().next_back())) || text.match_indices("]]").any(|(i, _)| letter(text[i + 2..].chars().next())))
}

/// A search node's query with no filter in it finds nothing yet.
pub fn filter_of(query: &str) -> Option<Value> {
    let q: Value = serde_json::from_str(query).ok()?;
    q.get("filter").filter(|f| !f.is_null()).cloned()
}

/// Whether a filter has any clause in it; groups with none ask nothing.
fn asks(f: &Value) -> bool {
    match word(f, "kind") {
        "all" | "any" => list(f, "children").iter().any(asks),
        "not" => f.get("child").is_some_and(asks),
        _ => true,
    }
}

/// What a search node finds, the latest edited first; an error names what it
/// asks that isn't built here, so part of an answer is never shown as the whole.
pub fn run(ws: &Workspace, me: Key, query: &str) -> Result<Vec<Key>, String> {
    let q: Value = serde_json::from_str(query).map_err(|_| "a query that can't be read".to_string())?;
    let Some(filter) = q.get("filter").filter(|f| !f.is_null()) else { return Ok(vec![]) };
    let limit = q.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
    let test = Test::new(ws, Some(me), filter)?;
    if !asks(filter) {
        return Ok(vec![]);
    }
    let mut found: Vec<Key> = ws.keys().filter(|k| *k != me && is_listed(ws, *k) && test.holds(*k)).collect();
    found.sort_by_cached_key(|k| std::cmp::Reverse((edited(ws, *k), *k)));
    let near = nearness(ws, filter);
    if !near.is_empty() {
        // The nearest in meaning first, and after them what other rules found.
        found.sort_by(|a, b| near.get(b).copied().unwrap_or(-1.0).total_cmp(&near.get(a).copied().unwrap_or(-1.0)));
        if let Some(n) = cut(filter) {
            found.truncate(n);
        }
    }
    found.truncate(limit);
    Ok(found)
}

/// How many a clause by meaning takes: 25 when it doesn't say, a thousand at most.
fn count(f: &Value) -> usize {
    f.get("count").and_then(Value::as_f64).map_or(25, |n| (n as usize).clamp(1, 1000))
}

/// The tightest count of the clauses by meaning at a query's root: it cuts the
/// list once the other clauses have filtered it.
fn cut(f: &Value) -> Option<usize> {
    match word(f, "kind") {
        "meaning" => Some(count(f)),
        "all" => list(f, "children").iter().filter(|c| word(c, "kind") == "meaning").map(count).min(),
        _ => None,
    }
}

/// How near each node is to what the clauses by meaning ask, the best of them.
fn nearness(ws: &Workspace, f: &Value) -> std::collections::HashMap<Key, f32> {
    let mut out = std::collections::HashMap::new();
    if word(f, "kind") == "meaning" {
        for (k, score) in ws.answers.borrow().found.get(word(f, "text").trim()).into_iter().flatten() {
            out.insert(*k, *score);
        }
    }
    for c in list(f, "children").iter().chain(f.get("child")) {
        for (k, s) in nearness(ws, c) {
            let held = out.entry(k).or_insert(s);
            *held = held.max(s);
        }
    }
    out
}

/// The nodes a clause by meaning admits; one with no answer yet asks for it.
fn meaning(ws: &Workspace, f: &Value, at_root: bool) -> Result<Rule, String> {
    let text = word(f, "text").trim();
    if text.is_empty() {
        return Ok(Rule::Never);
    }
    let mut answers = ws.answers.borrow_mut();
    match answers.found.get(text) {
        Some(hits) => Ok(Rule::Among(hits.iter().take(if at_root { usize::MAX } else { count(f) }).map(|h| h.0).collect())),
        None => {
            answers.asked.insert(text.to_string());
            Err("a search by meaning".into())
        }
    }
}

pub fn created(ws: &Workspace, key: Key) -> Option<NaiveDateTime> {
    let b = ws.block(key);
    if let Some(d) = dates::read_day(&b.content) {
        return d.and_hms_opt(0, 0, 0);
    }
    dates::read_moment(&dates::created_order(b.created.as_deref(), b.id.as_deref()))
}

pub fn edited(ws: &Workspace, key: Key) -> Option<NaiveDateTime> {
    ws.setting(key, "UPDATED").and_then(|t| dates::read_moment(&dates::created_order(Some(&t), None))).or_else(|| created(ws, key))
}

fn list<'a>(f: &'a Value, key: &str) -> &'a [Value] {
    f.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn word<'a>(f: &'a Value, key: &str) -> &'a str {
    f.get(key).and_then(Value::as_str).unwrap_or("")
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Lt,
    Lte,
    Gt,
    Gte,
}

struct Asked {
    kind: String,
    raw: String,
    node: Option<String>,
}

enum Rule {
    All(Vec<Rule>),
    Any(Vec<Rule>),
    Not(Box<Rule>),
    /// Each inner list is a tag and those that extend it.
    Tags { sets: Vec<Vec<String>>, all: bool },
    Tagged,
    Words { words: Vec<String>, exact: bool },
    Task(Option<Task>),
    Among(HashSet<Key>),
    HasRows,
    ManyPlaces,
    Kind(String),
    Origin { from: String, edited: String },
    Time { field: String, from: Option<NaiveDateTime>, to: Option<NaiveDateTime> },
    Filled(String),
    Values { field: String, asked: Vec<Asked>, all: bool },
    Compare { field: String, asked: Vec<Asked>, op: Op },
    Never,
}

/// A query read once and asked of many nodes.
pub struct Test<'a> {
    ws: &'a Workspace,
    defs: OnceCell<Vec<FieldDef>>,
    rule: Rule,
}

impl<'a> Test<'a> {
    pub fn new(ws: &'a Workspace, me: Option<Key>, filter: &Value) -> Result<Self, String> {
        // A clause by meaning at the root takes all it can: the list is cut after the rest filter.
        let root = |f: &Value| if word(f, "kind") == "meaning" { meaning(ws, f, true) } else { read(ws, me, f) };
        let rule = if word(filter, "kind") == "all" { Rule::All(list(filter, "children").iter().map(root).collect::<Result<_, _>>()?) } else { root(filter)? };
        Ok(Self { ws, defs: OnceCell::new(), rule })
    }

    pub fn holds(&self, key: Key) -> bool {
        self.ask(&self.rule, key)
    }

    fn values(&self, key: Key, field: &str) -> Vec<String> {
        let defs = self.defs.get_or_init(|| self.ws.definitions());
        let filled = self.ws.own_fields_in(key, defs).into_iter().find(|f| f.def.as_deref().unwrap_or(&f.name) == field);
        filled.map(|f| f.values.into_iter().filter(|v| !v.trim().is_empty()).collect()).unwrap_or_default()
    }

    fn ask(&self, rule: &Rule, key: Key) -> bool {
        let (ws, b) = (self.ws, self.ws.block(key));
        match rule {
            Rule::All(r) => r.iter().all(|r| self.ask(r, key)),
            Rule::Any(r) => r.iter().any(|r| self.ask(r, key)),
            Rule::Not(r) => !self.ask(r, key),
            Rule::Tags { sets, all } => {
                let has = |set: &Vec<String>| ws.carried(key).any(|t| set.iter().any(|s| s == t));
                if *all { sets.iter().all(has) } else { sets.iter().any(has) }
            }
            Rule::Tagged => ws.carried(key).next().is_some(),
            Rule::Words { words, exact } => {
                if words.is_empty() {
                    return false;
                }
                let said = said(ws, key);
                if *exact { said.windows(words.len()).any(|w| w == words.as_slice()) } else { holds_words(&said, words) }
            }
            Rule::Task(state) => state.map_or(b.task.is_some(), |s| b.task == Some(s)),
            Rule::Among(set) => set.contains(&key),
            Rule::HasRows => children(ws, key).next().is_some(),
            Rule::ManyPlaces => ws.places(key).len() + usize::from(!ws.in_library(key)) + ws.held_as_value(key).len() > 1,
            Rule::Kind(kind) => match kind.as_str() {
                "link" | "number" | "date" => !b.is_code() && content_kind(&b.content) == Some(kind.as_str()),
                k => b.kind.as_deref() == Some(k),
            },
            Rule::Origin { from, edited } => {
                let Some(o) = ws.setting(key, "ORIGIN") else { return false };
                let is = match from.as_str() {
                    "elsewhere" => true,
                    "app" => o.starts_with("mcp "),
                    f => o.starts_with(f),
                };
                is && match edited.as_str() {
                    "yes" => o.ends_with(", edited"),
                    "no" => !o.ends_with(", edited"),
                    _ => true,
                }
            }
            Rule::Time { field, from, to } => {
                let at = match field.as_str() {
                    "created" => created(ws, key),
                    "done" => closed(ws, key),
                    _ => edited(ws, key),
                };
                at.is_some_and(|at| from.is_none_or(|f| at >= f) && to.is_none_or(|t| at < t))
            }
            Rule::Filled(field) => !self.values(key, field).is_empty(),
            Rule::Values { field, asked, all } => {
                let held = self.values(key, field);
                let has = |a: &Asked| held.iter().any(|v| compare(ws, v, a, Op::Eq));
                if *all { asked.iter().all(has) } else { asked.iter().any(has) }
            }
            Rule::Compare { field, asked, op } => self.values(key, field).iter().any(|v| asked.iter().any(|a| compare(ws, v, a, *op))),
            Rule::Never => false,
        }
    }
}

/// A task's `CLOSED:` time.
pub fn closed(ws: &Workspace, key: Key) -> Option<NaiveDateTime> {
    if ws.block(key).task != Some(Task::Done) {
        return None;
    }
    let first = ws.node(key).body.lines().next()?;
    let at = first.split_once("CLOSED:")?.1.trim_start().strip_prefix('[')?;
    dates::read_moment(&dates::created_order(Some(at.split_once(']')?.0), None))
}

/// What a text holds, a date before a link before a number (`contentKind`).
pub fn content_kind(content: &str) -> Option<&'static str> {
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let day = |s: &str| s.get(..10).is_some_and(|d| d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }));
    let stamped = content.char_indices().filter(|(_, c)| matches!(c, '<' | '[')).any(|(i, _)| day(&content[i + 1..]));
    if stamped || DAYS.iter().any(|d| content.contains(&format!("][{d}, "))) {
        return Some("date");
    }
    if content.contains("[[") || content.contains("://") {
        return Some("link");
    }
    let t = content.trim_matches(' ');
    (t.bytes().any(|b| b.is_ascii_digit()) && t.bytes().all(|b| b.is_ascii_digit() || b".,+-".contains(&b))).then_some("number")
}

fn compare(ws: &Workspace, value: &str, asked: &Asked, op: Op) -> bool {
    let test = |o: std::cmp::Ordering| match op {
        Op::Eq => o.is_eq(),
        Op::Lt => o.is_lt(),
        Op::Lte => o.is_le(),
        Op::Gt => o.is_gt(),
        Op::Gte => o.is_ge(),
    };
    if let Some(id) = &asked.node {
        return op == Op::Eq && inline::node_ids(value).any(|i| i == *id);
    }
    let text = match inline::node_ids(value).next().and_then(|id| ws.find(&id)) {
        Some(k) if value.starts_with("[[") => inline::plain(&ws.block(k).content),
        _ => inline::plain(value),
    };
    match asked.kind.as_str() {
        "number" => {
            let (Ok(a), Ok(b)) = (text.trim().parse::<f64>(), asked.raw.trim().parse::<f64>()) else { return false };
            a.partial_cmp(&b).is_some_and(test)
        }
        "date" => {
            // A day holds every moment on it; a value with an end is all the days between.
            let Some((from, to)) = dates::read_org_date(value).or_else(|| dates::read_day(&text).map(|d| (d.to_string(), d.to_string()))) else { return false };
            let day = asked.raw.len() <= 10;
            let cut = |s: &str| if day { s.get(..10).unwrap_or(s).to_string() } else { s.to_string() };
            let (from, to) = (cut(&from), cut(&to));
            match op {
                Op::Eq => from <= asked.raw && asked.raw <= to,
                Op::Lt => from < asked.raw,
                Op::Lte => from <= asked.raw,
                Op::Gt => to > asked.raw,
                Op::Gte => to >= asked.raw,
            }
        }
        _ => test(fold(text.trim()).cmp(&fold(asked.raw.trim()))),
    }
}

fn read(ws: &Workspace, me: Option<Key>, f: &Value) -> Result<Rule, String> {
    let many = |f: &Value| list(f, "children").iter().map(|c| read(ws, me, c)).collect::<Result<Vec<_>, _>>();
    // The day a search node sits on.
    let this_day = || me.and_then(|m| ws.path_to(m).into_iter().rev().find_map(|k| dates::read_day(&ws.block(k).content)));
    Ok(match word(f, "kind") {
        "all" => Rule::All(many(f)?),
        "any" => Rule::Any(many(f)?),
        "not" => Rule::Not(Box::new(read(ws, me, f.get("child").unwrap_or(&Value::Null))?)),
        "text" => Rule::Words { words: words(word(f, "text")), exact: f.get("exact").and_then(Value::as_bool) == Some(true) },
        "tag" => {
            let sets: Vec<Vec<String>> = list(f, "tags").iter().filter_map(Value::as_str).map(|t| ws.extended_by(t)).collect();
            match word(f, "op") {
                "" | "has-any" => Rule::Tags { sets, all: false },
                "has-all" => Rule::Tags { sets, all: true },
                "exists" => Rule::Tagged,
                "not-exists" => Rule::Not(Box::new(Rule::Tagged)),
                _ => Rule::Never,
            }
        }
        "task" => Rule::Task(match word(f, "state") {
            "todo" => Some(Task::Todo),
            "done" => Some(Task::Done),
            _ => None,
        }),
        "shape" if word(f, "shape") == "children" => Rule::HasRows,
        "shape" => Rule::ManyPlaces,
        "block-kind" => Rule::Kind(word(f, "is").to_string()),
        "origin" => Rule::Origin { from: word(f, "from").to_string(), edited: word(f, "edited").to_string() },
        "time" => {
            let field = word(f, "field").to_string();
            let now = Local::now().naive_local();
            if word(f, "op") == "within" {
                let days = f.get("days").and_then(Value::as_f64).unwrap_or(0.0);
                let from = now - chrono::Duration::seconds((days * 86_400.0) as i64);
                return Ok(if days > 0.0 { Rule::Time { field, from: Some(from), to: None } } else { Rule::Never });
            }
            let date = match word(f, "date") {
                "today" => dates::today().to_string(),
                "this-day" => this_day().map(|d| d.to_string()).unwrap_or_default(),
                d => d.replace('T', " "),
            };
            let Some(at) = dates::read_moment(&date) else { return Ok(Rule::Never) };
            let next = if date.len() > 10 { at } else { at + Days::new(1) };
            let (from, to) = match word(f, "op") {
                "before" => (None, Some(at)),
                "after" => (Some(next), None),
                _ => (at.date().and_hms_opt(0, 0, 0), (at.date() + Days::new(1)).and_hms_opt(0, 0, 0)),
            };
            Rule::Time { field, from, to }
        }
        "relation" => {
            let Some(target) = target(ws, me, word(f, "target")) else { return Ok(Rule::Never) };
            Rule::Among(related(ws, word(f, "relation"), target, f.get("depth").and_then(Value::as_u64))?)
        }
        "property" => property(ws, me, f, this_day),
        "meaning" => meaning(ws, f, false)?,
        "" => return Err("an empty rule".into()),
        k => return Err(format!("a search by {k}")),
    })
}

fn target(ws: &Workspace, me: Option<Key>, id: &str) -> Option<Key> {
    match id {
        "this" => me,
        "this-parent" => ws.node(me?).parent,
        id => ws.find(id),
    }
}

fn property(ws: &Workspace, me: Option<Key>, f: &Value, this_day: impl Fn() -> Option<NaiveDate>) -> Rule {
    let key = word(f, "key");
    let field = ws.definitions().into_iter().find(|d| d.name == key).map_or_else(|| key.to_string(), |d| d.id);
    let mut asked = vec![];
    for v in list(f, "values") {
        let raw = match word(v, "dateConstant") {
            "today" => dates::today().to_string(),
            "now" => Local::now().format("%Y-%m-%dT%H:%M").to_string(),
            "this-day" => match this_day() {
                Some(d) => d.to_string(),
                None => return Rule::Never,
            },
            _ => word(v, "raw").to_string(),
        };
        let node = match word(v, "refBlockId") {
            "" => None,
            // A node that isn't there is held by nothing.
            id => Some(target(ws, me, id).and_then(|k| ws.id(k)).unwrap_or(id).to_string()),
        };
        asked.push(Asked { kind: word(v, "type").to_string(), raw, node });
    }
    let not = |r| Rule::Not(Box::new(r));
    let unticked = !asked.is_empty() && asked.iter().all(|a| a.kind == "boolean" && a.raw == "false");
    let op = match word(f, "op") {
        "exists" => return Rule::Filled(field),
        "not-exists" => return not(Rule::Filled(field)),
        "has-any" => return Rule::Values { field, asked, all: false },
        "has-all" => return Rule::Values { field, asked, all: true },
        "eq" if unticked => {
            let ticked = Asked { kind: "boolean".into(), raw: "true".into(), node: None };
            return not(Rule::Values { field, asked: vec![ticked], all: false });
        }
        "neq" if asked.is_empty() => return Rule::Never,
        "neq" => return not(Rule::Values { field, asked, all: false }),
        "eq" => Op::Eq,
        "lt" => Op::Lt,
        "lte" => Op::Lte,
        "gt" => Op::Gt,
        "gte" => Op::Gte,
        _ => return Rule::Never,
    };
    Rule::Compare { field, asked, op }
}

/// The nodes right under one; a day's page is the Calendar's wherever a line names it.
fn children(ws: &Workspace, key: Key) -> impl Iterator<Item = Key> + '_ {
    ws.rows(key).map(|c| ws.shown(c)).filter(|c| dates::read_day(&ws.block(*c).content).is_none())
}

/// The nodes under one, through every place they stand in.
fn below(ws: &Workspace, key: Key) -> HashSet<Key> {
    let mut out = HashSet::new();
    let mut open = vec![key];
    while let Some(k) = open.pop() {
        for c in children(ws, k) {
            if out.insert(c) {
                open.push(c);
            }
        }
    }
    out
}

/// The nodes a node stands under, in each of its places.
fn parents(ws: &Workspace, key: Key) -> Vec<Key> {
    let home = (!ws.in_library(key)).then_some(key);
    ws.places(key).into_iter().chain(home).filter_map(|k| ws.node(k).parent).collect()
}

/// The holders whose part-of fields name `whole`; a tag may say otherwise than the field.
fn parts(ws: &Workspace, whole: Key, defs: &[FieldDef]) -> Vec<Key> {
    let is_part = |holder: Key, field: &str| {
        let Some(d) = defs.iter().find(|d| d.id == field) else { return false };
        let tags: Vec<String> = ws.block(holder).tags.iter().flat_map(|t| ws.lineage(t)).collect();
        d.part_of_for.iter().find(|(t, _)| tags.contains(t)).map_or(d.part_of, |(_, is)| *is)
    };
    ws.held_as_value(whole).into_iter().filter(|(k, f)| is_part(*k, f)).map(|(k, _)| k).collect()
}

fn related(ws: &Workspace, relation: &str, target: Key, depth: Option<u64>) -> Result<HashSet<Key>, String> {
    let parts_of = |target: Key| {
        let fields = ws.definitions();
        let mut out = HashSet::new();
        let mut open = vec![(target, 0)];
        while let Some((k, level)) = open.pop() {
            if depth.is_some_and(|d| d >= 1 && level >= d) {
                continue;
            }
            for p in parts(ws, k, &fields) {
                if out.insert(p) {
                    open.push((p, level + 1));
                }
            }
        }
        out
    };
    // What a node's text links to, its values left out.
    let texts = |k: Key| {
        let id = ws.id(k).map(str::to_string);
        ws.mentions(k).into_iter().filter(move |m| {
            let b = ws.block(*m);
            inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).any(|i| Some(&i) == id.as_ref())
        })
    };
    Ok(match relation {
        "child-of" => children(ws, target).collect(),
        "parent-of" => parents(ws, target).into_iter().collect(),
        "descendant-of" => below(ws, target),
        "ancestor-of" => {
            let mut out = HashSet::new();
            let mut open = vec![target];
            while let Some(k) = open.pop() {
                for p in parents(ws, k) {
                    if out.insert(p) {
                        open.push(p);
                    }
                }
            }
            out
        }
        "links-to" => texts(target).collect(),
        "linked-from" => {
            let b = ws.block(target);
            inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).filter_map(|id| ws.find(&id)).collect()
        }
        "references" => ws.mentions(target).into_iter().chain(ws.held_as_value(target).into_iter().map(|h| h.0)).chain(parents(ws, target)).collect(),
        "part-of" => parts_of(target),
        "made-at" => {
            let places: HashSet<Key> = parts_of(target).into_iter().chain([target]).collect();
            let at = |k: Key| ws.setting(k, "MADE_AT").and_then(|v| inline::node_ids(&v).next()).and_then(|id| ws.find(&id));
            ws.keys().filter(|k| at(*k).is_some_and(|p| places.contains(&p))).collect()
        }
        r => return Err(format!("the relation “{r}”")),
    })
}
