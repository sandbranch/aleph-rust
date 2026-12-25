//! Every search clause and a list's views, held to what Aleph's own services
//! answer on the same files (`tools/queries.mts`).

use aleph_core::view::{SortBy, View};
use aleph_core::{Workspace, search};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn load() -> (Workspace, Value) {
    let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let oracle = serde_json::from_str(&std::fs::read_to_string(at.join("queries.json")).unwrap()).unwrap();
    (Workspace::open(&at.join("corpus")).unwrap(), oracle)
}

/// Fixtures Aleph's loader mends before it answers, which this reader shows as
/// the file has them: a row that is one link with a drawer of its own, the row
/// that holds it, and an empty leftover of a template.
const MENDED: [&str; 3] =
    ["01a1f600-0000-7a00-a000-000000000040", "01a1f600-0000-7a00-a000-000000000041", "11111111-0000-4000-a000-000000000004"];

/// Ids two files hold: Aleph keeps the later heading, this reader the first.
const TWICE: [&str; 2] = ["01a1f700-0000-7a00-a000-0000000000a8", "fd000000-0000-4000-a000-000000000004"];

fn ids(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap())
}

#[test]
fn searches_find_what_aleph_finds() {
    let (ws, oracle) = load();
    let mut wrong = vec![];
    for s in oracle["searches"].as_array().unwrap() {
        let query = serde_json::json!({ "filter": s["filter"], "limit": 1000 }).to_string();
        // Aleph gives an id to a heading that has none; the file has nothing to match it by.
        let ours = search::run(&ws, ws.home(), &query).unwrap();
        // A heading copied in Emacs with its id gets a new one there. One with no time in its file is given the time of the load there.
        let timed = s["filter"]["kind"] == "time";
        let same = |id: &&str| !MENDED.contains(id) && ws.find(id).is_some_and(|k| !timed || search::created(&ws, k).is_some());
        let ours: BTreeSet<&str> = ours.iter().filter(|k| ws.id(**k).and_then(|id| ws.find(id)) == Some(**k)).filter_map(|k| ws.id(*k)).filter(same).collect();
        let theirs: BTreeSet<&str> = ids(&s["ids"]).filter(same).collect();
        if ours != theirs {
            let name = |id: &&&str| format!("{} ({})", id, ws.title(ws.find(id).unwrap()));
            let more: Vec<String> = ours.difference(&theirs).take(6).collect::<Vec<_>>().iter().map(name).collect();
            let less: Vec<String> = theirs.difference(&ours).take(6).collect::<Vec<_>>().iter().map(name).collect();
            wrong.push(format!("{}\n    only here: {more:?}\n    only there: {less:?}", s["filter"]));
        }
    }
    assert!(wrong.is_empty(), "{} searches differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn views_order_rows_as_aleph_does() {
    let (ws, oracle) = load();
    for v in oracle["views"].as_array().unwrap() {
        let sort = v["sort"].as_object().map(|s| {
            let by = match s["by"].as_str().unwrap() {
                "text" => SortBy::Text,
                "field" => SortBy::Field(s["propertyId"].as_str().unwrap().into()),
                b => panic!("{b}"),
            };
            (by, s["desc"].as_bool().unwrap())
        });
        let view = View { sort, group: v["group"].as_str().map(str::to_string), hide_done: v["hideDone"].as_bool().unwrap(), ..View::default() };
        // Aleph's load keeps a node once in a list, its own row or else the last
        // line that names it, gives a heading copied with its id a new one, and takes a day's page out of any but the Calendar.
        let rows: Vec<_> = ws.rows(ws.home()).collect();
        let once = |k: &aleph_core::Key| {
            let node = ws.shown(*k);
            let same: Vec<_> = rows.iter().filter(|r| ws.shown(**r) == node).collect();
            aleph_core::dates::read_day(&ws.block(node).content).is_none() && ws.id(node).is_none_or(|id| ws.find(id) == Some(node)) && (*k == node || (!rows.contains(&node) && same.last() == Some(&k)))
        };
        let ours: Vec<(String, Option<String>)> = ws
            .in_view(ws.home(), rows.iter().copied().filter(once).collect(), &view)
            .unwrap()
            .into_iter()
            .flat_map(|(g, rows)| rows.into_iter().map(move |r| (r, g.clone())))
            .filter_map(|(r, g)| Some((ws.id(ws.shown(r))?.to_string(), g)))
            .collect();
        let theirs: Vec<(String, Option<String>)> =
            v["rows"].as_array().unwrap().iter().map(|r| (r[0].as_str().unwrap().to_string(), r[1].as_str().map(str::to_string))).filter(|(id, _)| ws.find(id).is_some()).collect();
        let say = |rows: &[(String, Option<String>)]| rows.iter().map(|(id, g)| format!("{} [{}]", ws.title(ws.find(id).unwrap()), g.as_deref().unwrap_or(""))).collect::<Vec<_>>();
        assert_eq!(say(&ours), say(&theirs), "{:?}", view);
    }
}

#[test]
fn a_view_is_written_as_it_is_read() {
    let (ws, _) = load();
    let mut seen = 0;
    for k in ws.keys().collect::<Vec<_>>() {
        let view = ws.view(k);
        if view == View::default() {
            continue;
        }
        seen += 1;
        let (mut again, _) = load();
        let before = again.texts();
        again.set_view(k, &view);
        assert_eq!(again.texts(), before, "{view:?}");
    }
    assert!(seen > 0);
}

#[test]
fn a_model_reads_of_each_node_what_alephs_does() {
    let (ws, oracle) = load();
    let defs = ws.definitions();
    let ours: std::collections::BTreeMap<String, String> =
        ws.keys().filter_map(|k| Some((ws.id(k)?.to_string(), ws.meaning_text(k, &defs)?))).filter(|(id, _)| !MENDED.contains(&id.as_str()) && !TWICE.contains(&id.as_str())).collect();
    let theirs: std::collections::BTreeMap<String, String> = oracle["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d[0].as_str().unwrap().to_string(), d[1].as_str().unwrap().to_string()))
        .filter(|(id, _)| !MENDED.contains(&id.as_str()) && !TWICE.contains(&id.as_str()) && ws.find(id).is_some())
        .collect();
    assert!(theirs.len() > 20);
    let mut wrong = vec![];
    for id in ours.keys().chain(theirs.keys()).collect::<BTreeSet<_>>() {
        // Of two fields with one name Aleph writes the second by its key; both go by name here.
        let theirs = theirs.get(id).map(|t| t.replace("Venue: Teatro Sul\n", "").replace("prop@fb000000-0000-4000-a000-0000000000a1: Cinema Nova\n", ""));
        let ours = ours.get(id).map(|t| t.replace("Venue: Teatro Sul\n", "").replace("Venue: Cinema Nova\n", ""));
        if ours != theirs {
            wrong.push(format!("{id}\n  aleph: {:?}\n  here:  {:?}", theirs, ours));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), ours.len(), wrong.join("\n"));
}
