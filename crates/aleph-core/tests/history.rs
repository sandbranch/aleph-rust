//! Versions and Restore, against a real git repository.

use aleph_core::Workspace;
use aleph_core::history::History;

fn row(stars: &str, text: &str, id: &str) -> String {
    format!("{stars} {text}\n:PROPERTIES:\n:ID: {id}\n:END:\n")
}

fn start(home: &str) -> (tempfile::TempDir, Workspace, History) {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("ws")).unwrap();
    std::fs::write(t.path().join("ws/home.org"), format!("#+title: Home\n{home}")).unwrap();
    let ws = Workspace::open(&t.path().join("ws")).unwrap();
    let h = History::open(&t.path().join("history.git"), &ws.dir).unwrap();
    h.keep(ws.texts(), "aleph", 1_000);
    (t, ws, h)
}

fn page() -> String {
    row("*", "Trip", "trip") + &row("**", "Boat", "boat") + &row("***", "Oars", "oars") + &row("**", "Tent", "tent") + &row("*", "Other", "other")
}

#[test]
fn a_version_names_the_nodes_it_changed_and_those_above_them() {
    let (_t, mut ws, h) = start(&page());
    let oars = ws.find("oars").unwrap();
    ws.set_text(oars, "Two oars");
    ws.commit(None);
    h.keep(ws.texts(), "aleph", 2_000);
    h.keep(ws.texts(), "aleph", 3_000);
    let of = |id: &str| h.versions(id).unwrap().iter().map(|v| v.at).collect::<Vec<_>>();
    assert_eq!([of("oars"), of("trip"), of("tent")], [vec![2_000, 1_000], vec![2_000, 1_000], vec![1_000]]);
    let first = h.versions("trip").unwrap().pop().unwrap();
    assert!(h.texts(&first.commit).unwrap()["home.org"].contains("*** Oars\n"));
}

#[test]
fn restore_brings_back_what_went_and_keeps_what_came() {
    let (_t, mut ws, h) = start(&page());
    let k = |ws: &Workspace, id: &str| ws.find(id).unwrap();
    let before = ws.texts();
    ws.set_text(k(&ws, "tent"), "A bigger tent");
    ws.delete(k(&ws, "boat"));
    ws.insert(k(&ws, "trip"), 9, "Stove");
    ws.set_text(k(&ws, "other"), "Not of the page");
    ws.commit(None);
    let after = ws.texts();
    let v = h.versions("trip").unwrap().pop().unwrap();
    let past = Workspace::of_texts(&ws.dir, &h.texts(&v.commit).unwrap());
    assert!(ws.restore_version(&past, "trip"));
    let rows: Vec<String> = ws.subtree(k(&ws, "trip")).iter().map(|k| ws.title(*k)).collect();
    assert_eq!(rows, ["Trip", "Boat", "Oars", "Tent", "Stove"]);
    assert_eq!(ws.title(k(&ws, "other")), "Not of the page");
    assert!(ws.trash().is_empty());
    assert!(!ws.texts()["home.org"].contains("TRASHED"));
    ws.undo();
    assert_eq!(ws.texts(), after);
    ws.undo();
    assert_eq!(ws.texts()["home.org"], before["home.org"]);
}

#[test]
fn a_row_that_lives_elsewhere_is_left_as_it_is() {
    let home = page() + "** [[id:boat][Boat]]\n";
    let (_t, mut ws, h) = start(&home);
    let boat = ws.find("boat").unwrap();
    ws.set_text(boat, "Canoe");
    ws.commit(None);
    let v = h.versions("trip").unwrap().pop().unwrap();
    let past = Workspace::of_texts(&ws.dir, &h.texts(&v.commit).unwrap());
    assert!(ws.restore_version(&past, "trip"));
    let under = |id: &str| ws.node(ws.find(id).unwrap()).children.iter().map(|k| ws.title(ws.shown(*k))).collect::<Vec<_>>();
    assert_eq!([under("trip"), under("other")], [vec!["Boat", "Tent"], vec!["Canoe"]]);
    assert_eq!(ws.title(ws.find("boat").unwrap()), "Canoe");
    // The files stay sound: read again, they are the same.
    let texts = ws.texts();
    assert_eq!(Workspace::of_texts(&ws.dir, &texts).texts(), texts);
}

/// The versions Aleph carries in the folder are read, and a line that parted is kept with ours.
#[test]
fn the_folders_own_versions_are_read_in() {
    let (t, ws, h) = start(&page());
    h.settle();
    let carried = ws.dir.join(".aleph/history");
    std::fs::create_dir_all(&carried).unwrap();
    let done = std::process::Command::new("git").env("GIT_DIR", t.path().join("history.git")).args(["bundle", "create", "--quiet"]).arg(carried.join("2026-11.bundle")).arg("refs/heads/main").output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    let there = History::open(&t.path().join("another.git"), &ws.dir).unwrap();
    assert_eq!(there.versions("trip").unwrap(), h.versions("trip").unwrap());
}
