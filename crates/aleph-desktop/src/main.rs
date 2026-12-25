#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aleph_core::Workspace;
use aleph_desktop::app::Aleph;
use eframe::egui;
use std::path::{Path, PathBuf};

const USAGE: &str = "aleph-rust [--dark] [FOLDER]

FOLDER is an Aleph workspace: a folder that holds home.org. An empty or new
folder becomes one. With none, a sample workspace opens, a copy of its own that
your edits stay in.";

/// The sample workspace's files, copied out the first time it is opened.
const SAMPLE: [(&str, &str); 7] = [
    ("home.org", include_str!("../../../sample/home.org")),
    ("tags.org", include_str!("../../../sample/tags.org")),
    ("properties.org", include_str!("../../../sample/properties.org")),
    ("favorites.org", include_str!("../../../sample/favorites.org")),
    ("library/2026-11.org", include_str!("../../../sample/library/2026-11.org")),
    ("library/2026-12.org", include_str!("../../../sample/library/2026-12.org")),
    ("calendar/2026-12.org", include_str!("../../../sample/calendar/2026-12.org")),
];

fn sample() -> std::io::Result<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map_or_else(std::env::temp_dir, PathBuf::from);
    let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
    let dir = data.join("aleph-rust/Sample");
    if !dir.join("home.org").exists() {
        for (path, text) in SAMPLE {
            let at = dir.join(path);
            std::fs::create_dir_all(at.parent().unwrap_or(&dir))?;
            std::fs::write(at, text)?;
        }
    }
    Ok(dir)
}

fn open(folder: Option<&Path>) -> std::io::Result<Workspace> {
    let Some(dir) = folder else { return Workspace::open(&sample()?) };
    let empty = !dir.exists() || std::fs::read_dir(dir)?.next().is_none();
    if empty { Workspace::create(dir) } else { Workspace::open(dir) }
}

fn main() -> eframe::Result {
    let (mut dark, mut folder) = (false, None);
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--dark") => dark = true,
            Some(a) if a.starts_with("--") => {
                eprintln!("There is no option {a}.\n\n{USAGE}");
                std::process::exit(2);
            }
            _ => folder = Some(PathBuf::from(arg)),
        }
    }
    let ws = open(folder.as_deref()).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Aleph (Rust demo)").with_app_id("aleph-rust").with_inner_size([1200.0, 800.0]).with_min_inner_size([560.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native("aleph-rust", options, Box::new(move |cc| Ok(Box::new(Aleph::new(&cc.egui_ctx, ws, dark)))))
}
