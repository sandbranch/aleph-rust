//! Search by meaning through the whole app. The part that needs the model runs
//! with `ALEPH_MODEL=/path/to/the.emb`.

use aleph_core::Workspace;
use aleph_core::tools::{Desk, Nearest, use_meaning};
use aleph_desktop::meaning::Aside;
use aleph_desktop::app::{Aleph, Page};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::Path;
use std::time::{Duration, Instant};

const HOME: &str = "#+title: Home\n* The boat needs new varnish before the winter comes\n:PROPERTIES:\n:ID: boat\n:END:\n* Bake the sourdough at 240 degrees for forty minutes\n:PROPERTIES:\n:ID: bread\n:END:\n* Prova o vinho antes de o servires aos convidados\n:PROPERTIES:\n:ID: wine\n:END:\n* Lacquering a wooden hull, coat by coat, and when to sand it\n:PROPERTIES:\n:ID: hull\n:END:\n* Repairs\n:PROPERTIES:\n:ID: s\n:KIND: search\n:QUERY: {\"filter\":{\"kind\":\"meaning\",\"text\":\"båtunderhåll\",\"count\":2},\"limit\":50}\n:END:\n";

fn app(dir: &Path, data: &Path) -> Harness<'static, Aleph> {
    app_with(HOME, dir, data)
}

fn app_with(home: &str, dir: &Path, data: &Path) -> Harness<'static, Aleph> {
    std::fs::write(dir.join("home.org"), home).unwrap();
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

/// Aleph's own case (`e2e/related-blocks.spec.ts`): a page of fish recipes, a
/// dish written down elsewhere, and three things far from cooking.
#[test]
fn a_page_lists_what_is_near_it_and_nothing_else() {
    if std::env::var_os("ALEPH_MODEL").is_none() {
        eprintln!("ALEPH_MODEL isn't set, so Related wasn't tested");
        return;
    }
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let row = |stars: &str, text: &str, id: &str| format!("{stars} {text}\n:PROPERTIES:\n:ID: {id}\n:END:\n");
    let home = [
        row("*", "Receitas de peixe", "page"),
        row("**", "Bacalhau com natas, no forno", "cod"),
        row("**", "Sardinhas assadas no carvão", "sardines"),
        row("*", "Elsewhere", "elsewhere"),
        row("**", "Mais receitas de peixe: bacalhau com grão e sardinhas fritas", "dishes"),
        row("**", "Reunião com a Marenor sobre a loja online", "meeting"),
        row("**", "Estou estoirado, hoje deito-me cedo", "tired"),
        row("**", "Renovar o seguro do carro antes de março", "car"),
    ];
    let mut h = app_with(&format!("#+title: Home\n{}", home.concat()), dir.path(), data.path());
    let page = h.state().ws.find("page").unwrap();
    h.state_mut().go(Page::Node(page));
    let near = |a: &Aleph| a.near.get("page").map(|n| a.ws.related(page, n).into_iter().map(|k| a.ws.id(k).unwrap().to_string()).collect::<Vec<_>>());
    until(&mut h, "the other dishes", |a| near(a) == Some(vec!["dishes".to_string()]));
    // Every node is read by now or soon, and nothing else comes in.
    until(&mut h, "all to be read", |a| a.near.get("page").is_some_and(|n| n.len() >= 6));
    assert_eq!(near(h.state()).unwrap(), ["dishes"]);
    h.run_steps(2);
    h.get_by_label("Bullet of Mais receitas de peixe: bacalhau com grão e sardinhas fritas");
}

/// Over the network, so only when asked for: `cargo test -p aleph-desktop --test meaning -- --ignored`.
#[test]
#[ignore = "fetches 40 MB"]
fn the_model_is_fetched_when_asked_for() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut h = app(dir.path(), data.path());
    h.state_mut().fetch_model();
    until(&mut h, "the model", |a| a.index.as_ref().unwrap().is_there());
    let search = h.state().ws.find("s").unwrap();
    h.state_mut().go(Page::Node(search));
    until(&mut h, "an answer", |a| a.rows.len() > 1);
}

#[test]
fn an_app_searches_by_meaning_with_no_window_open() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let home = HOME.replace(":ID: bread\n", ":ID: bread-0001\n").replace(":ID: wine\n", ":ID: wine-00001\n");
    std::fs::write(dir.path().join("home.org"), home).unwrap();
    let kept = data.path().join("meaning/kept");
    // With no model it says how to get one.
    let mut none = Aside { model: data.path().join("none.emb"), kept: kept.clone() };
    let why = none.nearest(&Workspace::open(dir.path()).unwrap(), "boats").unwrap_err();
    assert!(why.contains("needs a model of 40 MB"), "{why}");
    let Some(model) = std::env::var_os("ALEPH_MODEL") else { return };
    let to = kept.clone();
    use_meaning(Box::new(move |_| Box::new(Aside { model: model.clone().into(), kept: to.clone() })));
    let mut desk = Desk::open(dir.path()).unwrap();
    let mut ask = |tool: &str, x: serde_json::Value| -> serde_json::Value { serde_json::from_str(&desk.run("Claude", tool, &x).unwrap()).unwrap() };
    let texts = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|r| r["text"].as_str().unwrap().split(' ').take(2).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    let mut three = texts(&ask("search_by_meaning", serde_json::json!({ "text": "båtunderhåll", "limit": 3 })));
    three.sort();
    assert_eq!(three, ["Lacquering a", "Repairs", "The boat"]);
    assert!(kept.exists());
    // A row an app adds is found at once, and a search node with a rule by meaning lists.
    ask("add_nodes", serde_json::json!({ "parent": "bread-0001", "nodes": [{ "text": "Rye loaf, slow rise overnight" }] }));
    let rule = serde_json::json!({ "parent": "wine-00001", "title": "Baking", "query": { "kind": "meaning", "text": "att baka bröd", "count": 2 } });
    let made = ask("add_search_node", rule);
    let mut rows = texts(&made["rows"]);
    rows.sort();
    assert_eq!(rows, ["Bake the", "Rye loaf,"]);
}
