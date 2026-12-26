#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aleph_core::Workspace;
use aleph_desktop::app::Aleph;
use aleph_desktop::settings::Mode;
use aleph_desktop::shell;
use aleph_desktop::theme::Theme;
use aleph_desktop::welcome::{Choice, Welcome};
use eframe::egui;
use std::path::{Path, PathBuf};

const USAGE: &str = "aleph-rust [--dark] [FOLDER]
aleph-rust --mcp FOLDER

FOLDER is an Aleph workspace: a folder that holds home.org. An empty or new
folder becomes one. With none, the folder opened last opens, or a first screen
to make or choose one from. It has a sample too, a copy that your edits stay in.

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

fn open(dir: &Path) -> std::io::Result<Workspace> {
    let empty = !dir.exists() || std::fs::read_dir(dir)?.next().is_none();
    if empty { Workspace::create(dir) } else { Workspace::open(dir) }
}

/// A new workspace's folder, which has to be new or empty.
fn create(dir: &Path) -> std::io::Result<Workspace> {
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        return Err(std::io::Error::other(format!("There is something in {} already. Choose another name, or open it as a workspace.", dir.display())));
    }
    Workspace::create(dir)
}

/// What the window shows: the first screen, until there is a workspace.
struct Window {
    welcome: Welcome,
    app: Option<Box<Aleph>>,
    kept: serde_json::Value,
    settings: PathBuf,
    mode: Mode,
    zoom: f32,
    look: Option<(bool, Theme)>,
}

impl Window {
    fn start(&mut self, ctx: &egui::Context, ws: Workspace) {
        let kept = &self.kept;
        let dir = ws.dir.clone();
        let mut app = Aleph::new(ctx, ws, false);
        (app.mode, app.zoom) = (self.mode, self.zoom);
        app.shown = (kept["graph"] != false, kept["map"] != false);
        app.streets = kept["streets"].as_bool();
        app.world.search = kept["search_world"].as_bool();
        app.world.made = kept["made"] == true;
        app.spell.chosen = serde_json::from_value(kept["spell"].clone()).unwrap_or_default();
        app.world.grain = aleph_desktop::whereabouts::grain_named(kept["made_at"].as_str().unwrap_or(""));
        app.api = kept["api"] == true;
        app.phone_folders = kept["phone"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(PathBuf::from)).collect();
        app.more = kept["more"] == true;
        app.recent = kept["recent"].as_object().cloned().unwrap_or_default();
        app.tree.open = serde_json::from_value(kept["tree"].clone()).unwrap_or_default();
        app.drafts = kept["drafts"].as_object().cloned().unwrap_or_default();
        app.folders = std::mem::take(&mut self.welcome.recent);
        app.opened(&dir);
        app.apply_look(ctx);
        app.hotkey = aleph_desktop::capture::Hotkey::new(ctx);
        app.settings = Some(self.settings.clone());
        let data = own_folder("XDG_DATA_HOME", ".local/share");
        app.start_index(&data, ctx);
        app.start_history(&data);
        app.start_spell(&data);
        app.start_web(&data, ctx);
        app.keep_settings();
        self.app = Some(Box::new(app));
    }

    fn first_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dark = self.mode.is_dark(&ctx);
        if self.look.as_ref().is_none_or(|l| l.0 != dark) {
            let theme = Theme::new(dark);
            theme.apply(&ctx);
            self.look = Some((dark, theme));
        }
        let Some((_, theme)) = self.look.clone() else { return };
        let ws = match self.welcome.show(ui, &theme) {
            Some(Choice::Create(dir)) => create(&dir),
            Some(Choice::Open(dir)) => open(&dir),
            Some(Choice::Sample) => sample().and_then(|dir| Workspace::open(&dir)),
            None => return,
        };
        match ws {
            Ok(ws) => self.start(&ctx, ws),
            Err(e) => self.welcome.error = Some(e.to_string()),
        }
        ctx.request_repaint();
    }
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        shell::inset(ctx, raw);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if OWN_FRAME { [0.0; 4] } else { visuals.panel_fill.to_normalized_gamma_f32() }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(app) = &mut self.app {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match &mut self.app {
            Some(app) => app.ui(ui, frame),
            None => self.first_screen(ui),
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(app) = &mut self.app {
            app.on_exit(gl);
        }
    }
}

/// GNOME draws no frame around a window under Wayland.
const OWN_FRAME: bool = cfg!(target_os = "linux");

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
    aleph_core::tools::use_meaning(Box::new(|dir| {
        let data = own_folder("XDG_DATA_HOME", ".local/share");
        Box::new(aleph_desktop::meaning::Aside { model: aleph_desktop::meaning::model_in(&data), kept: aleph_desktop::meaning::vectors_of(&data, dir) })
    }));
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
    // The sample is nobody's workspace: with that alone, the first screen comes again.
    let own = own_folder("XDG_DATA_HOME", ".local/share").join("Sample");
    let known = |f: &PathBuf| f.join("home.org").exists() && *f != own;
    let folder = folder.or_else(|| kept["folder"].as_str().map(PathBuf::from).filter(known));
    let ws = folder.map(|f| {
        open(&f).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        })
    });
    let recent = kept["folders"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(PathBuf::from)).filter(known).collect();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/aleph-rust.png")).unwrap_or_default();
    let look = egui::ViewportBuilder::default().with_title("Aleph (Rust demo)").with_app_id("aleph-rust").with_icon(icon).with_inner_size([1232.0, 832.0]).with_min_inner_size([560.0, 360.0]);
    let options = eframe::NativeOptions { viewport: if OWN_FRAME { shell::asked(look) } else { look }, ..Default::default() };
    eframe::run_native("aleph-rust", options, Box::new(move |cc| {
        // Its own keys for this keep the size between runs.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        aleph_desktop::theme::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(zoom);
        if OWN_FRAME {
            shell::turn_on(&cc.egui_ctx);
        }
        let mut window = Window { welcome: Welcome { recent, error: None }, app: None, kept, settings, mode, zoom, look: None };
        if let Some(ws) = ws {
            window.start(&cc.egui_ctx, ws);
        }
        Ok(Box::new(window))
    }))
}
