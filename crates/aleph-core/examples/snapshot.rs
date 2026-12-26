//! Writes the iPhone app's copy of a folder of Org files to standard output,
//! and to standard error how long it took:
//! `cargo run --release -p aleph-core --example snapshot -- <folder>`.

use aleph_core::{Workspace, snapshot};
use std::time::Instant;

fn main() {
    let dir = std::env::args_os().nth(1).expect("the folder of a workspace");
    let start = Instant::now();
    let ws = Workspace::open(dir.as_ref()).expect("a workspace that can be read");
    let read = start.elapsed();
    let out = snapshot::build(&ws);
    eprintln!("{} nodes, read in {read:.0?}, built in {:.0?}", out["nodes"].as_object().map_or(0, |n| n.len()), start.elapsed() - read);
    println!("{out}");
}
