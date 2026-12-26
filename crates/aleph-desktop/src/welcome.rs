//! The first screen, before there is a workspace (`WorkspaceSetup.tsx`).

use crate::theme::{self, Theme};
use crate::{icons, shell};
use eframe::egui::text::{CCursor, LayoutJob, TextFormat};
use eframe::egui::{self, Align, CursorIcon, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const WIDE: f32 = 440.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Create(PathBuf),
    Open(PathBuf),
    Sample,
}

#[derive(Default)]
pub struct Welcome {
    /// The workspaces opened before, the last one first.
    pub recent: Vec<PathBuf>,
    pub error: Option<String>,
}

/// Where a new workspace goes, asked of the person: its name and its place.
pub fn new_place() -> Option<PathBuf> {
    crate::outside::chosen(|d| d.set_title("New workspace").set_file_name("Notes").save_file())
}

pub fn old_place() -> Option<PathBuf> {
    crate::outside::chosen(|d| d.set_title("Choose a workspace folder").pick_folder())
}

/// A folder's path with the home folder as `~`.
pub fn short(dir: &Path) -> String {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    match home.as_ref().and_then(|h| dir.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => dir.display().to_string(),
    }
}

pub fn name(dir: &Path) -> String {
    dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned())
}

impl Welcome {
    pub fn show(&mut self, ui: &mut Ui, t: &Theme) -> Option<Choice> {
        let mut inner = shell::begin(ui, t, true);
        let mut choice = None;
        let all = inner.max_rect();
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut inner, |ui| {
            let sub = sentence(ui, t);
            let recent: Vec<&PathBuf> = self.recent.iter().filter(|d| d.join("home.org").exists()).take(5).collect();
            let under = if recent.is_empty() { 0.0 } else { 32.0 + 24.0 + 46.0 * recent.len() as f32 };
            let tall = 38.0 + 12.0 + sub.size().y + 32.0 + 72.5 * 2.0 + 10.0 + under;
            // A little above the middle, where the eye expects it.
            let top = all.top() + 32.0 + ((all.height() * 0.94 - 64.0 - tall) / 2.0).max(0.0);
            let wide = WIDE.min(all.width() - 64.0);
            let (left, mut y) = (all.center().x - wide / 2.0, top);
            let title = ui.painter().layout_job(LayoutJob::single_section("Welcome to Aleph".into(), TextFormat { font_id: theme::semibold(29.0), color: t.ink, extra_letter_spacing: -0.6, line_height: Some(38.0), ..Default::default() }));
            let r = ui.interact(Rect::from_min_size(pos2(left, y), vec2(wide, 38.0)), Id::new("welcome title"), Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "Welcome to Aleph"));
            ui.painter().galley(pos2(all.center().x - title.size().x / 2.0, y), title, t.ink);
            y += 50.0;
            paint_sentence(ui, t, &sub, pos2(all.center().x, y));
            y += sub.size().y + 32.0;
            let place = |y: f32| Rect::from_min_size(pos2(left, y), vec2(wide, 72.5));
            if button(ui, t, place(y), icons::FOLDER_ADD_24, "Create new workspace", "Choose its name and where its folder goes", true).clicked() {
                choice = new_place().map(Choice::Create);
            }
            y += 82.5;
            if button(ui, t, place(y), icons::FOLDER_OPEN_24, "Open existing workspace", "Choose a workspace folder you already have", false).clicked() {
                choice = old_place().map(Choice::Open);
            }
            y += 72.5;
            if !recent.is_empty() {
                y += 32.0;
                ui.painter().text(pos2(left + 12.0, y), egui::Align2::LEFT_TOP, "Recent workspaces", theme::semibold(12.0), t.faint);
                y += 24.0;
                for dir in recent {
                    let rect = Rect::from_min_size(pos2(left, y), vec2(wide, 44.0));
                    let r = ui.interact(rect, Id::new(("recent", dir)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name(dir)));
                    if r.hovered() {
                        ui.painter().rect_filled(rect, 8.0, t.hover);
                    }
                    ui.painter().text(rect.left_top() + vec2(12.0, 5.0), egui::Align2::LEFT_TOP, name(dir), FontId::proportional(15.0), t.ink);
                    ui.painter().text(rect.left_top() + vec2(12.0, 24.0), egui::Align2::LEFT_TOP, short(dir), FontId::proportional(12.0), t.muted);
                    if r.clicked() {
                        choice = Some(Choice::Open(dir.clone()));
                    }
                    y += 46.0;
                }
            }
            if let Some(e) = &self.error {
                let g = ui.painter().layout(e.clone(), FontId::proportional(15.0), t.danger, wide - 24.0);
                let r = Rect::from_min_size(pos2(left, y + 16.0), vec2(wide, g.size().y + 20.0));
                ui.painter().rect(r, 10.0, t.danger.gamma_multiply(0.08), Stroke::new(1.0, t.danger), StrokeKind::Inside);
                ui.painter().galley(r.min + vec2(12.0, 10.0), g, t.danger);
                y = r.bottom();
            }
            // Aleph has none of this: a look around costs no folder of your own.
            let g = ui.painter().layout_no_wrap("Look around in a sample first".into(), FontId::proportional(13.0), t.muted);
            let r = Rect::from_min_size(pos2(all.center().x - g.size().x / 2.0, y + 22.0), g.size());
            let hit = ui.interact(r.expand(6.0), Id::new("sample"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Look around in a sample first"));
            let ink = if hit.hovered() { t.ink } else { t.muted };
            ui.painter().galley_with_override_text_color(r.min, g, ink);
            if hit.clicked() {
                choice = Some(Choice::Sample);
            }
            ui.allocate_rect(Rect::from_min_max(all.min, pos2(all.right(), (r.bottom() + 24.0).max(all.top()))), Sense::hover());
        });
        shell::end(ui, t);
        choice
    }
}

