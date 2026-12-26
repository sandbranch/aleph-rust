//! A page as it was: the bar that steps through a node's versions, the page
//! drawn from one of them, and Restore. The version is a workspace of its own,
//! put in place of the live one only while the page is drawn, so nothing typed
//! or run can reach it, and nothing of it can reach the files.

use crate::app::{Aleph, Page};
use crate::ask::{Act, Ask};
use crate::theme;
use aleph_core::history::{History, Version, version_line};
use aleph_core::{Key, Workspace, dates};
use chrono::{DateTime, Local, Utc};
use eframe::egui::{self, Align2, FontId, Id, Rect, Sense, Ui, WidgetInfo, WidgetType, vec2};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// How long after the last edit a version is kept, and the longest an edit waits.
const QUIET: f64 = 30.0;
const LONGEST: f64 = 600.0;
/// How often the versions go into the folder's own copy. They do at the close too.
const CARRIED: f64 = 1800.0;

pub struct Past {
    pub id: String,
    pub versions: Vec<Version>,
    pub at: usize,
    ws: Workspace,
}

/// A version's day and time, as the list names them.
pub fn when(v: &Version) -> (String, String) {
    let at: DateTime<Local> = DateTime::<Utc>::from_timestamp(v.at, 0).unwrap_or_default().into();
    (dates::day_label(at.date_naive()), at.format("%H:%M").to_string())
}

impl Aleph {
    /// Starts keeping versions of this workspace, in `data`.
    pub fn start_history(&mut self, data: &Path) {
        self.keep_version("aleph");
        self.past = None;
        let mut h = DefaultHasher::new();
        self.ws.dir.hash(&mut h);
        self.history = match History::open(&data.join(format!("history/{:016x}/history.git", h.finish())), &self.ws.dir) {
            Ok(h) => Some(h),
            Err(e) => {
                eprintln!("No history is kept: {e}");
                None
            }
        };
        self.history_data = Some(data.to_path_buf());
        // What changed since the last version was not changed here.
        self.unkept = None;
        self.keep_texts("outside");
    }

    fn keep_texts(&self, writer: &'static str) {
        if let Some(h) = &self.history {
            h.keep(self.ws.texts(), writer, Utc::now().timestamp());
        }
    }

    /// Keeps what was saved since the last version as one.
    pub fn keep_version(&mut self, writer: &'static str) {
        if self.unkept.take().is_some() || writer == "outside" {
            self.keep_texts(writer);
        }
    }

    /// A save went through: its version comes once the edits pause.
    pub fn saved_at(&mut self, now: f64) {
        let first = self.unkept.map_or(now, |(first, _)| first);
        self.unkept = Some((first, now));
    }

    pub fn tick_history(&mut self, now: f64) {
        if let Some((first, last)) = self.unkept
            && !self.ws.is_dirty()
            && (now - last > QUIET || now - first > LONGEST)
        {
            self.keep_version("aleph");
        }
        if let Some(h) = &self.history
            && now - self.carried > CARRIED
        {
            self.carried = now;
            h.carry();
        }
    }

    pub fn open_history(&mut self, node: Key) {
        self.let_go(&crate::app::Page::Node(node));
        self.focus_pane(false);
        self.end_edit();
        let Some(id) = self.ws.id(node).map(str::to_string) else { return };
        if self.ws.is_dirty() {
            self.save();
        }
        self.keep_version("aleph");
        let Some(h) = &self.history else { return self.say("History needs git, and there is none on this computer.") };
        match h.versions(&id) {
            Ok(v) if v.is_empty() => self.say("No versions yet"),
            Ok(versions) => {
                self.go_node(node);
                self.show_version(id, versions, 0);
            }
            Err(e) => self.say(&format!("The versions couldn’t be read: {e}")),
        }
    }

    fn show_version(&mut self, id: String, versions: Vec<Version>, at: usize) {
        let (Some(h), Some(v)) = (&self.history, versions.get(at)) else { return };
        match h.texts(&v.commit) {
            Ok(texts) => {
                let ws = Workspace::of_texts(&self.ws.dir, &texts);
                self.scroll_top = self.past.is_none();
                self.past = Some(Past { id, versions, at, ws });
            }
            Err(e) => self.say(&format!("That version couldn’t be read: {e}")),
        }
    }

