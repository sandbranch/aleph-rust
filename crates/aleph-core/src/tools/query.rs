//! A search as an app writes it and reads it (`services/connection-query.ts`):
//! the one a search node keeps, with names and values as a person says them.
//! What names something the workspace lacks is refused whole, every problem
//! told by where it is.

use super::{Desk, no_property};
use crate::fields::{FieldDef, ValuesMode};
use crate::{dates, inline};
use serde_json::{Value, json};

const KINDS: [&str; 13] = ["all", "any", "not", "tag", "property", "relation", "text", "meaning", "task", "time", "shape", "block-kind", "origin"];
const RELATIONS: [&str; 9] = ["child-of", "parent-of", "descendant-of", "ancestor-of", "links-to", "linked-from", "references", "part-of", "made-at"];
const COMPARISONS: [&str; 10] = ["eq", "neq", "has-any", "has-all", "exists", "not-exists", "lt", "lte", "gt", "gte"];

pub fn read(desk: &mut Desk, given: &Value) -> Result<Value, String> {
    let mut r = Reader { desk, problems: vec![] };
    let filter = r.node("query", given);
    match (filter, r.problems.len()) {
        (Some(f), 0) => Ok(f),
        (_, n) => Err(format!("The search has {n} problem{}:\n- {}\nNothing was written.", if n == 1 { "" } else { "s" }, r.problems.join("\n- "))),
    }
}

fn asks_meaning(f: &Value) -> bool {
    f["kind"] == "meaning" || asks_child(&f["child"]) || f["children"].as_array().is_some_and(|c| c.iter().any(asks_meaning))
}

fn asks_child(f: &Value) -> bool {
    f.is_object() && asks_meaning(f)
}

struct Reader<'a> {
    desk: &'a mut Desk,
    problems: Vec<String>,
}

fn is_moment(s: &str) -> bool {
    s.len() == 16 && s.as_bytes()[10] == b'T' && dates::read_moment(&s.replace('T', " ")).is_some()
}

fn is_day(s: &str) -> bool {
    s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok()
}

