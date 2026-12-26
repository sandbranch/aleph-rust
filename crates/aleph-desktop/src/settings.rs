//! Settings: a window over the page, which shows each choice as it is made.
//! The workspace's choices are in its own folder, where Aleph reads them; the
//! theme, the sections shown and the zoom are this computer's.

use crate::actions::{ACTIONS, Action, keys_here};
use crate::app::{Aleph, Page};
use crate::ask::Ask;
use crate::chrome::card;
use crate::theme::{self, Theme, accent, chrome};
use aleph_core::settings::Colors;
use eframe::egui::{self, Align2, Color32, Event, FontId, Id, Key as K, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Section {
    Workspace,
    Appearance,
    Calendar,
    Sidebar,
    Features,
    Places,
    Shortcuts,
    Storage,
    Connections,
    About,
}

const SECTIONS: [(Section, &str); 10] = [
    (Section::Workspace, "Workspace"),
    (Section::Appearance, "Appearance"),
    (Section::Calendar, "Calendar"),
    (Section::Sidebar, "Sidebar"),
    (Section::Features, "Features"),
    (Section::Places, "Places"),
    (Section::Shortcuts, "Shortcuts"),
    (Section::Storage, "Storage"),
    (Section::Connections, "Connections"),
    (Section::About, "About"),
];

/// Light, dark, or as the system is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Auto,
    Light,
    Dark,
}

/// A section's icon, and the one for the section in view.
fn sign(s: Section) -> (char, char) {
    use crate::icons::*;
    match s {
        Section::Workspace => (NOTEBOOK_16, NOTEBOOK_16_FILLED),
        Section::Appearance => (DARK_THEME_20, DARK_THEME_20_FILLED),
        Section::Calendar => (CALENDAR_LTR_16, CALENDAR_LTR_16_FILLED),
        Section::Sidebar => (PANEL_LEFT_16, PANEL_LEFT_16_FILLED),
        Section::Features => (APPS_16, APPS_16_FILLED),
        Section::Places => (LOCATION_16, LOCATION_16_FILLED),
        Section::Shortcuts => (KEYBOARD_16, KEYBOARD_16_FILLED),
        Section::Storage => (FOLDER_OPEN_16, FOLDER_OPEN_16_FILLED),
        Section::Connections => (LINK_16, LINK_16_FILLED),
        Section::About => (INFO_16, INFO_16_FILLED),
    }
}

/// What `assets` holds, and which of it no file names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    pub files: usize,
    pub bytes: u64,
    pub unused: Vec<(String, u64)>,
}

pub struct Pane {
    pub section: Section,
    name: String,
    /// The action whose new keys are waited for.
    recording: Option<&'static str>,
    said: Option<String>,
    stored: Option<Stored>,
    cleaning: bool,
    colors: Colors,
}

/// The actions whose keys the window itself holds to.
const FIXED: [&str; 6] = ["app.settings", "app.new-tab", "app.new-window", "app.select-all", "app.paste-as-clones", "app.close-tab"];

/// A key by the name Aleph's file gives it.
fn key_name(k: K) -> String {
    match k {
        K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight => format!("{k:?}"),
        K::Space => "Space".into(),
        K::Tab | K::Enter | K::Backspace | K::Delete | K::Escape | K::Home | K::End | K::PageUp | K::PageDown => format!("{k:?}"),
        _ => k.symbol_or_name().to_string(),
    }
}

/// The keys a press makes, or none for a press that is only typing.
fn chord(key: K, m: Modifiers) -> Option<String> {
    let name = key_name(key);
    let types = name.chars().count() == 1 || name == "Space";
    if types && !m.command && !m.alt {
        return None;
    }
    let mut out = String::new();
    for (on, part) in [(m.alt, "Alt+"), (m.shift, "Shift+"), (m.command, "Mod+")] {
        if on {
            out.push_str(part);
        }
    }
    Some(out + &name)
}

/// Two bindings that one press would make.
fn same(a: &str, b: &str) -> bool {
    let parts = |s: &str| {
        let s = s.to_lowercase().replace("mod", "ctrl");
        let (mods, key) = if let Some(m) = s.strip_suffix("++") { (m.to_string(), "+".to_string()) } else { s.rsplit_once('+').map_or((String::new(), s.clone()), |(m, k)| (m.into(), k.into())) };
        let mut mods: Vec<String> = mods.split('+').filter(|m| !m.is_empty()).map(str::to_string).collect();
        mods.sort();
        mods.dedup();
        (mods, key)
    };
    parts(a) == parts(b)
}

pub fn size_words(bytes: u64) -> String {
    let (mut n, mut unit) = (bytes as f64, "bytes");
    for u in ["KB", "MB", "GB"] {
        if n < 1000.0 {
            break;
        }
        (n, unit) = (n / 1000.0, u);
    }
    if unit == "bytes" || n >= 10.0 { format!("{n:.0} {unit}") } else { format!("{n:.1} {unit}") }
}

fn group(ui: &mut Ui, t: &Theme, name: &str) {
    ui.add_space(14.0);
    if !name.is_empty() {
        ui.label(egui::RichText::new(name).font(theme::semibold(12.0)).color(t.muted));
        ui.add_space(4.0);
    }
}

