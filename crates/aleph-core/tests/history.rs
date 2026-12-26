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

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").env("GIT_DIR", repo).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn bundles(ws: &Workspace) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(ws.dir.join(".aleph/history")).map(|d| d.map(|e| e.unwrap().path()).collect()).unwrap_or_default();
    found.sort();
    found
}

fn edit(ws: &mut Workspace, h: &History, text: &str, at: i64) {
    ws.set_text(ws.find("oars").unwrap(), text);
    ws.commit(None);
    h.keep(ws.texts(), "aleph", at);
}

fn times(h: &History, id: &str) -> Vec<i64> {
    h.versions(id).unwrap().iter().map(|v| v.at).collect()
}

/// Closed, the folder carries every version, and another computer reads them all.
#[test]
fn the_folder_carries_its_versions() {
    let (t, mut ws, h) = start(&page());
    edit(&mut ws, &h, "Two oars", 2_000);
    let (repo, all) = (t.path().join("history.git"), h.versions("trip").unwrap());
    drop(h);
    let written = bundles(&ws);
    assert_eq!(written.len(), 1);
    assert!(git(&repo, &["bundle", "verify", &written[0].to_string_lossy()]).contains("refs/heads/main"));
    let there = History::open(&t.path().join("another/history.git"), &ws.dir).unwrap();
    assert_eq!(there.versions("trip").unwrap(), all);
    // With nothing new, the bundle is left as it is.
    let before = std::fs::metadata(&written[0]).unwrap().modified().unwrap();
    drop(there);
    assert_eq!(std::fs::metadata(&written[0]).unwrap().modified().unwrap(), before);
}

/// A month's bundle holds what the months before it lack.
#[test]
fn a_months_bundle_adds_to_the_ones_before() {
    let (t, mut ws, h) = start(&page());
    drop(h);
    let first = ws.dir.join(".aleph/history/2020-01.bundle");
    std::fs::rename(&bundles(&ws)[0], &first).unwrap();
    let old = std::fs::read(&first).unwrap();
    let h = History::open(&t.path().join("history.git"), &ws.dir).unwrap();
    edit(&mut ws, &h, "Two oars", 2_000);
    drop(h);
    let written = bundles(&ws);
    assert_eq!((written.len(), std::fs::read(&first).unwrap()), (2, old));
    assert!(git(&t.path().join("history.git"), &["bundle", "verify", &written[1].to_string_lossy()]).contains("requires"));
    let there = History::open(&t.path().join("another/history.git"), &ws.dir).unwrap();
    assert_eq!(times(&there, "oars"), [2_000, 1_000]);
}

/// Two programs at once on one folder: neither's versions are lost, and they go on in one line.
#[test]
fn two_that_write_one_folder_lose_nothing() {
    let (t, mut ws, a) = start(&page());
    let b = History::open(&t.path().join("b/history.git"), &ws.dir).unwrap();
    b.keep(ws.texts(), "aleph", 1_500);
    edit(&mut ws, &a, "Two oars", 2_000);
    a.carry();
    a.settle();
    edit(&mut ws, &b, "Three oars", 3_000);
    b.carry();
    b.settle();
    assert_eq!(times(&b, "oars"), [3_000, 2_000, 1_500, 1_000]);
    edit(&mut ws, &b, "Four oars", 4_000);
    b.carry();
    b.settle();
    a.carry();
    assert_eq!(times(&a, "oars"), [4_000, 3_000, 2_000, 1_500, 1_000]);
    drop((a, b));
    let there = History::open(&t.path().join("c/history.git"), &ws.dir).unwrap();
    assert_eq!(times(&there, "oars"), [4_000, 3_000, 2_000, 1_500, 1_000]);
    assert_eq!(bundles(&ws).len(), 1);
}

/// A bundle that can't be read is never written over, and nor is one while another computer writes.
#[test]
fn a_bundle_not_read_is_left_alone() {
    let (_t, mut ws, h) = start(&page());
    h.carry();
    h.settle();
    let path = bundles(&ws).remove(0);
    std::fs::write(&path, "not a bundle").unwrap();
    edit(&mut ws, &h, "Two oars", 2_000);
    h.carry();
    h.settle();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not a bundle");
    std::fs::remove_file(&path).unwrap();
    let other = ws.dir.join(".aleph/devices/other");
    std::fs::create_dir_all(&other).unwrap();
    let says = |yielded: &str| format!(r#"{{"name":"Other","kind":"desktop","seen":{},"used":1,"writes":{{"since":1,"yielded":{yielded},"files":{{}},"trash":null,"heard":{{}}}}}}"#, chrono::Utc::now().timestamp_millis());
    std::fs::write(other.join("device.json"), says("null")).unwrap();
    h.carry();
    h.settle();
    assert!(bundles(&ws).is_empty());
    std::fs::write(other.join("device.json"), says("5")).unwrap();
    drop(h);
    assert_eq!(bundles(&ws).len(), 1);
}