impl Reader<'_> {
    fn no<T>(&mut self, at: &str, what: impl std::fmt::Display) -> Option<T> {
        self.problems.push(format!("{at}: {what}"));
        None
    }

    fn choice(&mut self, at: &str, f: &Value, key: &str, of: &[&'static str]) -> Option<&'static str> {
        match f.get(key) {
            None => self.no(at, format!("{key} is needed.")),
            Some(v) => match of.iter().find(|o| v == **o) {
                Some(o) => Some(o),
                None => self.no(at, format!("{key} takes one of: {}.", of.join(", "))),
            },
        }
    }

    fn text(&mut self, at: &str, f: &Value, key: &str) -> Option<String> {
        match f[key].as_str().filter(|s| !s.trim().is_empty()) {
            Some(s) => Some(s.to_string()),
            None => self.no(at, format!("{key} is needed.")),
        }
    }

    fn node(&mut self, at: &str, f: &Value) -> Option<Value> {
        let Some(kind) = f.get("kind") else { return self.no(at, "kind is needed.") };
        let Some(kind) = KINDS.iter().find(|k| kind == **k) else {
            let said = kind.as_str().map_or_else(|| kind.to_string(), str::to_string);
            return self.no(at, format!("“{said}” is no kind of condition: {}.", KINDS.join(", ")));
        };
        match *kind {
            "all" | "any" => {
                let Some(list) = f["children"].as_array().filter(|c| !c.is_empty()) else { return self.no(at, "children is needed.") };
                let read: Vec<Option<Value>> = list.iter().enumerate().map(|(i, c)| self.node(&format!("{at}.children[{i}]"), c)).collect();
                Some(json!({ "kind": kind, "children": read.into_iter().collect::<Option<Vec<_>>>()? }))
            }
            "not" => {
                if asks_meaning(&f["child"]) {
                    return self.no(at, "a search by meaning can't stand inside not.");
                }
                let child = self.node(&format!("{at}.child"), &f["child"])?;
                Some(json!({ "kind": "not", "child": child }))
            }
            "meaning" => {
                let text = self.text(at, f, "text")?;
                let count = match &f["count"] {
                    Value::Null => 25,
                    v => match v.as_u64().filter(|n| (1..=1000).contains(n)) {
                        Some(n) => n,
                        None => return self.no(at, "count is a whole number from 1 to 1000."),
                    },
                };
                Some(json!({ "kind": "meaning", "text": text, "count": count }))
            }
            "text" => {
                let mut out = json!({ "kind": "text", "text": self.text(at, f, "text")? });
                match &f["exact"] {
                    Value::Null => {}
                    Value::Bool(b) => out["exact"] = json!(b),
                    _ => return self.no(at, "exact takes one of: true, false."),
                }
                Some(out)
            }
            "task" => {
                let state = self.choice(at, f, "state", &["open", "done", "any"])?;
                Some(json!({ "kind": "task", "state": if state == "open" { "todo" } else { state } }))
            }
            "shape" => Some(json!({ "kind": "shape", "shape": self.choice(at, f, "shape", &["children", "multi-placed"])? })),
            "block-kind" => Some(json!({ "kind": "block-kind", "is": self.choice(at, f, "is", &["search", "code", "quote", "trail", "link", "number", "date", "formula"])? })),
            "origin" => {
                let mut out = json!({ "kind": "origin", "from": self.choice(at, f, "from", &["elsewhere", "pasted", "phone", "app"])? });
                if f.get("edited").is_some() {
                    out["edited"] = json!(self.choice(at, f, "edited", &["yes", "no"])?);
                }
                Some(out)
            }
            "tag" => self.tag(at, f),
            "relation" => self.relation(at, f),
            "time" => self.time(at, f),
            _ => self.property(at, f),
        }
    }

    fn tag(&mut self, at: &str, f: &Value) -> Option<Value> {
        let op = if f.get("op").is_some() { self.choice(at, f, "op", &["has-any", "has-all", "exists", "not-exists"])? } else { "has-any" };
        if op.ends_with("exists") {
            return Some(json!({ "kind": "tag", "op": op }));
        }
        let Some(list) = f["tags"].as_array().filter(|t| !t.is_empty()) else { return self.no(at, "tags is needed.") };
        let mut tags = vec![];
        for (i, t) in list.iter().enumerate() {
            let said = t.as_str().unwrap_or("").trim_start_matches('#');
            let tag = self.desk.tag_in(said);
            if tag.is_empty() || self.desk.ws.tag_node(&tag).is_none() {
                self.no::<()>(&format!("{at}.tags[{i}]"), format!("no tag named “{said}”. tags_and_properties lists the workspace’s tags."));
            }
            tags.push(tag);
        }
        Some(json!({ "kind": "tag", "op": op, "tags": tags }))
    }

    fn target(&mut self, at: &str, name: &str) -> Option<String> {
        if name == "this" || name == "this-parent" {
            return Some(name.into());
        }
        let found = self.desk.node(name);
        match found {
            Ok(k) => {
                // The search keeps the name, so the node has to have it.
                self.desk.own_id(k);
                Some(self.desk.id(k))
            }
            Err(e) => self.no(at, e),
        }
    }

    fn relation(&mut self, at: &str, f: &Value) -> Option<Value> {
        let relation = self.choice(at, f, "relation", &RELATIONS);
        let target = self.text(at, f, "target").and_then(|t| self.target(at, &t));
        let mut out = json!({ "kind": "relation", "relation": relation?, "target": target? });
        if let Some(d) = f.get("depth") {
            if relation != Some("part-of") || d.as_u64().is_none_or(|d| d < 1) {
                return self.no(at, "depth takes a whole number of 1 or more, with part-of alone.");
            }
            out["depth"] = d.clone();
        }
        Some(out)
    }

    fn time(&mut self, at: &str, f: &Value) -> Option<Value> {
        let field = self.choice(at, f, "field", &["created", "edited", "done"]);
        let op = self.choice(at, f, "op", &["on", "before", "after", "within"]);
        let (field, op) = (field?, op?);
        if op == "within" {
            return match f["days"].as_f64().filter(|d| *d > 0.0) {
                Some(_) => Some(json!({ "kind": "time", "field": field, "op": op, "days": f["days"] })),
                None => self.no(at, "days is needed."),
            };
        }
        let date = self.text(at, f, "date")?;
        if !(is_day(&date) || date == "this-day" || date == "today" && op == "on" || is_moment(&date) && op != "on") {
            return self.no(at, format!("“{date}” is no date: write YYYY-MM-DD, YYYY-MM-DDTHH:MM with before and after, today with on, or this-day."));
        }
        Some(json!({ "kind": "time", "field": field, "op": op, "date": date }))
    }

    fn property(&mut self, at: &str, f: &Value) -> Option<Value> {
        let key = self.text(at, f, "key");
        let op = self.choice(at, f, "op", &COMPARISONS);
        let key = key?;
        let def = self.desk.definition(&key);
        let bare = || self.desk.bare_keys().into_iter().find(|k| k.to_lowercase() == key.trim().to_lowercase());
        let Some(name) = def.as_ref().map(|d| d.name.clone()).or_else(bare) else { return self.no(at, no_property(&key)) };
        let op = op?;
        if op.ends_with("exists") {
            return Some(json!({ "kind": "property", "key": name, "op": op, "values": [] }));
        }
        let list = match &f["values"] {
            Value::Array(l) => l.clone(),
            Value::Null => vec![],
            v => vec![v.clone()],
        };
        if list.is_empty() {
            return self.no(at, "values is needed.");
        }
        let read: Vec<Option<Value>> = list.iter().enumerate().map(|(i, v)| self.value(&format!("{at}.values[{i}]"), def.as_ref(), v)).collect();
        Some(json!({ "kind": "property", "key": name, "op": op, "values": read.into_iter().collect::<Option<Vec<_>>>()? }))
    }

    fn value(&mut self, at: &str, def: Option<&FieldDef>, v: &Value) -> Option<Value> {
        let kind = def.map_or("free", |d| d.kind.as_str());
        if let Some(n) = v.get("node") {
            let id = self.target(at, n.as_str().unwrap_or(""))?;
            let raw = match id.as_str() {
                "this" => "this node".to_string(),
                "this-parent" => "this node's parent".to_string(),
                id => self.desk.ws.find(id).map(|k| inline::plain(&self.desk.ws.block(k).content)).unwrap_or_default(),
            };
            return Some(json!({ "type": kind, "raw": raw, "refBlockId": id }));
        }
        let said = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) if matches!(kind, "boolean" | "checkbox") => b.to_string(),
            _ => return self.no(at, "a value is text, a number or {\"node\": id}."),
        };
        if kind == "date" {
            if matches!(said.as_str(), "today" | "now" | "this-day") {
                return Some(json!({ "type": kind, "raw": "", "dateConstant": said }));
            }
            if !is_day(&said) && !is_moment(&said) {
                return self.no(at, format!("“{said}” is no date: write YYYY-MM-DD, YYYY-MM-DDTHH:MM, today, now or this-day."));
            }
        }
        if matches!(kind, "boolean" | "checkbox") {
            return match said.to_lowercase().as_str() {
                "true" | "yes" => Some(json!({ "type": kind, "raw": "true" })),
                "false" | "no" => Some(json!({ "type": kind, "raw": "false" })),
                _ => self.no(at, "value takes one of: true, false, yes, no."),
            };
        }
        if let Some(d) = def.filter(|d| d.values == ValuesMode::Fixed) {
            let options = self.desk.options(d);
            return match options.iter().find(|o| o.to_lowercase() == said.trim().to_lowercase()) {
                Some(o) => Some(json!({ "type": kind, "raw": o })),
                None => self.no(at, format!("“{said}” is none of {}’s options: {}.", d.name, options.iter().take(10).cloned().collect::<Vec<_>>().join(", "))),
            };
        }
        Some(json!({ "type": kind, "raw": said }))
    }
}

/// A search node's own as an app reads it: what `read` takes.
pub fn write(f: &Value) -> Value {
    let mut out = f.clone();
    match f["kind"].as_str() {
        Some("all" | "any") => out["children"] = f["children"].as_array().into_iter().flatten().map(write).collect(),
        Some("not") => out["child"] = write(&f["child"]),
        Some("task") if f["state"] == "todo" => out["state"] = json!("open"),
        Some("property") => {
            let said = |v: &Value| {
                if v["refBlockId"].is_string() {
                    json!({ "node": v["refBlockId"] })
                } else if v["dateConstant"].is_string() {
                    v["dateConstant"].clone()
                } else {
                    v["raw"].clone()
                }
            };
            out["values"] = f["values"].as_array().into_iter().flatten().map(said).collect();
            if let Some(o) = out.as_object_mut() {
                o.remove("propertyId");
            }
        }
        _ => {}
    }
    out
}