/// A setting: its name and what it does at the left, its control at the right.
fn row(ui: &mut Ui, t: &Theme, name: &str, what: &str, control: impl FnOnce(&mut Ui)) {
    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
    ui.horizontal(|ui| {
        let wide = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(wide * 0.56);
            ui.add_space(7.0);
            ui.label(egui::RichText::new(name).size(15.0));
            if !what.is_empty() {
                ui.label(egui::RichText::new(what).size(12.0).color(t.muted));
            }
            ui.add_space(7.0);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    let r = ui.max_rect();
    let y = ui.cursor().top() - 1.0;
    ui.painter().hline(r.x_range(), y, Stroke::new(1.0, t.rule));
}

fn switch(ui: &mut Ui, t: &Theme, name: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
    ui.painter().rect_filled(rect, 10.0, if on { t.accent } else { t.ghost });
    let x = if on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.5, if on { t.accent_on } else { t.surface });
    r.clicked()
}

/// One of a few steps, side by side. Says which was pressed.
fn steps(ui: &mut Ui, t: &Theme, of: &str, all: &[(&str, &str)], held: &str) -> Option<String> {
    let mut out = None;
    let words: Vec<_> = all.iter().map(|(_, name)| ui.painter().layout_no_wrap((*name).into(), FontId::proportional(13.0), t.ink)).collect();
    let wide: f32 = words.iter().map(|g| g.size().x + 24.0).sum();
    let (rect, _) = ui.allocate_exact_size(vec2(wide + 4.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 7.0, t.sunken);
    let mut x = rect.left() + 2.0;
    for ((id, name), g) in all.iter().zip(words) {
        let at = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(g.size().x + 24.0, 24.0));
        let r = ui.interact(at, Id::new(("setting", of, id)), Sense::click());
        r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, *id == held, format!("{of}: {name}")));
        if *id == held {
            ui.painter().rect(at, 5.0, t.surface, Stroke::new(1.0, t.rule), StrokeKind::Inside);
        } else if r.hovered() {
            ui.painter().rect_filled(at, 5.0, t.hover);
        }
        ui.painter().galley(at.center() - g.size() / 2.0, g, t.ink);
        if r.clicked() {
            out = Some((*id).to_string());
        }
        x = at.right();
    }
    out
}

fn button(ui: &mut Ui, t: &Theme, name: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(name).size(13.0)).fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(6.0)).clicked()
}

/// A color drawn along its range, with a knob to drag. Gives the new value, and whether it was let go.
fn strip(ui: &mut Ui, t: &Theme, name: &str, value: f32, most: f32, color: impl Fn(f32) -> Color32) -> (Option<f32>, bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(230.0, 22.0), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::slider(true, f64::from(value), name));
    let bar = rect.shrink2(vec2(8.0, 5.0));
    let mut mesh = egui::Mesh::default();
    const N: u32 = 72;
    for i in 0..=N {
        let f = i as f32 / N as f32;
        let (x, c) = (egui::lerp(bar.x_range(), f), color(f * most));
        mesh.colored_vertex(pos2(x, bar.top()), c);
        mesh.colored_vertex(pos2(x, bar.bottom()), c);
        if i > 0 {
            let a = 2 * i;
            mesh.add_triangle(a - 2, a - 1, a);
            mesh.add_triangle(a - 1, a, a + 1);
        }
    }
    ui.painter().add(mesh);
    ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0, t.rule), StrokeKind::Outside);
    let c = pos2(egui::lerp(bar.x_range(), (value / most).clamp(0.0, 1.0)), bar.center().y);
    ui.painter().circle(c, 8.0, color(value), Stroke::new(2.0, t.surface));
    ui.painter().circle_stroke(c, 9.0, Stroke::new(1.0, t.muted));
    let new = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked() || r.drag_started()).map(|p| (egui::remap_clamp(p.x, bar.x_range(), 0.0..=1.0) * most).min(most * 0.9999));
    (new, r.drag_stopped() || r.clicked())
}

impl Aleph {
    pub fn open_settings(&mut self, section: Section) {
        self.end_edit();
        self.menu = None;
        let name = self.ws.settings.name().unwrap_or_default();
        self.pane = Some(Pane { section, name, recording: None, said: None, stored: None, cleaning: false, colors: self.ws.settings.colors() });
    }

    /// Whether the keys go to Settings and not to the page.
    pub fn settings_take(&mut self, ctx: &egui::Context) -> bool {
        let Some(pane) = &self.pane else { return false };
        if let Some(id) = pane.recording {
            self.record(id, ctx);
            return true;
        }
        if ctx.memory(|m| m.has_focus(Id::new("workspace name"))) {
            return true;
        }
        if ctx.input(|i| i.key_pressed(K::Escape)) {
            self.pane = None;
            return true;
        }
        false
    }

    fn record(&mut self, id: &'static str, ctx: &egui::Context) {
        let (events, held) = ctx.input_mut(|i| (std::mem::take(&mut i.events), i.modifiers));
        for e in events {
            let (key, m) = match e {
                Event::Key { key, modifiers, pressed: true, .. } => (key, modifiers),
                // The system's own chords come as what they are for.
                Event::Copy => (K::C, held),
                Event::Cut => (K::X, held),
                Event::Paste(_) => (K::V, held),
                _ => continue,
            };
            let keys = match key {
                K::Escape if !m.any() => None,
                K::Backspace | K::Delete if !m.any() => {
                    self.bind(id, Some(None));
                    None
                }
                _ => match chord(key, m) {
                    Some(keys) => Some(keys),
                    None => continue,
                },
            };
            let said = keys.map(|k| self.bind(id, Some(Some(k))));
            if let Some(p) = &mut self.pane {
                p.recording = None;
                p.said = said.flatten();
            }
            return;
        }
    }

    /// The keys an action answers to now.
    pub fn keys_of(&self, a: &Action) -> String {
        match self.given.iter().find(|(id, _)| id == a.id) {
            Some((_, k)) => k.as_deref().unwrap_or("").replace("Mod", "Ctrl"),
            None => a.keys.into(),
        }
    }

    /// Gives an action keys, none (`Some(None)`), or its own back (`None`). Keys
    /// another action has leave it, and the line that says so comes back.
    pub fn bind(&mut self, id: &str, keys: Option<Option<String>>) -> Option<String> {
        let mut said = None;
        let mut given = self.given.clone();
        given.retain(|(i, _)| i != id);
        if let Some(keys) = keys {
            if let Some(k) = &keys {
                for a in ACTIONS.iter().filter(|a| a.id != id && same(&self.keys_of(a), k)) {
                    if FIXED.contains(&a.id) {
                        return Some(format!("{} belongs to {}, which keeps it.", keys_here(&k.replace("Mod", "Ctrl")), a.name));
                    }
                    given.retain(|(i, _)| i != a.id);
                    given.push((a.id.into(), None));
                    said = Some(format!("{} belonged to {}, which has no keys now.", keys_here(&k.replace("Mod", "Ctrl")), a.name));
                }
            }
            let own = ACTIONS.iter().find(|a| a.id == id).is_some_and(|a| keys.as_ref().is_some_and(|k| same(a.keys, k)));
            if !own {
                given.push((id.into(), keys));
            }
        }
        let wrote = self.ws.settings.set_shortcuts(&given);
        self.set_kept(wrote);
        self.given = given;
        said
    }

