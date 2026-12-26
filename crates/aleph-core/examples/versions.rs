//! Keeps a version of a folder and lists all it finds, for `tools/history.mts`
//! to take turns with: versions REPO FOLDER SECONDS

use aleph_core::{Workspace, history::History};
use std::path::Path;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, repo, folder, at] = &args[..] else { panic!("versions REPO FOLDER SECONDS") };
    let ws = Workspace::open(Path::new(folder))?;
    let h = History::open(Path::new(repo), &ws.dir)?;
    h.keep(ws.texts(), "aleph", at.parse().unwrap());
    let id = ws.id(ws.find("trip").unwrap()).unwrap();
    println!("{}", h.versions(id)?.iter().map(|v| v.at.to_string()).collect::<Vec<_>>().join(" "));
    Ok(())
}
