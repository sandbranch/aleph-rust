//! What finding a node takes: `cargo run --release --example find -p aleph-core -- FOLDER WORDS`.

use aleph_core::{Workspace, search};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let ws = Workspace::open(std::path::Path::new(&args.next().expect("a workspace folder"))).expect("a workspace");
    let words: Vec<String> = args.collect();
    let start = Instant::now();
    let mut found = 0;
    for _ in 0..20 {
        found = search::find(&ws, &words.join(" "), 20).len();
    }
    println!("{found} found, {:.1} ms each", start.elapsed().as_secs_f64() * 50.0);
}
