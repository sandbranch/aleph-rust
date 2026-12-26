//! Filing what the phone leaves in `captures/`.

use aleph_core::phone::{Capture, Intake};
use aleph_core::Workspace;
use aleph_core::org::Task;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const ID: &str = "0193A4F2-6B1C-7D3E-9F00-2A4B6C8D0E12";
const OTHER: &str = "0193a4f2-6b1c-7d3e-9f00-2a4b6c8d0e13";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aleph-phone-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("captures")).unwrap();
    Workspace::create(&dir).unwrap();
    dir
}

fn capture(id: &str, content: &str, at: i64) -> Value {
    json!({ "version": 1, "day": "2026-11-14", "draft": { "id": id, "content": content, "note": "", "tags": [], "task": null, "createdAt": at } })
}

fn leave(dir: &Path, name: &str, v: &Value) {
    std::fs::write(dir.join("captures").join(name), v.to_string()).unwrap();
}

fn waiting(dir: &Path) -> Vec<Capture> {
    Intake::default().read(dir).0
}

/// As the window does it: file, save, and let go of what the disk holds.
fn take(ws: &mut Workspace) -> usize {
    let all = waiting(&ws.dir.clone());
    let filed = all.iter().filter(|c| ws.file_from_phone(c).is_some()).count();
    ws.commit_apart();
    ws.save().unwrap();
    for c in all.iter().filter(|c| ws.holds_on_disk(c)) {
        std::fs::remove_file(&c.path).unwrap();
    }
    filed
}

#[test]
fn a_capture_lands_at_the_end_of_its_day_with_its_id_and_time() {
    let dir = folder("lands");
    let mut c = capture(ID, "Call about the *mast*", 1794672000000);
    c["draft"]["tags"] = json!(["Book club"]);
    c["draft"]["task"] = json!("todo");
    c["draft"]["note"] = json!("Before noon");
    leave(&dir, "b.json", &c);
    leave(&dir, "a.json", &capture(OTHER, "Made later", 1794672060000));
    let mut ws = Workspace::open(&dir).unwrap();
    assert_eq!(take(&mut ws), 2);
    let ws = Workspace::open(&dir).unwrap();
    let day = ws.day(chrono::NaiveDate::from_ymd_opt(2026, 11, 14).unwrap()).unwrap();
    let row = ws.find(ID).unwrap();
    let rows: Vec<_> = ws.rows(day).map(|k| ws.shown(k)).collect();
    assert_eq!(rows, [row, ws.find(OTHER).unwrap()], "the oldest first; the one with a tag is a page of the Library");
    let b = ws.block(row);
    assert_eq!((b.content.as_str(), b.note.as_str(), b.task), ("Call about the *mast*", "Before noon", Some(Task::Todo)));
    assert_eq!(b.tags, ["book_club"]);
    assert_eq!(ws.setting(row, "ORIGIN").as_deref(), Some("phone"));
    assert!(b.created.as_deref().unwrap().starts_with("[2026-11-14 Sat "), "{:?}", b.created);
    assert!(waiting(&dir).is_empty(), "their files are gone");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_filed_before_is_not_filed_twice_even_from_the_trash() {
    let dir = folder("twice");
    leave(&dir, "a.json", &capture(ID, "Once", 1));
    let mut ws = Workspace::open(&dir).unwrap();
    assert_eq!(take(&mut ws), 1);
    leave(&dir, "a.json", &capture(ID, "Once", 1));
    assert_eq!(take(&mut ws), 0);
    assert!(waiting(&dir).is_empty());
    let k = ws.find(ID).unwrap();
    ws.delete(k);
    ws.commit(None);
    ws.save().unwrap();
    leave(&dir, "a.json", &capture(ID, "Once", 1));
    let mut ws = Workspace::open(&dir).unwrap();
    assert_eq!(take(&mut ws), 0);
    assert!(waiting(&dir).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn its_file_stays_until_the_disk_holds_the_row() {
    let dir = folder("stays");
    leave(&dir, "a.json", &capture(ID, "Not saved yet", 1));
    let mut ws = Workspace::open(&dir).unwrap();
    let c = &waiting(&dir)[0];
    ws.file_from_phone(c).unwrap();
    ws.commit_apart();
    assert!(!ws.holds_on_disk(c), "nothing was written");
    ws.save().unwrap();
    assert!(ws.holds_on_disk(c));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn half_a_file_is_waited_for_and_a_broken_one_is_named_once_and_kept() {
    let dir = folder("half");
    let whole = capture(ID, "Whole", 1).to_string();
    let at = dir.join("captures/a.json");
    std::fs::write(&at, &whole[..whole.len() / 2]).unwrap();
    std::fs::write(dir.join("captures/.a.json"), &whole).unwrap();
    std::fs::write(dir.join("captures/b.json.tmp"), &whole).unwrap();
    let mut intake = Intake::default();
    assert_eq!(intake.read(&dir), (vec![], vec![]), "it may still be coming");
    std::fs::write(&at, &whole).unwrap();
    assert_eq!(intake.read(&dir).0.len(), 1);
    for (i, wrong) in [r#"{"version":2}"#.to_string(), whole.replace("2026-11-14", "2026-02-30"), whole.replace(ID, "../home"), whole.replace("null", "\"later\"")].iter().enumerate() {
        std::fs::write(&at, wrong).unwrap();
        let mut intake = Intake::default();
        assert_eq!(intake.read(&dir), (vec![], vec![]), "{i}");
        assert_eq!(intake.read(&dir), (vec![], vec!["a.json".to_string()]), "{i}");
        assert_eq!(intake.read(&dir), (vec![], vec![]), "said once, {i}");
    }
    assert!(at.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_text_cannot_make_headings_of_its_own() {
    let dir = folder("lines");
    leave(&dir, "a.json", &capture(ID, "One\n* Two\n:PROPERTIES:\n:ID: x\nend", 1));
    let mut c = capture(OTHER, "With a note", 2);
    c["draft"]["note"] = json!("* Not a heading\n:END:");
    leave(&dir, "b.json", &c);
    let mut ws = Workspace::open(&dir).unwrap();
    assert_eq!(take(&mut ws), 2);
    let ws = Workspace::open(&dir).unwrap();
    assert_eq!(ws.block(ws.find(ID).unwrap()).content, "One * Two :PROPERTIES: :ID: x end");
    let b = ws.block(ws.find(OTHER).unwrap());
    assert_eq!(b.note, "* Not a heading\n:END:");
    let day = ws.node(ws.find(ID).unwrap()).parent.unwrap();
    assert_eq!(ws.node(day).children.len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn undo_never_takes_a_capture_away() {
    let dir = folder("undo");
    leave(&dir, "a.json", &capture(ID, "From the phone", 1));
    let mut ws = Workspace::open(&dir).unwrap();
    // The day is there already, and was just written in; so was the home page.
    let day = ws.ensure_day(chrono::NaiveDate::from_ymd_opt(2026, 11, 14).unwrap());
    ws.insert(day, 0, "Mine");
    ws.commit(None);
    take(&mut ws);
    while ws.undo().is_some() {}
    ws.save().unwrap();
    assert!(Workspace::open(&dir).unwrap().find(ID).is_some());
    // A step that touched nothing of it is still there to take back.
    let home = ws.home();
    ws.insert(home, 0, "On the home page");
    ws.commit(None);
    leave(&dir, "b.json", &capture(OTHER, "Another", 2));
    take(&mut ws);
    ws.undo();
    assert!(ws.node(home).children.is_empty() && ws.find(OTHER).is_some());
    std::fs::remove_dir_all(dir).unwrap();
}