    pub fn to_version(&mut self, at: usize) {
        if let Some(p) = self.past.take() {
            self.show_version(p.id, p.versions, at);
        }
    }

    pub fn close_history(&mut self) {
        self.past = None;
        self.scroll_top = true;
    }

    pub fn restore_page(&mut self) {
        let Some(p) = self.past.take() else { return };
        if self.ws.restore_version(&p.ws, &p.id) {
            self.done(None);
            self.say(&format!("Restored. {} takes it back.", crate::actions::keys_here("Ctrl+Z")));
        }
        self.scroll_top = true;
        self.refresh();
    }

    pub fn past_bar(&mut self, ui: &mut Ui) {
        let Some(p) = &self.past else { return };
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, t.sunken);
        let v = &p.versions[p.at];
        let (day, time) = when(v);
        let line = format!("{day}, {time}   {}", version_line(&self.ws, v, &p.id));
        let there = p.ws.find(&p.id).is_some();
        let (at, last) = (p.at, p.versions.len() - 1);
        let button = |x: f32, right: bool, name: &str, can: bool| {
            let g = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(13.0), if can { t.ink } else { t.ghost });
            let w = g.size().x + 20.0;
            let r = Rect::from_min_size(egui::pos2(if right { x - w } else { x }, rect.top() + 7.0), vec2(w, 26.0));
            let hit = ui.interact(r, Id::new(("history", name)), if can { Sense::click() } else { Sense::hover() });
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
            if can && hit.hovered() {
                ui.painter().rect_filled(r, 6.0, t.hover);
            }
            ui.painter().galley(r.min + vec2(10.0, 13.0 - g.size().y / 2.0), g, t.ink);
            (r, hit.clicked())
        };
        let (r, older) = button(rect.left() + 20.0, false, "Older", at < last);
        let (r, list) = button(r.right() + 4.0, false, &line, true);
        let list_at = r.left_bottom();
        let (r, newer) = button(r.right() + 4.0, false, "Newer", at > 0);
        let end = r.right();
        let (r, close) = button(rect.right() - 20.0, true, "Close", true);
        let (r, restore) = button(r.left() - 4.0, true, "Restore", there);
        if !there && r.left() - end > 170.0 {
            ui.painter().text(egui::pos2(r.left() - 10.0, rect.center().y), Align2::RIGHT_CENTER, "Not in this version", FontId::proportional(theme::SMALL), t.muted);
        }
        if older {
            self.to_version(at + 1);
        } else if newer {
            self.to_version(at - 1);
        } else if close {
            self.close_history();
        } else if restore {
            self.restore_page();
        } else if list {
            self.asking_at = Some(list_at);
            self.asked_now = true;
            self.ask(Ask::Versions);
        }
    }

    /// Draws the page from the version, the live workspace set aside meanwhile.
    pub fn past_page(&mut self, ui: &mut Ui) {
        let Some(mut p) = self.past.take() else { return };
        let page = match p.ws.find(&p.id) {
            Some(k) => self.page_in(&p.ws, k),
            None => {
                self.past = Some(p);
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label("This node wasn’t here yet."));
                return;
            }
        };
        let live_page = std::mem::replace(&mut self.page, page);
        std::mem::swap(&mut self.ws, &mut p.ws);
        self.looking = true;
        self.outline(ui);
        self.looking = false;
        std::mem::swap(&mut self.ws, &mut p.ws);
        self.page = live_page;
        // Its rows are the version's: no key may act on them.
        self.rows.clear();
        self.drag = None;
        self.past = Some(p);
        if let Some(id) = self.went.take() {
            self.past = None;
            match self.ws.find(&id) {
                Some(k) => self.go_node(k),
                None => self.say("That node isn’t in the workspace now."),
            }
        }
    }

    fn page_in(&self, ws: &Workspace, k: Key) -> Page {
        match dates::read_day(&ws.block(k).content) {
            Some(d) if ws.day(d) == Some(k) => Page::Day(d),
            _ => Page::Node(k),
        }
    }

    pub fn versions_to_pick(&self) -> Vec<(String, String, bool, Act)> {
        let Some(p) = &self.past else { return vec![] };
        let one = |(i, v): (usize, &Version)| {
            let (day, time) = when(v);
            (format!("{day}, {time}"), version_line(&self.ws, v, &p.id), i == p.at, Act::Version(i))
        };
        p.versions.iter().enumerate().map(one).collect()
    }
}