    /// Ends every change of the workspace's settings: what went wrong is said, and the watch knows the file.
    pub fn set_kept(&mut self, wrote: Result<(), String>) {
        if let Err(e) = wrote {
            self.say(&e);
        }
        if let Ok(mut w) = self.watch.lock() {
            *w = self.ws.watch();
        }
    }

    /// Sets the colors, the sizes and the keys as the settings have them.
    pub fn apply_look(&mut self, ctx: &egui::Context) {
        let dark = self.mode.is_dark(ctx);
        let colors = self.pane.as_ref().map_or_else(|| self.ws.settings.colors(), |p| p.colors);
        self.theme = Theme::with(dark, colors);
        self.theme.apply(ctx);
        let (size, width) = self.ws.settings.text_steps();
        let scale = match size.as_str() {
            "small" => 14.0 / 15.0,
            "large" => 17.0 / 15.0,
            _ => 1.0,
        };
        ctx.set_zoom_factor((self.zoom * scale).clamp(0.4, 4.0));
        self.column = match width.as_str() {
            "wide" => 900.0,
            "full" => f32::INFINITY,
            _ => 660.0,
        };
        self.continuous = self.ws.settings.continuous();
        self.given = self.ws.settings.shortcuts();
    }

    /// What `assets` holds. A file whose name stands anywhere in the workspace's files, the Trash's too, is used.
    pub fn stored(&self) -> Stored {
        let mut out = Stored::default();
        let Ok(dir) = std::fs::read_dir(self.ws.dir.join("assets")) else { return out };
        let texts = self.ws.texts().into_values().collect::<Vec<_>>().join("\n").to_lowercase();
        for e in dir.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            out.files += 1;
            out.bytes += meta.len();
            if !name.starts_with('.') && !texts.contains(&name.to_lowercase()) {
                out.unused.push((name, meta.len()));
            }
        }
        out.unused.sort();
        out
    }

    /// Merges in the copies a sync service left, which then go to the system's trash.
    pub fn merge_copies(&mut self) {
        self.end_edit();
        self.save();
        self.keep_version("aleph");
        match self.ws.merge_copies() {
            Ok(done) => {
                let stay = done.merged.iter().filter(|c| crate::outside::trash(&self.ws.dir.join(c)).is_err()).count();
                self.reload();
                let mut text = match done.merged.len() {
                    0 => return self.say("There is no copy to merge."),
                    1 => "What the copy held is in the workspace now.".to_string(),
                    n => format!("What the {n} copies held is in the workspace now."),
                };
                if done.twice > 0 {
                    text += &format!(" Rows that said something else in each: {}. Both texts are there, one after the other.", done.twice);
                }
                if stay > 0 {
                    text += " The copies couldn’t be moved to the trash, and are still in the folder.";
                }
                self.say(&text);
            }
            Err(e) => self.say(&format!("The copies weren’t merged: {e}.")),
        }
    }

    /// Moves what is still unused to the system's trash.
    fn clean_up(&mut self) {
        let unused = self.stored().unused;
        let (mut moved, mut failed) = (0, None);
        for (name, _) in &unused {
            match crate::outside::trash(&self.ws.dir.join("assets").join(name)) {
                Ok(()) => moved += 1,
                Err(e) => failed = Some(format!("{name} couldn't be moved: {e}")),
            }
        }
        self.say(&failed.unwrap_or_else(|| format!("{moved} file{} moved to the trash.", if moved == 1 { "" } else { "s" })));
    }

    pub fn settings_pane(&mut self, ctx: &egui::Context) {
        let Some(section) = self.pane.as_ref().map(|p| p.section) else { return };
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let size = vec2(720.0, 560.0).min(screen.size() - vec2(40.0, 40.0));
        let mut shut = false;
        egui::Window::new("Settings")
            .title_bar(false)
            .resizable(false)
            .default_pos(screen.center() - size / 2.0)
            .fixed_size(size)
            .constrain(true)
            .frame(card(&t).inner_margin(0.0))
            .show(ctx, |ui| {
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                let (rail, page) = all.split_left_right_at_x(all.left() + 168.0);
                ui.painter().vline(rail.right(), rail.y_range(), Stroke::new(1.0, t.rule));
                for (i, (s, name)) in SECTIONS.iter().enumerate() {
                    let at = Rect::from_min_size(rail.min + vec2(8.0, 9.0 + i as f32 * 33.0), vec2(148.0, 32.0));
                    let r = ui.interact(at, Id::new(("settings section", i)), Sense::click());
                    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, *s == section, format!("Settings: {name}")));
                    if *s == section || r.hovered() {
                        ui.painter().rect_filled(at, 8.0, t.ink.gamma_multiply(if *s == section { 0.10 } else { 0.05 }));
                    }
                    let font = if *s == section { theme::semibold(15.0) } else { theme::medium(15.0) };
                    let (plain, filled) = sign(*s);
                    crate::icons::paint(ui.painter(), if *s == section { filled } else { plain }, at.left_center() + vec2(18.5, 0.0), 17.0, t.accent);
                    ui.painter().text(at.left_center() + vec2(37.0, 0.0), Align2::LEFT_CENTER, *name, font, t.ink);
                    if r.clicked() && let Some(p) = &mut self.pane {
                        (p.section, p.recording, p.said, p.stored, p.cleaning) = (*s, None, None, None, false);
                    }
                }
                let title = SECTIONS.iter().find(|s| s.0 == section).map_or("", |s| s.1);
                ui.painter().text(page.min + vec2(24.0, 25.0), Align2::LEFT_CENTER, title, theme::semibold(15.0), t.ink);
                let c: Pos2 = page.right_top() + vec2(-29.0, 25.0);
                let r = ui.interact(Rect::from_center_size(c, Vec2::splat(26.0)), Id::new("close settings"), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close Settings"));
                if r.hovered() {
                    ui.painter().rect_filled(r.rect, 6.0, t.hover);
                }
                crate::icons::paint(ui.painter(), crate::icons::DISMISS_16, c, 20.0, t.muted);
                shut = r.clicked();
                let body = Rect::from_min_max(page.min + vec2(24.0, 44.0), page.max - vec2(8.0, 8.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    egui::ScrollArea::vertical().id_salt(("settings", title)).auto_shrink(false).show(ui, |ui| {
                        ui.set_width(body.width() - 20.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        match section {
                            Section::Workspace => self.workspace_settings(ui),
                            Section::Appearance => self.appearance(ui),
                            Section::Calendar => self.calendar_settings(ui),
                            Section::Sidebar => self.sidebar_settings(ui),
                            Section::Features => self.features_settings(ui),
                            Section::Places => self.places_settings(ui),
                            Section::Shortcuts => self.shortcuts_settings(ui),
                            Section::Storage => self.storage_settings(ui),
                            Section::Connections => self.connection_settings(ui),
                            Section::About => about(ui, &t),
                        }
                    });
                });
            });
        if shut {
            self.pane = None;
        }
    }

    fn workspace_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let folder = self.ws.dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let mut name = self.pane.as_ref().map_or(String::new(), |p| p.name.clone());
        group(ui, &t, "");
        row(ui, &t, "Name", "Shown over the sidebar. The folder keeps its own name.", |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).id(Id::new("workspace name")).hint_text(egui::RichText::new(&folder).size(15.0)).font(FontId::proportional(15.0)).frame(egui::Frame::new().fill(t.sunken).stroke(Stroke::new(1.0, t.rule_strong)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 4))).desired_width(180.0));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Workspace name"));
            if r.lost_focus() {
                let v = name.trim();
                let wrote = self.ws.settings.set("name", if v.is_empty() { serde_json::Value::Null } else { v.into() });
                self.set_kept(wrote);
            }
        });
        if let Some(p) = &mut self.pane {
            p.name = name;
        }
        row(ui, &t, "Folder", &self.ws.dir.display().to_string(), |ui| {
            if button(ui, &t, "Open another…") {
                self.choose_folder(ui.ctx());
            }
        });
        if let Some(zone) = self.ws.settings.time_zone() {
            row(ui, &t, "Zone of the files", "Every time in this workspace's files is written in this zone.", |ui| {
                ui.label(egui::RichText::new(zone).size(13.0).color(t.muted));
            });
        }
        group(ui, &t, "Numbers");
        let marks = self.ws.settings.marks();
        let mut new = None;
        row(ui, &t, "Decimal mark", "How numbers in your nodes and formulas are read and shown.", |ui| {
            new = steps(ui, &t, "Decimal mark", &[(".", "1.5"), (",", "1,5")], &marks.decimal.to_string()).map(|m| (m, marks.between.to_string()));
        });
        if marks.decimal == '.' {
            row(ui, &t, "Between a function's values", "What you type between them: SUM(1, 2) or SUM(1; 2). The files always have ;.", |ui| {
                if let Some(b) = steps(ui, &t, "Between a function's values", &[(",", ","), (";", ";")], &marks.between.to_string()) {
                    new = Some((".".into(), b));
                }
            });
        }
        if let Some((decimal, between)) = new {
            let one = |s: &str| s.chars().next().unwrap_or('.');
            let wrote = self.ws.settings.set_marks(one(&decimal), one(&between));
            self.set_kept(wrote);
            self.ws.forget_values();
            self.refresh();
        }
    }

    fn appearance(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let mode = match self.mode {
            Mode::Auto => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        group(ui, &t, "");
        row(ui, &t, "Theme", "Auto follows the system's.", |ui| {
            if let Some(m) = steps(ui, &t, "Theme", &[("system", "Auto"), ("light", "Light"), ("dark", "Dark")], mode) {
                self.mode = Mode::named(&m);
                self.apply_look(ui.ctx());
                self.keep_settings();
            }
        });
        group(ui, &t, "Text");
        let (size, width) = self.ws.settings.text_steps();
        row(ui, &t, "Text size", "", |ui| {
            if let Some(s) = steps(ui, &t, "Text size", &[("small", "Small"), ("default", "Default"), ("large", "Large")], &size) {
                let wrote = self.ws.settings.set_text_steps(&s, &width);
                self.set_kept(wrote);
                self.apply_look(ui.ctx());
            }
        });
        row(ui, &t, "Page width", "", |ui| {
            if let Some(w) = steps(ui, &t, "Page width", &[("standard", "Standard"), ("wide", "Wide"), ("full", "Full")], &width) {
                let wrote = self.ws.settings.set_text_steps(&size, &w);
                self.set_kept(wrote);
                self.apply_look(ui.ctx());
            }
        });
        self.spell_settings(ui, &t);
        group(ui, &t, "Colors");
        let Some(mut c) = self.pane.as_ref().map(|p| p.colors) else { return };
        let was = c;
        let mut let_go = false;
        let dark = t.dark;
        let ground = move |c: Colors| chrome(dark, 0.9339, 0.0134, 0.2968, 0.0199, c);
        let mut one = |ui: &mut Ui, name: &str, most: f32, at: fn(&mut Colors) -> &mut f32, paint: &dyn Fn(Colors) -> Color32| {
            row(ui, &t, name, "", |ui| {
                let now = *at(&mut c);
                let (new, done) = strip(ui, &t, name, now, most, |v| {
                    let mut c = was;
                    *at(&mut c) = v;
                    paint(c)
                });
                if let Some(v) = new {
                    *at(&mut c) = v;
                }
                let_go |= done;
            });
        };
        // The chrome's own tint is too faint to tell hues apart by.
        one(ui, "Chrome hue", 360.0, |c| &mut c.chrome_hue, &|c| chrome(dark, 0.85, 0.09, 0.45, 0.09, Colors { chrome_sat: 0.25, chrome_depth: 0.0, ..c }));
        one(ui, "Chrome vividness", 1.0, |c| &mut c.chrome_sat, &ground);
        one(ui, "Chrome depth", 1.0, |c| &mut c.chrome_depth, &ground);
        one(ui, "Accent hue", 360.0, |c| &mut c.accent_hue, &|c| accent(dark, c));
        one(ui, "Accent vividness", 1.0, |c| &mut c.accent_sat, &|c| accent(dark, c));
        ui.add_space(8.0);
        if c != Colors::default() && button(ui, &t, "Reset colors") {
            c = Colors::default();
            let_go = true;
        }
        if c != was {
            if let Some(p) = &mut self.pane {
                p.colors = c;
            }
            self.apply_look(ui.ctx());
        }
        if let_go {
            let wrote = self.ws.settings.set_colors(c);
            self.set_kept(wrote);
        }
    }

    fn calendar_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        group(ui, &t, "");
        row(ui, &t, "Continuous scrolling", "Shows the days on one page, opening on today, with a week ahead above it and the days before it below.", |ui| {
            if switch(ui, &t, "Scroll continuously", self.continuous) {
                let on = !self.continuous;
                let wrote = self.ws.settings.set("calendar", serde_json::json!({ "continuous": on }));
                self.set_kept(wrote);
                self.apply_look(ui.ctx());
                if let Page::Day(d) = self.page {
                    self.go(Page::Day(d));
                }
            }
        });
        group(ui, &t, "Tags");
        for (level, label, what) in [
            ("year", "Tag for every year", "Every year carries this tag and shows its properties."),
            ("month", "Tag for every month", "Every month carries this tag and shows its properties."),
            ("day", "Tag for every day", "Every day carries this tag and shows its properties, past days included."),
        ] {
            let name = self.ws.calendar_tag(level).unwrap_or("None").to_string();
            row(ui, &t, label, what, |ui| {
                let r = ui.add(egui::Button::new(egui::RichText::new(&name).size(13.0)).fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(6.0));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{label}: {name}")));
                if r.clicked() {
                    self.asking_at = Some(r.rect.left_bottom());
                    self.ask(Ask::LevelTag(level));
                    self.asked_now = true;
                }
            });
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Choose None to remove a tag. The values you filled in stay.").size(12.0).color(t.muted));
    }

    fn sidebar_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (count, mut lists) = self.ws.settings.sidebar();
        let mut new = None;
        group(ui, &t, "Lists");
        for (id, shown) in &mut lists {
            let on = *shown;
            let (name, what) = if *id == "pinned" { ("Pinned", "The nodes you added to favorites.") } else { ("Recent", "The last nodes you opened on this computer.") };
            row(ui, &t, name, what, |ui| {
                if switch(ui, &t, &format!("Show {name}"), on) {
                    *shown = !on;
                    new = Some(count);
                }
            });
            if *id == "recent" && on {
                row(ui, &t, "Nodes", "How many Recent lists.", |ui| {
                    if let Some(n) = steps(ui, &t, "Nodes", &[("3", "3"), ("5", "5"), ("10", "10"), ("15", "15")], &count.to_string()) {
                        new = n.parse().ok();
                    }
                });
            }
        }
        if let Some(n) = new {
            let wrote = self.ws.settings.set_sidebar(n, &lists);
            self.set_kept(wrote);
        }
    }

    fn spell_settings(&mut self, ui: &mut Ui, t: &Theme) {
        group(ui, t, "Spellcheck");
        let on = self.spells();
        row(ui, t, "Spellcheck", "Marks the words no dictionary has, in what you write. Right-click one for what it may have meant.", |ui| {
            if switch(ui, t, "Spellcheck", on) {
                let wrote = self.ws.settings.set("spellcheck", serde_json::json!(!on));
                self.set_kept(wrote);
            }
        });
        if !on {
            return;
        }
        let mut chosen = self.spell.languages();
        let before = chosen.clone();
        let all = &crate::spell::LANGUAGES;
        let here: Vec<_> = all.iter().filter(|l| self.spell.has(l.0)).collect();
        let away: Vec<_> = all.iter().filter(|l| !self.spell.has(l.0)).collect();
        for (id, name, ..) in here {
            let used = chosen.iter().any(|l| l == id);
            row(ui, t, name, "", |ui| {
                if switch(ui, t, &format!("Check {name}"), used) {
                    if used { chosen.retain(|l| l != id) } else { chosen.push((*id).into()) }
                }
            });
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Fetch another, from github.com/wooorm/dictionaries:").size(13.0).color(t.muted));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (id, name, ..) in away {
                let busy = self.spell.is_opening(id);
                if button(ui, t, &if busy { format!("{name}\u{2026}") } else { (*name).to_string() }) && !busy {
                    self.spell.fetch(id, ui.ctx());
                    if !chosen.iter().any(|l| l == id) {
                        chosen.push((*id).into());
                    }
                }
            }
        });
        if chosen != before {
            self.spell.chosen = Some(chosen);
            self.keep_settings();
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new("The languages, and the words you add, are for this computer alone.").size(12.0).color(t.muted));
    }

    fn places_settings(&mut self, ui: &mut Ui) {
        use crate::whereabouts::{CAN_READ, MADE_SAY, SEARCH_SAY, grain_name, grain_named, here_said};
        let t = self.theme.clone();
        let before = (self.world.search, self.world.made, self.world.grain, self.streets);
        group(ui, &t, "Where notes are made");
        let on = self.world.made;
        if CAN_READ {
            row(ui, &t, "Record where notes are made", MADE_SAY, |ui| {
                if switch(ui, &t, "Record where notes are made", on) {
                    self.world.made = !on;
                    self.world.read_again();
                }
            });
        } else {
            ui.label(egui::RichText::new("Not on this system yet: notes made elsewhere still say where they were made.").size(13.0).color(t.muted));
        }
        if on {
            let here = self.world.here;
            row(ui, &t, "Where you are", &here_said(here), |ui| {
                if button(ui, &t, "Read again") {
                    self.world.read_again();
                }
            });
            row(ui, &t, "How finely", "An address is about 50 meters across, a neighborhood about 1 kilometer, a city about 10 kilometers.", |ui| {
                let all = [("address", "Address"), ("neighborhood", "Neighborhood"), ("city", "City")];
                if let Some(g) = steps(ui, &t, "How finely", &all, grain_name(self.world.grain)) {
                    self.world.grain = grain_named(&g);
                }
            });
            group(ui, &t, "Your places");
            for k in self.ws.named_places() {
                let (name, quiet) = (self.ws.title(k), self.ws.is_quiet(k));
                row(ui, &t, &name, if quiet { "Nodes made here say nothing of it." } else { "Nodes made here link to it." }, |ui| {
                    if switch(ui, &t, &format!("Link notes made at {name}"), !quiet) {
                        self.ws.set_setting(k, "QUIET", (!quiet).then_some("t"));
                        self.done(None);
                    }
                });
            }
            row(ui, &t, "Name where you are", "Home, work: a node made there links to it, ahead of the neighborhood around it.", |ui| {
                let waits = self.world.is_naming();
                if button(ui, &t, if waits { "Naming\u{2026}" } else { "Name it" }) && !waits {
                    self.name_here(ui.ctx());
                }
                ui.add(egui::TextEdit::singleline(&mut self.world.name).desired_width(130.0).hint_text("Name\u{2026}"));
            });
        }
        if self.shown.1 {
            group(ui, &t, "Map");
            let streets = self.streets == Some(true);
            row(ui, &t, "Streets on the Map", crate::map::STREETS_SAY, |ui| {
                if switch(ui, &t, "Draw the Map's streets from the web", streets) {
                    self.streets = Some(!streets);
                }
            });
            let search = self.world.search == Some(true);
            row(ui, &t, "Search places in the world", SEARCH_SAY, |ui| {
                if switch(ui, &t, "Search places in the world", search) {
                    self.world.search = Some(!search);
                }
            });
            row(ui, &t, "Areas seen", "Kept on this computer, so that they are drawn again without the web.", |ui| {
                if button(ui, &t, "Forget them") {
                    self.map.streets.forget();
                }
            });
        }
        if before != (self.world.search, self.world.made, self.world.grain, self.streets) {
            self.keep_settings();
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("These are for this computer alone. The places are your workspace's.").size(12.0).color(t.muted));
    }

    fn features_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        group(ui, &t, "Sections");
        let (graph, map) = self.shown;
        row(ui, &t, "Graph", "The nodes and the links between them.", |ui| {
            if switch(ui, &t, "Turn the Graph on", graph) {
                self.shown.0 = !graph;
            }
        });
        row(ui, &t, "Map", "The nodes that have a place in the world.", |ui| {
            if switch(ui, &t, "Turn the Map on", map) {
                self.shown.1 = !map;
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new("These are for this computer alone.").size(12.0).color(t.muted));
        group(ui, &t, "Web links");
        let mut set = self.ws.settings.get("previews");
        let on = set["on"] == true;
        row(ui, &t, "Add previews automatically", "A new link's page is read from the web for its title and picture. Otherwise only when you ask, from the row's menu.", |ui| {
            if switch(ui, &t, "Add link previews automatically", on) {
                if !set.is_object() {
                    set = serde_json::json!({ "on": false, "sites": {} });
                }
                set["on"] = serde_json::json!(!on);
                let wrote = self.ws.settings.set("previews", set.clone());
                self.set_kept(wrote);
            }
        });
        group(ui, &t, "PDFs");
        let name = self.ws.clip_tag().map_or("None".into(), |k| self.ws.block(k).content.clone());
        row(ui, &t, "Tag for clippings", "Every passage clipped from a PDF from now on takes this tag. Those clipped before keep the tags they have.", |ui| {
            let r = ui.add(egui::Button::new(egui::RichText::new(&name).size(13.0)).fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(6.0));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Tag for clippings: {name}")));
            if r.clicked() {
                self.asking_at = Some(r.rect.left_bottom());
                self.ask(Ask::ClipTag);
                self.asked_now = true;
            }
        });
        if self.shown != (graph, map) {
            self.focus_pane(false);
            if self.is_off(match self.page {
                Page::Graph => "go.graph",
                Page::Map => "go.map",
                _ => "",
            }) {
                self.go(Page::Node(self.ws.home()));
            }
            self.keep_settings();
        }
    }

    fn shortcuts_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (recording, said) = self.pane.as_ref().map_or((None, None), |p| (p.recording, p.said.clone()));
        let lead = said.unwrap_or_else(|| "Click an action's keys, then type new ones. Backspace leaves it with none, and Escape keeps the ones it has.".into());
        ui.add_space(8.0);
        ui.label(egui::RichText::new(lead).size(12.0).color(t.muted));
        let mut act: Option<(&'static str, bool)> = None;
        for (name, starts) in [("Row", &["row.", "outline."][..]), ("Text", &["text."]), ("Page", &["page."]), ("Go to", &["go."]), ("App", &["app."])] {
            group(ui, &t, name);
            for a in ACTIONS.iter().filter(|a| starts.iter().any(|s| a.id.starts_with(s)) && !self.is_off(a.id)) {
                let keys = keys_here(&self.keys_of(a));
                let mine = self.given.iter().any(|(id, _)| id == a.id);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, a.name, FontId::proportional(14.0), t.ink);
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, t.rule));
                let fixed = FIXED.contains(&a.id);
                let words = if recording == Some(a.id) { "Type keys…" } else if keys.is_empty() { "None" } else { &keys };
                let g = ui.painter().layout_no_wrap(words.into(), FontId::proportional(13.0), if fixed || keys.is_empty() { t.faint } else { t.ink });
                let at = Rect::from_min_max(pos2(rect.right() - g.size().x - 20.0, rect.top() + 3.0), rect.max - vec2(0.0, 3.0));
                let r = ui.interact(at, Id::new(("keys of", a.id)), if fixed { Sense::hover() } else { Sense::click() });
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !fixed, format!("Keys of {}", a.name)));
                if !fixed {
                    ui.painter().rect(at, 5.0, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, if recording == Some(a.id) { t.accent } else { t.rule }), StrokeKind::Inside);
                }
                ui.painter().galley(at.center() - g.size() / 2.0, g, t.ink);
                if r.clicked() {
                    act = Some((a.id, false));
                }
                if mine {
                    let back = Rect::from_min_size(pos2(at.left() - 58.0, at.top()), vec2(50.0, at.height()));
                    let r = ui.interact(back, Id::new(("reset keys", a.id)), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Reset keys of {}", a.name)));
                    ui.painter().text(back.center(), Align2::CENTER_CENTER, "Reset", FontId::proportional(12.0), if r.hovered() { t.ink } else { t.muted });
                    if r.clicked() {
                        act = Some((a.id, true));
                    }
                }
            }
        }
        ui.add_space(10.0);
        if !self.given.is_empty() && button(ui, &t, "Reset all") {
            let wrote = self.ws.settings.set_shortcuts(&[]);
            self.set_kept(wrote);
            self.given.clear();
        }
        ui.add_space(16.0);
        match act {
            Some((id, true)) => {
                // Its own keys may be another action's by now.
                let own = ACTIONS.iter().find(|a| a.id == id).map(|a| a.keys.to_string()).filter(|k| !k.is_empty());
                let said = self.bind(id, own.map(Some));
                if let Some(p) = &mut self.pane {
                    p.said = said;
                }
            }
            Some((id, false)) => {
                if let Some(p) = &mut self.pane {
                    (p.recording, p.said) = (Some(id), None);
                }
            }
            None => {}
        }
    }

    fn storage_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        if self.pane.as_ref().is_some_and(|p| p.stored.is_none()) {
            let s = self.stored();
            if let Some(p) = &mut self.pane {
                p.stored = Some(s);
            }
        }
        let Some((s, cleaning)) = self.pane.as_ref().and_then(|p| Some((p.stored.clone()?, p.cleaning))) else { return };
        let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
        group(ui, &t, "Attachments");
        row(ui, &t, "In the workspace folder", "", |ui| {
            ui.label(egui::RichText::new(format!("{}, {}", files(s.files), size_words(s.bytes))).size(13.0).color(t.muted));
        });
        let bytes = s.unused.iter().map(|u| u.1).sum();
        let what = if s.unused.is_empty() { "Every file is in use.".into() } else { format!("{}, {}, in no note.", files(s.unused.len()), size_words(bytes)) };
        let mut act = None;
        row(ui, &t, "Unused", &what, |ui| {
            if !s.unused.is_empty() && !cleaning && button(ui, &t, "Clean up…") {
                act = Some("ask");
            }
        });
        if cleaning {
            ui.add_space(8.0);
            for (name, bytes) in &s.unused {
                ui.label(egui::RichText::new(format!("{name}, {}", size_words(*bytes))).size(13.0));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if button(ui, &t, "Move to the trash") {
                    act = Some("move");
                }
                if button(ui, &t, "Keep them") {
                    act = Some("keep");
                }
            });
        }
        group(ui, &t, "Aleph for iPhone");
        let on = self.for_phone();
        row(ui, &t, "Work with the phone", "Writes a copy of this workspace the phone can read, in its folder, and files the notes the phone leaves there in their days. New here, and not tried with a real phone yet: start with a workspace you can spare.", |ui| {
            if switch(ui, &t, "Work with the phone", on) {
                self.set_for_phone(!on);
            }
        });
        let copies = self.ws.copies();
        if !copies.is_empty() {
            group(ui, &t, "Written on two computers at once");
            for (copy, of) in &copies {
                ui.label(egui::RichText::new(format!("{copy}, a copy of {of}")).size(13.0));
            }
            row(ui, &t, "Copies your sync service left", "Merging puts what each holds into the workspace, row by row, and moves the copy to the trash. Where a row says something else in each, both texts stay.", |ui| {
                if button(ui, &t, "Merge them") {
                    act = Some("merge");
                }
            });
        }
        match act {
            Some("merge") => self.merge_copies(),
            Some("move") => {
                self.save();
                self.clean_up();
                if let Some(p) = &mut self.pane {
                    (p.stored, p.cleaning) = (None, false);
                }
            }
            Some(a) => {
                if let Some(p) = &mut self.pane {
                    p.cleaning = a == "ask";
                }
            }
            None => {}
        }
    }
}

