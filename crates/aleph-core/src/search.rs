//! Finding nodes: the words typed in the search box, and a search node's own query.

use crate::doc::{Key, Workspace};
use crate::inline;
use crate::org::Task;
use serde_json::Value;

/// The nodes whose text or note holds every word of `text`, the best first.
pub fn find(ws: &Workspace, text: &str, limit: usize) -> Vec<Key> {
    let query = text.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u8, usize, Key)> = vec![];
    for key in ws.keys() {
        let b = ws.block(key);
        if b.placement.is_some() || matches!(b.kind.as_deref(), Some("properties" | "fields" | "template" | "options")) {
            continue;
        }
        let title = ws.title(key).to_lowercase();
        let rank = if title == query {
            0
        } else if title.starts_with(&query) {
            1
        } else if words.iter().all(|w| title.contains(w)) {
            2
        } else if !b.note.is_empty() || b.is_code() {
            let all = format!("{title} {} {}", b.note.to_lowercase(), b.content.to_lowercase());
            if !words.iter().all(|w| all.contains(w)) {
                continue;
            }
            3
        } else {
            continue;
        };
        hits.push((rank, title.chars().count(), key));
    }
    hits.sort();
    hits.into_iter().take(limit).map(|h| h.2).collect()
}

/// What a search node finds; an error names what it asks that isn't built here,
/// so part of an answer is never shown as the whole.
pub fn run(ws: &Workspace, me: Key, query: &str) -> Result<Vec<Key>, String> {
    let q: Value = serde_json::from_str(query).map_err(|_| "a query that can't be read".to_string())?;
    let Some(filter) = q.get("filter").filter(|f| !f.is_null()) else { return Ok(vec![]) };
    check(filter)?;
    let limit = q.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
    let found = ws.keys().filter(|k| *k != me && !ws.is_file(*k) && ws.block(*k).placement.is_none() && ws.block(*k).kind.as_deref().is_none_or(|kind| matches!(kind, "code" | "quote" | "search" | "trail"))).filter(|k| holds(ws, *k, me, filter));
    Ok(found.take(limit).collect())
}

fn list<'a>(f: &'a Value, key: &str) -> &'a [Value] {
    f.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn word<'a>(f: &'a Value, key: &str) -> &'a str {
    f.get(key).and_then(Value::as_str).unwrap_or("")
}

fn check(f: &Value) -> Result<(), String> {
    match word(f, "kind") {
        "all" | "any" => list(f, "children").iter().try_for_each(check),
        "not" => check(f.get("child").unwrap_or(&Value::Null)),
        "text" | "task" => Ok(()),
        "tag" => match word(f, "op") {
            "" | "has-any" | "has-all" | "exists" | "not-exists" => Ok(()),
            op => Err(format!("the tag rule “{op}”")),
        },
        "relation" => match word(f, "relation") {
            "child-of" | "descendant-of" | "links-to" => Ok(()),
            r => Err(format!("the relation “{r}”")),
        },
        "" => Err("an empty rule".into()),
        k => Err(format!("a search by {k}")),
    }
}

fn holds(ws: &Workspace, key: Key, me: Key, f: &Value) -> bool {
    let b = ws.block(key);
    match word(f, "kind") {
        "all" => list(f, "children").iter().all(|c| holds(ws, key, me, c)),
        "any" => list(f, "children").iter().any(|c| holds(ws, key, me, c)),
        "not" => !holds(ws, key, me, f.get("child").unwrap_or(&Value::Null)),
        "text" => {
            let text = format!("{} {}", inline::plain(&b.content), b.note).to_lowercase();
            let query = word(f, "text").to_lowercase();
            if f.get("exact").and_then(Value::as_bool) == Some(true) {
                text.contains(&query)
            } else {
                query.split_whitespace().all(|w| text.contains(w))
            }
        }
        "tag" => {
            let mut tags = list(f, "tags").iter().filter_map(Value::as_str);
            let has = |t: &str| b.tags.iter().any(|x| x == t);
            match word(f, "op") {
                "has-all" => tags.all(has),
                "exists" => !b.tags.is_empty(),
                "not-exists" => b.tags.is_empty(),
                _ => tags.any(has),
            }
        }
        "task" => match word(f, "state") {
            "todo" => b.task == Some(Task::Todo),
            "done" => b.task == Some(Task::Done),
            _ => b.task.is_some(),
        },
        "relation" => {
            let target = match word(f, "target") {
                "this" => Some(me),
                "this-parent" => ws.node(me).parent,
                id => ws.find(id),
            };
            let Some(target) = target else { return false };
            match word(f, "relation") {
                "child-of" => ws.node(key).parent == Some(target),
                "descendant-of" => ws.path_to(key).contains(&target),
                _ => ws.mentions(target).contains(&key),
            }
        }
        _ => false,
    }
}
