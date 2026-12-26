//! The window with a folder the iPhone app reads: the snapshot is written as
//! the files change, and what the phone leaves is filed.

use aleph_core::{Workspace, snapshot};
use aleph_desktop::app::Aleph;
use aleph_desktop::phone::Pace;
use egui_kittest::Harness;
use std::path::Path;
use std::time::Duration;

const ID: &str = "0193A4F2-6B1C-7D3E-9F00-2A4B6C8D0E12";

fn open(dir: &Path) -> Harness<'static, Aleph> {
    let ws = Workspace::open(dir).unwrap();
    let mut h = Harness::builder().build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
    h.state_mut().phone_pace = Pace { quiet: Duration::from_millis(60), longest: Duration::from_millis(400), look: Duration::from_millis(20) };
    h.run_steps(2);
    h
}

fn until(h: &mut Harness<'static, Aleph>, what: &str, is: impl Fn(&Aleph) -> bool) {
    for _ in 0..500 {
        h.step();
        if is(h.state()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

fn is_current(dir: &Path) -> bool {
    Workspace::open(dir).is_ok_and(|ws| snapshot::made_from(dir) == Some(snapshot::hash_of(&ws.texts())))
}

fn title_in_snapshot(dir: &Path, id: &str) -> Option<String> {
    let s: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(snapshot::FILE)).ok()?).ok()?;
    s["nodes"][id]["title"].as_str().map(str::to_string)
}

#[test]
fn nothing_is_written_or_filed_until_it_is_turned_on() {
    let dir = tempfile::tempdir().unwrap();
    Workspace::create(dir.path()).unwrap();
    std::fs::create_dir(dir.path().join("captures")).unwrap();
    let left = dir.path().join("captures/a.json");
    std::fs::write(&left, format!(r#"{{"version":1,"day":"2026-11-14","draft":{{"id":"{ID}","content":"From the phone","note":"","tags":[],"task":null,"createdAt":1794672000000}}}}"#)).unwrap();
    std::fs::write(dir.path().join("captures/b.json"), "{ half").unwrap();
    let mut h = open(dir.path());
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!dir.path().join(snapshot::FILE).exists() && left.exists());

    h.state_mut().set_for_phone(true);
    until(&mut h, "the note is filed, and its file gone", |a| a.ws.find(ID).is_some() && !left.exists());
    until(&mut h, "the snapshot holds it", |a| title_in_snapshot(&a.ws.dir, ID).as_deref() == Some("From the phone") && is_current(&a.ws.dir));
    assert!(Workspace::open(dir.path()).unwrap().find(ID).is_some());
    assert!(dir.path().join("captures/b.json").exists(), "what can't be read stays");

    // An edit made here, then one made by another program.
    let a = h.state_mut();
    let k = a.ws.find(ID).unwrap();
    a.ws.set_text(k, "Edited here");
    a.done(None);
    until(&mut h, "the edit is in the snapshot", |a| title_in_snapshot(&a.ws.dir, ID).as_deref() == Some("Edited here"));
    let month = dir.path().join("calendar/2026-11.org");
    std::fs::write(&month, std::fs::read_to_string(&month).unwrap().replace("Edited here", "Edited there")).unwrap();
    until(&mut h, "the outside edit is in the snapshot", |a| title_in_snapshot(&a.ws.dir, ID).as_deref() == Some("Edited there"));
}

#[test]
fn what_waits_is_written_when_the_window_closes() {
    let dir = tempfile::tempdir().unwrap();
    Workspace::create(dir.path()).unwrap();
    let mut h = open(dir.path());
    h.state_mut().phone_pace = Pace { quiet: Duration::from_secs(600), longest: Duration::from_secs(600), look: Duration::from_millis(20) };
    h.state_mut().set_for_phone(true);
    until(&mut h, "the first snapshot", |a| is_current(&a.ws.dir));
    let a = h.state_mut();
    let home = a.ws.home();
    a.ws.insert(home, 0, "The last thing");
    a.done(None);
    eframe::App::on_exit(a, None);
    assert!(is_current(dir.path()));
}
