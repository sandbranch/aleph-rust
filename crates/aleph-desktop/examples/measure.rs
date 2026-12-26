//! What the demo takes on a workspace: `cargo run --release --example measure -- FOLDER`.
//! It edits in memory and never saves.

use aleph_core::{Workspace, search};
use aleph_desktop::app::{Aleph, Page, Part};
use eframe::egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use std::time::Instant;

fn time<R>(name: &str, times: u32, mut f: impl FnMut() -> R) -> R {
    let start = Instant::now();
    let mut out = f();
    for _ in 1..times {
        out = f();
    }
    println!("{name:<44}{:>9.2} ms", start.elapsed().as_secs_f64() * 1000.0 / f64::from(times));
    out
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a workspace folder"));
    let ws = time("open the folder", 3, || Workspace::open(&dir).expect("a workspace"));
    println!("{:<44}{:>9}", "headings", ws.len());
    time("search every node", 20, || search::find(&ws, "harbour ledger", 20));
    time("render every file as text", 5, || ws.texts());
    let g = time("read what joins the nodes, for Connect", 5, || ws.trail_graph());
    let ends: Vec<_> = g.edges.keys().copied().filter(|k| !g.closed.contains(k)).collect();
    let (from, to) = (ends[..].iter().min().copied().expect("a node"), ends.iter().max().copied().expect("a node"));
    time("  the ways between two nodes", 5, || g.find(from, to, &Default::default(), |k| ws.block(k).tags.clone()));
    time("  what a node reaches", 5, || g.reachable(from));
    let named = ws.library()[0];
    time("unlinked mentions of a page", 5, || ws.unlinked(named));
    let mut h = Harness::builder().with_size([1200.0, 800.0]).build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
    h.run_steps(5);
    time("a frame, the Notebook", 100, || h.step());
    h.state_mut().go(Page::Library);
    h.run_steps(5);
    time("a frame, the Library", 50, || h.step());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
    h.state_mut().go(Page::Calendar);
    h.run_steps(5);
    time("a frame, the whole Calendar as one list", 50, || h.step());
    for (name, page) in [("the Graph, opened", Page::Graph), ("the Map, opened", Page::Map)] {
        h.state_mut().go(page);
        time(name, 1, || h.step());
        time("  a frame of it", 30, || h.step());
    }
    let home = h.state().ws.home();
    h.state_mut().go(Page::Node(home));
    h.run_steps(5);
    let row = h.state().rows[0].clone();
    h.state_mut().edit_row(&row, Part::Text, usize::MAX);
    h.run_steps(3);
    time("a character typed, and its frame", 100, || {
        h.event(Event::Text("x".into()));
        h.step();
    });
}
