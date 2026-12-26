//! The phone's copy of a workspace, held to the one Aleph itself writes of the
//! same files (`tools/snapshot.mts`).

use aleph_core::{Workspace, dates, snapshot};
use chrono::{Local, TimeZone};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Every id that stands in no file by what its node says: Aleph draws such
/// ids at random, and this program makes them of the text.
fn named(s: &mut Value, texts: &str) {
    let nodes = s["nodes"].as_object().unwrap();
    let made: HashMap<String, String> = nodes.iter().filter(|(id, _)| !texts.contains(*id) && !id.starts_with("00000000-0000-0000-000")).map(|(id, n)| (id.clone(), format!("made: {} {}", n["kind"], n["title"]))).collect();
    fn change(v: &mut Value, made: &HashMap<String, String>) {
        match v {
            Value::String(s) => {
                if let Some(m) = made.get(s) {
                    *s = m.clone();
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|v| change(v, made)),
            Value::Object(o) => {
                *o = std::mem::take(o).into_iter().map(|(k, v)| (made.get(&k).cloned().unwrap_or(k), v)).collect();
                o.values_mut().for_each(|v| change(v, made));
            }
            _ => {}
        }
    }
    change(s, &made);
}

/// The two copies' parts whose order says nothing, in one order: what a
/// filter lists, and a range's words, which join its ends by "to" here.
fn settle(s: &mut Value, any_order: &[&str]) {
    for (id, n) in s["nodes"].as_object_mut().unwrap() {
        if any_order.contains(&id.as_str()) {
            n["results"].as_array_mut().unwrap().sort_by_key(Value::to_string);
        }
        if let Some(shown) = n.pointer_mut("/filter/shown").and_then(Value::as_object_mut) {
            shown.values_mut().for_each(|v| v.as_array_mut().unwrap().sort_by_key(Value::to_string));
        }
        n["title"] = json!(n["title"].as_str().unwrap().replace(" \u{2013} ", " to ").replace('\u{2013}', " to "));
        n.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    }
}

fn compare(name: &str, any_order: &[&str], skip: impl Fn(&str, &str) -> bool) {
    let at = fixtures().join("snapshots").join(name);
    let mut theirs: Value = serde_json::from_str(&std::fs::read_to_string(at.join("snapshot.json")).unwrap()).unwrap();
    let ws = Workspace::open(&at).unwrap();
    let mut ours = snapshot::build(&ws);
    assert_eq!(ours["orgSha256"], theirs["orgSha256"], "the files' hash");
    // The fixture was made where clocks show UTC.
    for n in ours["nodes"].as_object_mut().unwrap().values_mut() {
        for k in ["created", "updated", "closedAt"] {
            if let Some(ms) = n[k].as_i64() {
                n[k] = json!([ms, Local.timestamp_millis_opt(ms).unwrap().naive_local().and_utc().timestamp_millis()]);
            }
        }
        n.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    }
    let texts: String = ws.texts().into_values().collect();
    let timed = |id: &str| ws.find(id).is_some_and(|k| ws.block(k).created.is_some() || dates::time_of_id(id).is_some());
    let times: Vec<String> = theirs["nodes"].as_object().unwrap().keys().filter(|id| timed(id)).cloned().collect();
    settle(&mut ours, any_order);
    settle(&mut theirs, any_order);
    named(&mut ours, &texts);
    named(&mut theirs, &texts);

    let mut wrong = vec![];
    let empty = Map::new();
    let mut differ = |at: &str, a: &Map<String, Value>, b: &Map<String, Value>| {
        for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
            let (a, b) = (a.get(k), b.get(k));
            let same = match (a.and_then(Value::as_array), k.as_str()) {
                (Some(both), "created" | "updated" | "closedAt") => !times.iter().any(|t| t == at) || both.contains(b.unwrap_or(&Value::Null)),
                _ => a == b,
            };
            if !same && !skip(at, k) {
                let say = |v: Option<&Value>| v.map_or("nothing".into(), Value::to_string);
                wrong.push(format!("{at} {k}\n    here:  {}\n    there: {}", say(a), say(b)));
            }
        }
    };
    for part in ["roots", "days", "tags", "fields", "calendarTags"] {
        differ(part, ours[part].as_object().unwrap_or(&empty), theirs[part].as_object().unwrap_or(&empty));
    }
    let (a, b) = (ours["nodes"].as_object().unwrap(), theirs["nodes"].as_object().unwrap());
    for id in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        match (a.get(id), b.get(id)) {
            (Some(a), Some(b)) => differ(id, a.as_object().unwrap(), b.as_object().unwrap()),
            (a, _) if !skip(id, "") => differ(if a.is_some() { "only here" } else { "only there" }, &Map::from_iter([(id.clone(), a.or(b.get(id)).cloned().unwrap())]), &empty),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{} things differ in {name}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_phones_own_workspace() {
    compare("phone", &[], |_, _| false);
}

#[test]
fn a_workspace_with_trails() {
    // Its month's file names no month, so Aleph files that as a node of the year, and the days in it.
    compare("trails", &[], |at, k| at == "days" && k.starts_with("2026-10-"));
}

#[test]
fn a_workspace_edited_in_emacs() {
    // This search lists what it finds as the files were read, and the two read them in another order.
    compare("corpus", &["2a66179b-00ba-4e09-a7d8-a968ef418988"], |_, _| false);
}

#[test]
fn views_cards_searches_and_templates() {
    compare("more", &[], |_, _| false);
}

#[test]
fn the_sample() {
    // `REFS` lists what it finds as the files were read, and the two read them in another order.
    compare("sample", &["01a3c000-0000-7000-a000-000000000007"], |at, k| at == "01a3c000-0000-7000-a000-000000000007" && k == "formula");
}
