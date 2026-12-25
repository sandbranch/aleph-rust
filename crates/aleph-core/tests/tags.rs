//! What tags, fields, the Library and the Trash do to the files, on Aleph's own corpus.

use aleph_core::{Key, Workspace};
use std::path::{Path, PathBuf};

fn corpus() -> (tempfile::TempDir, Workspace) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus");
    let dir = tempfile::tempdir().unwrap();
    fn copy(from: &Path, to: &PathBuf) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let at = to.join(e.file_name());
            if e.path().is_dir() { copy(&e.path(), &at) } else { std::fs::copy(e.path(), at).map(|_| ()).unwrap() }
        }
    }
    copy(&from, &dir.path().to_path_buf());
    let ws = Workspace::open(dir.path()).unwrap();
    (dir, ws)
}

fn named(ws: &Workspace, text: &str) -> Key {
    ws.keys().find(|k| ws.block(*k).content == text && ws.block(*k).placement.is_none()).unwrap_or_else(|| panic!("no node {text}"))
}

#[test]
fn values_are_read_from_the_drawer_and_from_the_outline() {
    let (_d, ws) = corpus();
    let meeting = ws.fields(named(&ws, "Meeting"));
    let of = |n: &str| meeting.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("no field {n}")).values.clone();
    assert_eq!(of("rating"), ["5"]);
    assert_eq!(of("hora"), ["<2026-09-24 Thu 14:00-15:30>"]);
    assert_eq!(of("mood").len(), 2, "a second line of a key is a second value");
    let screening = ws.fields(named(&ws, "Screening, its values written as an outline"));
    let of = |n: &str| screening.iter().find(|f| f.name == n).unwrap().values.clone();
    assert_eq!(of("rating"), ["4"]);
    assert_eq!(of("Energy level"), ["high"]);
    assert_eq!(of("crew").len(), 2);
}

#[test]
fn a_field_is_set_changed_and_cleared_and_undone_to_the_byte() {
    let (_d, mut ws) = corpus();
    let before = ws.texts();
    let k = named(&ws, "Meeting");
    let rating = ws.definitions().into_iter().find(|d| d.name == "rating").unwrap().id;
    ws.set_field(k, &rating, &["3".into()]);
    ws.commit(None);
    let text = &ws.texts()["library/2026-10.org"];
    assert!(text.contains("** Properties\n:PROPERTIES:\n:KIND: properties\n:END:\n*** [[id:ccb5f4d8-57b0-46bf-aafa-0a8304ffd6cb][rating]]\n**** 3\n"), "{text}");
    assert!(!text.contains(":rating: 5"));
    assert_eq!(ws.fields(k).iter().find(|f| f.name == "rating").unwrap().values, ["3"]);
    ws.set_field(k, &rating, &[]);
    ws.commit(None);
    assert!(ws.fields(k).iter().find(|f| f.name == "rating").unwrap().values.is_empty(), "its tag still gives it the field");
    ws.undo();
    ws.undo();
    assert_eq!(ws.texts(), before);
}

#[test]
fn a_tag_files_a_row_in_the_library_with_its_template_and_untagging_brings_it_back() {
    let (_d, mut ws) = corpus();
    let home = ws.home();
    let at = ws.node(home).children.len();
    let row = ws.insert(home, at, "Paint the hull");
    ws.commit(None);
    let before = ws.texts();
    ws.add_tag(row, "task");
    ws.commit(None);
    assert!(ws.in_library(row));
    let line = *ws.node(home).children.last().unwrap();
    assert_eq!(ws.shown(line), row, "a line that names it stands where it was");
    let kids: Vec<String> = ws.rows(row).map(|k| ws.title(k)).collect();
    assert_eq!(kids, ["Checklist"], "the tag's template");
    let names: Vec<String> = ws.fields(row).iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, ["status", "rating"]);
    ws.undo();
    assert_eq!(ws.texts(), before);
    ws.redo();
    ws.remove_tag(row, "task");
    ws.commit(None);
    assert!(!ws.in_library(row));
    assert_eq!(ws.node(home).children.last(), Some(&row));
}

#[test]
fn fields_come_from_a_tag_it_extends() {
    let (_d, ws) = corpus();
    assert_eq!(ws.lineage("event"), ["event", "fresh_tag"]);
    assert_eq!(ws.tag_fields("event").len(), 2, "hora of its own, rating of fresh_tag");
    assert!(ws.extended_by("fresh_tag").contains(&"event".to_string()));
}

#[test]
fn the_trash_keeps_where_a_row_stood_and_gives_it_back() {
    let (d, mut ws) = corpus();
    let home = ws.home();
    let a = ws.insert(home, 1, "First of two");
    let b = ws.insert(home, 2, "Second of two");
    ws.insert(b, 0, "Under the second");
    ws.commit(None);
    ws.save().unwrap();
    let before = ws.texts();
    ws.delete(b);
    ws.commit(None);
    assert!(ws.is_trashed(b) && ws.trash() == [b]);
    assert!(!ws.keys().any(|k| ws.block(k).content == "Under the second"), "nothing finds what the Trash holds");
    ws.save().unwrap();
    let bin = std::fs::read_to_string(d.path().join(".aleph/trash.org")).unwrap();
    assert!(bin.contains(":TRASHED: [") && bin.contains("][Home]] after [[id:") && bin.contains("][First of two]]"), "{bin}");
    let mut again = Workspace::open(d.path()).unwrap();
    let b2 = again.trash()[0];
    again.restore(b2);
    again.commit(None);
    let (parent, at) = again.place(b2).unwrap();
    assert_eq!((parent, again.title(again.node(parent).children[at - 1])), (again.home(), "First of two".into()));
    let mut now = again.texts();
    now.remove(".aleph/trash.org");
    assert_eq!(now, before);
    let _ = a;
}

#[test]
fn a_node_in_two_places_lives_in_the_library_and_leaves_it_with_one() {
    let (_d, mut ws) = corpus();
    let home = ws.home();
    let a = ws.insert(home, 0, "Shared row");
    let b = ws.insert(home, 1, "Another parent");
    ws.commit(None);
    let line = ws.place_also(a, b, 0).unwrap();
    ws.commit(None);
    assert!(ws.in_library(a) && ws.places(a).len() == 2 && ws.in_many_places(a));
    ws.delete(line);
    ws.commit(None);
    assert!(!ws.in_library(a) && ws.places(a).is_empty());
    assert_eq!(ws.place(a), Some((home, 0)));
}