impl Mode {
    pub fn is_dark(self, ctx: &egui::Context) -> bool {
        match self {
            Mode::Auto => ctx.system_theme() == Some(egui::Theme::Dark),
            m => m == Mode::Dark,
        }
    }

    pub fn named(name: &str) -> Self {
        match name {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => Mode::Auto,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Auto => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }
}

/// The lines an AI app takes to reach a workspace: the ones most apps read, and Claude Code's command.
fn mcp_lines(program: &str, dir: &str) -> (String, String) {
    let entry = serde_json::json!({ "mcpServers": { "aleph": { "command": program, "args": ["--mcp", dir] } } });
    // Quotes hold whatever a path has in it, but for the quotes themselves.
    let quoted = |s: &str| if cfg!(windows) { format!("\"{s}\"") } else { format!("'{}'", s.replace('\'', "'\\''")) };
    (serde_json::to_string_pretty(&entry).unwrap_or_default(), format!("claude mcp add aleph -- {} --mcp {}", quoted(program), quoted(dir)))
}

impl Aleph {
    fn connection_settings(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let program = crate::outside::program().map_or_else(|_| "aleph-rust".into(), |p| p.to_string_lossy().into_owned());
        let (lines, command) = mcp_lines(&program, &self.ws.dir.to_string_lossy());
        group(ui, &t, "AI apps");
        ui.label(egui::RichText::new("An AI app you set up with these lines can search this workspace, read it, and add to it and change it. It starts this program itself, with no window. What it writes says which app wrote it, and History keeps how things were.").size(13.0).color(t.muted));
        for (name, what, text) in [("Most apps", "Goes in the app’s MCP settings file.", &lines), ("Claude Code", "Goes in a terminal.", &command)] {
            row(ui, &t, name, what, |ui| {
                if button(ui, &t, if name == "Claude Code" { "Copy the command" } else { "Copy the lines" }) {
                    ui.ctx().copy_text(text.clone());
                }
            });
            ui.add_space(6.0);
            egui::Frame::new().fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(egui::RichText::new(text).monospace().size(12.0)).wrap());
            });
        }
        group(ui, &t, "Scripts (local API)");
        let blocked = self.unanswered.as_ref().map(|u| u.1.clone());
        let on = self.api && blocked.is_none();
        let what = blocked.unwrap_or_else(|| "Lets scripts on this computer call the same tools over HTTP, sending the token below as a bearer token. Nothing off this computer can reach it.".into());
        row(ui, &t, "Let scripts connect", &what, |ui| {
            if switch(ui, &t, "Let scripts connect", on) {
                self.api = !on;
                self.unanswered = None;
                self.keep_settings();
            }
        });
        let Some(at) = self.answering.as_ref().map(|a| format!("http://{}", a.at)) else { return };
        row(ui, &t, "Address", &format!("GET {at}/tools lists the tools. POST {at}/tools/<name> runs one."), |ui| {
            if button(ui, &t, "Copy the address") {
                ui.ctx().copy_text(at.clone());
            }
        });
        row(ui, &t, "Token", "Every script sends it. A new one shuts out every script that has this one.", |ui| {
            if button(ui, &t, "New token") {
                if let Some(file) = self.token_file() {
                    let _ = std::fs::remove_file(file);
                }
                self.answering = None;
            }
            if button(ui, &t, "Copy the token") {
                match self.token() {
                    Ok(token) => ui.ctx().copy_text(token),
                    Err(e) => self.say(&format!("The token can't be read: {e}")),
                }
            }
        });
    }

    fn token_file(&self) -> Option<std::path::PathBuf> {
        Some(self.settings.as_ref()?.with_file_name("api-token"))
    }

    /// The token scripts send, made when there is none. Its file is for you alone to read.
    fn token(&self) -> std::io::Result<String> {
        let Some(file) = self.token_file() else { return Err(std::io::Error::other("there is nowhere to keep it")) };
        if let Some(kept) = std::fs::read_to_string(&file).ok().map(|t| t.trim().to_string()).filter(|t| t.len() >= 32) {
            return Ok(kept);
        }
        let new = aleph_core::tools::http::token()?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // One too short to be a token would keep its own rights.
        let _ = std::fs::remove_file(&file);
        let mut how = std::fs::OpenOptions::new();
        how.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
        std::io::Write::write_all(&mut how.open(&file)?, new.as_bytes())?;
        Ok(new)
    }

    /// Answers scripts while that is on, and on the folder that is open.
    pub(crate) fn tend_api(&mut self) {
        if !self.api || self.settings.is_none() {
            self.answering = None;
            return;
        }
        if self.answering.as_ref().is_some_and(|a| a.dir == self.ws.dir) || self.unanswered.as_ref().is_some_and(|u| u.0 == self.ws.dir) {
            return;
        }
        self.answering = None;
        let port = aleph_core::tools::http::PORT;
        match self.token().and_then(|token| aleph_core::tools::http::Api::start(&self.ws.dir, &token, port)) {
            Ok(api) => {
                self.answering = Some(api);
                self.unanswered = None;
            }
            Err(e) => {
                let why = if e.kind() == std::io::ErrorKind::AddrInUse { format!("Another program on this computer uses port {port}, Aleph itself or another window of this one, so scripts can't connect. Close it, then turn this on again.") } else { format!("Scripts can't connect: {e}") };
                self.unanswered = Some((self.ws.dir.clone(), why));
            }
        }
    }
}

