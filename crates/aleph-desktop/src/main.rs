#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aleph_core::Workspace;
use aleph_desktop::app::Aleph;
use aleph_desktop::settings::Mode;
use eframe::egui;
use std::path::{Path, PathBuf};

const USAGE: &str = "aleph-rust [--dark] [FOLDER]
aleph-rust --mcp FOLDER

FOLDER is an Aleph workspace: a folder that holds home.org. An empty or new
folder becomes one. With none, the folder opened last opens, or a sample
workspace, a copy of its own that your edits stay in.

--mcp opens no window: it lets an AI app read and change FOLDER, over the Model
Context Protocol on standard input and output. Settings, Connections has the
lines such an app needs.";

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

/// The program's own folder under one of the desktop's (`XDG_DATA_HOME`...).
fn own_folder(var: &str, usual: &str) -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map_or_else(std::env::temp_dir, PathBuf::from);
    std::env::var_os(var).map_or_else(|| home.join(usual), PathBuf::from).join("aleph-rust")
}

fn sample() -> std::io::Result<PathBuf> {
    let dir = own_folder("XDG_DATA_HOME", ".local/share").join("Sample");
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
    let settings = own_folder("XDG_CONFIG_HOME", ".config").join("settings.json");
    let kept: serde_json::Value = std::fs::read_to_string(&settings).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    // Before there was a choice of three, `dark` was kept alone.
    let mut mode = kept["theme"].as_str().map_or(if kept["dark"] == true { Mode::Dark } else { Mode::Auto }, Mode::named);
    let zoom = kept["zoom"].as_f64().unwrap_or(1.0).clamp(0.5, 3.0) as f32;
    let mut folder = None;
    let mut mcp = false;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--dark") => mode = Mode::Dark,
            Some("--mcp") => mcp = true,
            Some(a) if a.starts_with("--") => {
                eprintln!("There is no option {a}.\n\n{USAGE}");
                std::process::exit(2);
            }
            _ => folder = Some(PathBuf::from(arg)),
        }
    }
    if mcp {
        // The folder is always named: an app gets the one you chose, not the one opened last.
        let Some(dir) = folder else {
            eprintln!("--mcp needs a folder.\n\n{USAGE}");
            std::process::exit(2);
        };
        if let Err(e) = aleph_core::tools::serve(&dir, std::io::stdin().lock(), std::io::stdout().lock()) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let folder = folder.or_else(|| kept["folder"].as_str().map(PathBuf::from).filter(|f| f.join("home.org").exists()));
    let ws = open(folder.as_deref()).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/aleph-rust.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Aleph (Rust demo)").with_app_id("aleph-rust").with_icon(icon).with_inner_size([1200.0, 800.0]).with_min_inner_size([560.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native("aleph-rust", options, Box::new(move |cc| {
        // Its own keys for this keep the size between runs.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut app = Aleph::new(&cc.egui_ctx, ws, false);
        (app.mode, app.zoom) = (mode, zoom);
        app.shown = (kept["graph"] != false, kept["map"] != false);
        app.streets = kept["streets"].as_bool();
        app.api = kept["api"] == true;
        app.recent = kept["recent"].as_object().cloned().unwrap_or_default();
        app.tree.open = serde_json::from_value(kept["tree"].clone()).unwrap_or_default();
        app.drafts = kept["drafts"].as_object().cloned().unwrap_or_default();
        app.apply_look(&cc.egui_ctx);
        app.hotkey = aleph_desktop::capture::Hotkey::new(&cc.egui_ctx);
        app.settings = Some(settings);
        let data = own_folder("XDG_DATA_HOME", ".local/share");
        app.start_index(&data, &cc.egui_ctx);
        app.start_history(&data);
        app.start_web(&data, &cc.egui_ctx);
        Ok(Box::new(app))
    }))
}
