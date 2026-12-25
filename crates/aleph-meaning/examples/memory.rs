//! What the model takes: `cargo run --release -p aleph-meaning --example memory -- MODEL`.
//! Linux's own count of this process's memory (PSS), and how fast it reads.

use aleph_meaning::Model;
use std::time::Instant;

fn say(what: &str) {
    let all = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let of = |k: &str| all.lines().find_map(|l| l.strip_prefix(k)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    println!("{what:<34}{:>5} MB, of it {:>4} MB can't be dropped", of("Pss:"), of("Pss_Anon:"));
}

fn main() {
    let path = std::env::args().nth(1).expect("the packed model");
    say("the program");
    let start = Instant::now();
    let mut m = Model::open(path.as_ref(), 4).expect("a model");
    println!("opened in {} ms", start.elapsed().as_millis());
    say("with the model open");
    m.embed(&["The boat needs new varnish before winter"]).unwrap();
    say("after one text");
    let texts: Vec<String> = (0..1000).map(|i| format!("Notebook › Boats {i}\nThe {i}th plank needs new varnish before winter\n#errand #boat\nstatus: Todo")).collect();
    let start = Instant::now();
    m.embed(&texts.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
    println!("1,000 rows in {:.1} s, 4 threads", start.elapsed().as_secs_f64());
    say("after them");
}