fn about(ui: &mut Ui, t: &Theme) {
    group(ui, t, "");
    row(ui, t, "Aleph (Rust demo)", "A demo of Aleph's outliner in Rust, on the same files.", |ui| {
        ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(13.0).color(t.muted));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_is_named_as_alephs_file_names_it() {
        let m = |ctrl, shift, alt| Modifiers { alt, ctrl, shift, mac_cmd: false, command: ctrl };
        assert_eq!(chord(K::K, m(true, true, false)).as_deref(), Some("Shift+Mod+K"));
        assert_eq!(chord(K::ArrowUp, m(false, false, true)).as_deref(), Some("Alt+ArrowUp"));
        assert_eq!(chord(K::OpenBracket, m(true, false, false)).as_deref(), Some("Mod+["));
        assert_eq!(chord(K::A, m(false, true, false)), None);
        assert_eq!(chord(K::F5, Modifiers::NONE).as_deref(), Some("F5"));
        assert!(same("Mod+Shift+K", "Shift+Ctrl+k") && same("Mod++", "Ctrl++") && !same("Mod+K", "K"));
    }

    #[test]
    #[cfg(not(windows))]
    fn the_lines_for_an_app_hold_any_path() {
        let (lines, command) = mcp_lines("/opt/My \"apps\"/aleph-rust", "/home/me/Ana's notes");
        let read: serde_json::Value = serde_json::from_str(&lines).unwrap();
        assert_eq!(read["mcpServers"]["aleph"]["args"][1], "/home/me/Ana's notes");
        assert_eq!(command, "claude mcp add aleph -- '/opt/My \"apps\"/aleph-rust' --mcp '/home/me/Ana'\\''s notes'");
    }

    #[test]
    fn sizes_in_words() {
        assert_eq!([0, 999, 1500, 12_000, 3_400_000].map(size_words), ["0 bytes", "999 bytes", "1.5 KB", "12 KB", "3.4 MB"]);
    }
}
