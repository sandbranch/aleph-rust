//! The ways between nodes, held to those Aleph's own "Connect" finds in the
//! same files (`tools/trails.mts`).

use aleph_core::trails::{Asked, Graph, Near, Path};
use aleph_core::{Key, Workspace};
use serde_json::Value;
use std::collections::BTreeSet;

fn load() -> (Workspace, Value) {
    let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    (Workspace::open(&at.join("trails")).unwrap(), serde_json::from_str(&std::fs::read_to_string(at.join("trails.json")).unwrap()).unwrap())
}

fn near(a: &str, b: &str) -> f64 {
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    let h = a.bytes().chain(b.bytes()).fold(0x811c_9dc5_u32, |h, c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193));
    f64::from((h % 1000) as f32 / 1000.0)
}

fn told(ws: &Workspace, g: &Graph, paths: &[Path]) -> Vec<String> {
    let one = |p: &Path| format!("{:.6} {}", p.cost, ws.trail_rows(p).join(" | "));
    let _ = g;
    paths.iter().flat_map(|p| std::iter::once(one(p)).chain(p.alike.iter().map(|a| format!("  {}", one(a))))).collect()
}

fn theirs(v: &Value) -> Vec<String> {
    let one = |p: &Value| format!("{:.6} {}", p["cost"].as_f64().unwrap(), p["rows"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
    v.as_array().unwrap().iter().flat_map(|p| std::iter::once(one(p)).chain(p["alike"].as_array().into_iter().flatten().map(|a| format!("  {}", one(a))).collect::<Vec<_>>())).collect()
}

#[test]
fn what_joins_two_nodes_is_what_aleph_reads() {
    let (ws, oracle) = load();
    let g = ws.trail_graph();
    let mut wrong = vec![];
    for (id, edges) in oracle["edges"].as_object().unwrap() {
        // The files' own nodes are Aleph's anchors, with ids no file holds.
        let Some(k) = ws.find(id) else { continue };
        let known = |e: &&str| ws.find(e.split(' ').next().unwrap()).is_some();
        let theirs: BTreeSet<&str> = edges.as_array().unwrap().iter().map(|e| e.as_str().unwrap()).filter(known).collect();
        let ours: Vec<String> = g.edges.get(&k).into_iter().flatten().filter(|e| ws.id(e.to).is_some()).map(|e| format!("{} {} {}", g.ids[&e.to], format!("{:?}", e.kind).to_lowercase(), e.reason)).collect();
        let ours: BTreeSet<&str> = ours.iter().map(String::as_str).collect();
        if ours != theirs {
            wrong.push(format!("{}\n   only here {:?}\n   only there {:?}", ws.title(k), ours.difference(&theirs).collect::<Vec<_>>(), theirs.difference(&ours).collect::<Vec<_>>()));
        }
    }
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_ways_between_two_nodes_are_alephs() {
    let (ws, oracle) = load();
    let g = ws.trail_graph();
    let tags = |k: Key| ws.block(k).tags.clone();
    let mut wrong = vec![];
    for a in oracle["asked"].as_array().unwrap() {
        let [from, to] = ["from", "to"].map(|n| ws.find(a[n].as_str().unwrap()).unwrap());
        let mut check = |name: &str, g: &Graph, asked: &Asked| {
            let paths = g.find(from, to, asked, tags);
            let (ours, theirs) = (told(&ws, g, &paths), theirs(&a[name]));
            if ours != theirs {
                wrong.push(format!("{name}: {} to {}\n  here  {}\n  there {}", ws.title(from), ws.title(to), ours.join("\n        "), theirs.join("\n        ")));
            }
            paths
        };
        let found = check("paths", &g, &Asked::default());
        if found.len() > 1 {
            check("without", &g, &Asked { dismissed: vec![found[0].stops.clone()], ..Default::default() });
        }
        if a["near"].is_array() {
            let mut g = ws.trail_graph();
            let rule = Near { side: 40, least: f64::from(0.97_f32), each: 3, scale: 10.0 };
            let [l, r] = [from, to].map(|k| g.nearest(k, rule.side, |n| n == from || n == to || ws.is_suggestible(n)));
            g.join_near(&l, &r, |a, b| near(ws.id(a).unwrap(), ws.id(b).unwrap()), &rule);
            check("near", &g, &Asked::default());
        }
    }
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.iter().take(6).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_picker_offers_what_a_node_reaches() {
    let (ws, oracle) = load();
    let g = ws.trail_graph();
    for r in oracle["reach"].as_array().unwrap() {
        let k = ws.find(r[0].as_str().unwrap()).unwrap();
        let near: Vec<&str> = g.nearest(k, 10, |_| true).into_iter().map(|k| ws.id(k).unwrap()).collect();
        assert_eq!(near, r[2].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>(), "near {}", ws.title(k));
        assert_eq!(g.reachable(k).len() as u64, r[1].as_u64().unwrap(), "from {}", ws.title(k));
    }
}
