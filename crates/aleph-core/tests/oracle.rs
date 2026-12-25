//! The reader against Aleph's own parser, on Aleph's test corpus and a file of
//! odd cases. `tools/oracle.mts` writes what the TypeScript reads.

use aleph_core::Workspace;
use aleph_core::doc::Key;
use aleph_core::org::Task;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn org_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let at = e.unwrap().path();
        if at.is_dir() { org_files(&at, out) } else if at.extension().is_some_and(|x| x == "org") { out.push(at) }
    }
}

fn read(ws: &Workspace, root: Key) -> Vec<Value> {
    ws.subtree(root)
        .into_iter()
        .skip(1)
        .map(|k| {
            let b = ws.block(k);
            json!({
                "level": ws.level_of(k), "content": b.content, "tags": b.tags, "id": b.id, "kind": b.kind, "note": b.note,
                "task": b.task.map(|t| if t == Task::Todo { "todo" } else { "done" }), "query": b.query,
                "color": b.color, "header": b.code_header, "properties": b.properties,
            })
        })
        .collect()
}

#[test]
fn reads_what_aleph_reads() {
    let oracle: Value = serde_json::from_str(&std::fs::read_to_string(fixtures().join("oracle.json")).unwrap()).unwrap();
    let mut headings = 0;
    for name in ["corpus", "odd"] {
        let ws = Workspace::open(&fixtures().join(name)).unwrap();
        for (path, root) in ws.roots() {
            let theirs = oracle[format!("{name}/{path}")].as_array().unwrap();
            let ours = read(&ws, root);
            assert_eq!(ours.len(), theirs.len(), "{name}/{path}");
            for (a, b) in ours.iter().zip(theirs) {
                headings += 1;
                // The fold leaves no block for an outline's own heading read alone.
                if !b.is_null() {
                    assert_eq!(a, b, "{name}/{path}");
                }
            }
        }
    }
    assert!(headings > 150, "only {headings} headings compared");
}

#[test]
fn an_unedited_file_is_written_back_byte_for_byte() {
    for name in ["corpus", "odd"] {
        let dir = fixtures().join(name);
        let texts = Workspace::open(&dir).unwrap().texts();
        let mut files = vec![];
        org_files(&dir, &mut files);
        assert_eq!(texts.len(), files.len());
        for at in files {
            let path = at.strip_prefix(&dir).unwrap().to_str().unwrap().replace('\\', "/");
            assert_eq!(texts[&path], std::fs::read_to_string(&at).unwrap(), "{path}");
        }
    }
}
