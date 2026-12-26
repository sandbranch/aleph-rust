//! Search by meaning through the whole app. The part that needs the model runs
//! with `ALEPH_MODEL=/path/to/the.emb`.

use aleph_core::Workspace;
use aleph_desktop::app::{Aleph, Page};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::Path;
use std::time::{Duration, Instant};

const HOME: &str = "#+title: Home\n* The boat needs new varnish before the winter comes\n:PROPERTIES:\n:ID: boat\n:END:\n* Bake the sourdough at 240 degrees for forty minutes\n:PROPERTIES:\n:ID: bread\n:END:\n* Prova o vinho antes de o servires aos convidados\n:PROPERTIES:\n:ID: wine\n:END:\n* Lacquering a wooden hull, coat by coat, and when to sand it\n:PROPERTIES:\n:ID: hull\n:END:\n* Repairs\n:PROPERTIES:\n:ID: s\n:KIND: search\n:QUERY: {\"filter\":{\"kind\":\"meaning\",\"text\":\"båtunderhåll\",\"count\":2},\"limit\":50}\n:END:\n";

fn app(dir: &Path, data: &Path) -> Harness<'static, Aleph> {
    std::fs::write(dir.join("home.org"), HOME).unwrap();
    let ws = Workspace::open(dir).unwrap();
    let data = data.to_path_buf();
    Harness::builder().with_size([1100.0, 800.0]).build_eframe(move |cc| {
        let mut app = Aleph::new(&cc.egui_ctx, ws, false);
        app.start_index(&data, &cc.egui_ctx);
        app
    })
}

fn until(h: &mut Harness<'static, Aleph>, what: &str, done: impl Fn(&Aleph) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}

#[test]
fn a_search_by_meaning_finds_what_shares_no_word_with_it() {
    if std::env::var_os("ALEPH_MODEL").is_none() {
        eprintln!("ALEPH_MODEL isn't set, so search by meaning wasn't tested");
        return;
    }
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut h = app(dir.path(), data.path());
    let search = h.state().ws.find("s").unwrap();
    h.state_mut().go(Page::Node(search));
    // Asked in Swedish, of rows in English and Portuguese.
    let titles = |a: &Aleph| a.rows.iter().map(|r| a.ws.title(r.key)).collect::<Vec<_>>();
    until(&mut h, "the two about boats", |a| {
        let t = titles(a);
        t.iter().any(|t| t.starts_with("The boat")) && t.iter().any(|t| t.starts_with("Lacquering")) && !t.iter().any(|t| t.starts_with("Bake"))
    });
    // The vectors are kept, outside the workspace, and read again.
    until(&mut h, "the vectors to be kept", |_| std::fs::read_dir(data.path().join("meaning")).is_ok_and(|mut d| d.next().is_some()));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    drop(h);
    let h = app(dir.path(), data.path());
    assert_eq!(h.state().index.as_ref().unwrap().sent.len(), 5);
}

#[test]
fn without_the_model_it_says_what_it_needs() {
    if std::env::var_os("ALEPH_MODEL").is_some() {
        return;
    }
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut h = app(dir.path(), data.path());
    let search = h.state().ws.find("s").unwrap();
    h.state_mut().go(Page::Node(search));
    h.run_steps(3);
    h.get_by_label("Get the model");
}

/// Over the network, so only when asked for: `cargo test -p aleph-desktop --test meaning -- --ignored`.
#[test]
#[ignore = "fetches 44 MB"]
fn the_model_is_fetched_when_asked_for() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut h = app(dir.path(), data.path());
    h.state_mut().fetch_model();
    until(&mut h, "the model", |a| a.index.as_ref().unwrap().is_there());
    let search = h.state().ws.find("s").unwrap();
    h.state_mut().go(Page::Node(search));
    until(&mut h, "an answer", |a| a.rows.len() > 1);
}