const BEFORE: &str = "Your workspace is a folder on your disk. Aleph keeps your notes in it as plain-text ";
const CODE: &str = ".org";
const AFTER: &str = " files, with your attachments beside them. Put it anywhere, including a synced folder such as iCloud Drive or Dropbox.";

/// What a workspace is, in lines as even as they come.
fn sentence(ui: &Ui, t: &Theme) -> Arc<egui::Galley> {
    let lay = |wide: f32| {
        let mut job = LayoutJob { halign: Align::Center, ..Default::default() };
        job.wrap.max_width = wide;
        let f = TextFormat { font_id: FontId::proportional(15.0), color: t.muted, line_height: Some(22.5), extra_letter_spacing: -0.06, valign: Align::Center, ..Default::default() };
        job.append(BEFORE, 0.0, f.clone());
        job.append(CODE, 5.0, TextFormat { font_id: FontId::monospace(12.0), color: t.ink, line_height: Some(21.0), valign: Align::BOTTOM, ..f.clone() });
        job.append(AFTER, 5.0, f);
        ui.painter().layout_job(job)
    };
    let all = WIDE.min(ui.available_width() - 64.0).max(120.0);
    let mut best = lay(all);
    let lines = best.rows.len();
    let mut wide = all - 4.0;
    while wide > 120.0 {
        let next = lay(wide);
        if next.rows.len() > lines {
            break;
        }
        best = next;
        wide -= 4.0;
    }
    best
}

fn paint_sentence(ui: &Ui, t: &Theme, g: &Arc<egui::Galley>, at: egui::Pos2) {
    let n = BEFORE.chars().count();
    let (a, b) = (g.pos_from_cursor(CCursor::new(n)), g.pos_from_cursor(CCursor::new(n + CODE.len())));
    if (a.top() - b.top()).abs() < 1.0 {
        let r = Rect::from_min_max(pos2(a.left(), a.center().y - 10.0), pos2(b.left() - 5.0, a.center().y + 10.0)).translate(at.to_vec2());
        ui.painter().rect_filled(r.expand2(vec2(5.0, 0.0)), 6.0, t.hover);
    }
    ui.painter().galley(at, g.clone(), t.muted);
}

fn button(ui: &Ui, t: &Theme, rect: Rect, icon: char, title: &str, sub: &str, primary: bool) -> Response {
    let r = ui.interact(rect, Id::new(("welcome", title)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
    let (fill, line, ink) = match (primary, r.hovered()) {
        (true, over) => (if over { t.accent_hover } else { t.accent }, if over { t.accent_hover } else { t.accent }, t.accent_on),
        (false, true) => (t.hover, t.rule_strong, t.ink),
        (false, false) => (t.surface, t.rule, t.ink),
    };
    let p = ui.painter();
    p.rect(rect, 10.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    icons::paint(p, icon, rect.left_top() + vec2(29.0, 36.25), 24.0, ink);
    p.text(rect.left_top() + vec2(55.0, 26.2), egui::Align2::LEFT_CENTER, title, theme::medium(15.0), ink);
    p.text(rect.left_top() + vec2(55.0, 48.5), egui::Align2::LEFT_CENTER, sub, FontId::proportional(12.0), ink.gamma_multiply(0.7));
    r
}
