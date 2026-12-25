//! What stands around the page: the sidebar, the bar over the page, the
//! search box and the notices.

use crate::app::{Aleph, Page};
use crate::theme::{self, Theme};
use aleph_core::{Key, dates, search};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Key as K, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

#[derive(Clone, Copy)]
enum Icon {
    Calendar,
    Notebook,
    Graph,
    Library,
    Tags,
    Dot,
}

fn icon(ui: &Ui, i: Icon, c: Pos2, color: Color32) {
    let p = ui.painter();
    let s = Stroke::new(1.3, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([c + vec2(a.0, a.1), c + vec2(b.0, b.1)], s);
    };
    match i {
        Icon::Calendar => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(13.0)), 2.5, s, StrokeKind::Middle);
            line((-6.5, -2.5), (6.5, -2.5));
            line((-3.0, -8.0), (-3.0, -5.5));
            line((3.0, -8.0), (3.0, -5.5));
        }
        Icon::Notebook => {
            p.rect_stroke(Rect::from_center_size(c, vec2(11.0, 14.0)), 2.0, s, StrokeKind::Middle);
            line((-2.0, -3.5), (3.0, -3.5));
            line((-2.0, -0.5), (3.0, -0.5));
        }
        Icon::Graph => {
            line((-3.0, 1.0), (3.0, -3.0));
            line((-3.0, 2.0), (3.0, 4.0));
            for v in [vec2(-4.5, 1.5), vec2(4.0, -4.0), vec2(4.0, 4.5)] {
                p.circle(c + v, 2.3, ui.visuals().panel_fill, s);
            }
        }
        Icon::Library => {
            for x in [-5.0, -1.0, 3.0] {
                p.rect_stroke(Rect::from_min_size(c + vec2(x - 1.5, -6.0), vec2(3.6, 12.0)), 0.8, s, StrokeKind::Middle);
            }
        }
        Icon::Tags => {
            let shape = [vec2(0.5, -6.5), vec2(6.0, -6.0), vec2(6.5, -0.5), vec2(-0.5, 6.5), vec2(-6.5, 0.5)].map(|v| c + v).to_vec();
            p.add(Shape::closed_line(shape, s));
            p.circle_filled(c + vec2(3.0, -3.0), 1.2, color);
        }
        Icon::Dot => {
            p.circle_filled(c, 2.5, color);
        }
    }
}

pub fn card(t: &Theme) -> egui::Frame {
    egui::Frame::new().fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(8.0).inner_margin(6.0).shadow(egui::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if t.dark { 120 } else { 36 }),
    })
}

/// One line of a list to choose from.
pub fn choice(ui: &mut Ui, t: &Theme, name: &str, hint: &str, picked: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, name));
    if picked || r.hovered() {
        ui.painter().rect_filled(rect, 5.0, t.ink.gamma_multiply(if picked { 0.08 } else { 0.05 }));
    }
    let hint = ui.painter().layout_no_wrap(hint.chars().take(24).collect(), FontId::proportional(12.0), t.faint);
    let room = rect.width() - hint.size().x - 28.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), FontId::proportional(14.0), t.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, t.ink);
    ui.painter().galley(pos2(rect.right() - hint.size().x - 10.0, rect.center().y - hint.size().y / 2.0), hint, t.faint);
    r
}

#[derive(Clone)]
enum Found {
    Node(Key),
    Do(&'static str, &'static str),
}

const ACTIONS: [(&str, &str); 9] = [
    ("Open today", "Ctrl+Shift+1"),
    ("Calendar", "Ctrl+1"),
    ("Notebook", "Ctrl+2"),
    ("Graph", "Ctrl+3"),
    ("Library", "Ctrl+5"),
    ("Tags", "Ctrl+6"),
    ("Light or dark", ""),
    ("Open a folder…", ""),
    ("Undo", "Ctrl+Z"),
];

impl Aleph {
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.keys(&ctx);
        let t = self.theme.clone();
        let side = egui::Frame::new().fill(t.surface).inner_margin(egui::Margin::symmetric(8, 12));
        egui::Panel::left("sidebar").exact_size(220.0).resizable(false).frame(side).show_separator_line(true).show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
            self.bar(ui);
            if self.page == Page::Graph { self.graph_page(ui) } else { self.outline(ui) }
        });
        self.offer_list(ui);
        self.find_box(&ctx);
        if let Some((text, until)) = &self.notice {
            let now = ctx.input(|i| i.time);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.1)));
            egui::Area::new(Id::new("notice")).anchor(Align2::CENTER_BOTTOM, vec2(110.0, -24.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                card(&t).inner_margin(12.0).show(ui, |ui| ui.label(text));
            });
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        ui.spacing_mut().item_spacing.y = 1.0;
        let name = self.ws.dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        ui.painter().text(rect.left_center() + vec2(10.0, -1.0), Align2::LEFT_CENTER, name, theme::semibold(15.0), t.ink);
        r.on_hover_text(self.ws.dir.display().to_string());
        ui.add_space(6.0);
        let home = Page::Node(self.ws.home());
        let on_day = matches!(self.page, Page::Day(_));
        let on_tag = matches!(self.page, Page::Tag(_));
        for (i, name, page) in [
            (Icon::Calendar, "Calendar", Page::Calendar),
            (Icon::Notebook, "Notebook", home),
            (Icon::Graph, "Graph", Page::Graph),
            (Icon::Library, "Library", Page::Library),
            (Icon::Tags, "Tags", Page::Tags),
        ] {
            let on = self.page == page || (on_day && page == Page::Calendar) || (on_tag && page == Page::Tags);
            if entry(ui, &t, i, name, on).clicked() {
                // The Calendar opens on today, as Aleph's does.
                self.go(if page == Page::Calendar && !on_day { Page::Day(dates::today()) } else { page });
            }
        }
        let pins: Vec<Key> = self.ws.roots().into_iter().find(|(p, _)| p == "favorites.org").map_or(vec![], |(_, k)| self.ws.rows(k).map(|k| self.ws.shown(k)).collect());
        if !pins.is_empty() {
            ui.add_space(14.0);
            for pin in pins {
                if entry(ui, &t, Icon::Dot, &self.ws.title(pin), self.page == Page::Node(pin)).clicked() {
                    self.go_node(pin);
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.horizontal(|ui| {
                let quiet = |s: &str| egui::Button::new(egui::RichText::new(s).size(12.0).color(t.muted)).frame(false);
                if ui.add(quiet(if t.dark { "Light" } else { "Dark" })).clicked() {
                    self.set_dark(!t.dark, ui.ctx());
                }
                if ui.add(quiet("Open folder…")).clicked() {
                    self.choose_folder();
                }
            });
        });
    }

    fn choose_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Choose a workspace folder").pick_folder() {
            self.open_folder(&dir);
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        for (i, forward) in [false, true].into_iter().enumerate() {
            let c = rect.left_center() + vec2(32.0 + i as f32 * 34.0, 0.0);
            let can = self.can_step(forward);
            let r = ui.interact(Rect::from_center_size(c, Vec2::splat(28.0)), Id::new(("step", forward)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, if forward { "Forward" } else { "Back" }));
            if can && r.hovered() {
                ui.painter().rect_filled(r.rect, 6.0, t.hover);
            }
            let s = Stroke::new(1.4, if can { t.muted } else { t.rule });
            let d = if forward { 1.0 } else { -1.0 };
            for (a, b) in [((-7.0, 0.0), (7.0, 0.0)), ((7.0, 0.0), (1.5, -5.0)), ((7.0, 0.0), (1.5, 5.0))] {
                ui.painter().line_segment([c + vec2(a.0 * d, a.1), c + vec2(b.0 * d, b.1)], s);
            }
            if can && r.clicked() {
                self.step(forward);
            }
        }
        let hint = Rect::from_min_size(rect.right_top() + vec2(-150.0, 9.0), vec2(130.0, 26.0));
        let r = ui.interact(hint, Id::new("find"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Find"));
        ui.painter().rect_filled(hint, 6.0, if r.hovered() { t.hover } else { t.sunken });
        ui.painter().text(hint.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Find", FontId::proportional(13.0), t.muted);
        ui.painter().text(hint.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, "Ctrl+K", FontId::proportional(12.0), t.faint);
        if r.clicked() {
            self.palette = Some((String::new(), 0));
        }
    }

    fn find_box(&mut self, ctx: &egui::Context) {
        let Some((mut query, mut pick)) = self.palette.take() else { return };
        let t = self.theme.clone();
        let low = query.trim().to_lowercase();
        let mut list: Vec<Found> = search::find(&self.ws, &query, 9).into_iter().map(Found::Node).collect();
        list.extend(ACTIONS.iter().filter(|a| a.0.to_lowercase().contains(&low)).map(|a| Found::Do(a.0, a.1)));
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            let mut hit = |k: K| i.consume_key(egui::Modifiers::NONE, k);
            (hit(K::ArrowUp), hit(K::ArrowDown), hit(K::Enter), hit(K::Escape))
        });
        if !list.is_empty() {
            pick = (pick.min(list.len() - 1) + list.len() + usize::from(down) - usize::from(up)) % list.len();
        }
        let mut chosen = enter.then(|| list.get(pick).cloned()).flatten();
        let screen = ctx.content_rect();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("scrim"))).rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(21, 22, 30, if t.dark { 130 } else { 60 }));
        let area = egui::Area::new(Id::new("find box")).order(egui::Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 90.0)).show(ctx, |ui| {
            card(&t).show(ui, |ui| {
                ui.set_width(540.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                let field = egui::TextEdit::singleline(&mut query).hint_text("Find a node, or an action").font(FontId::proportional(17.0)).frame(egui::Frame::new().inner_margin(10.0)).desired_width(f32::INFINITY);
                let r = ui.add(field);
                r.request_focus();
                if r.changed() {
                    pick = 0;
                }
                for (i, f) in list.iter().enumerate() {
                    let (name, hint) = match f {
                        Found::Node(k) => (self.ws.title(*k), self.ws.path_to(*k).last().map_or(String::new(), |p| self.crumb(*p))),
                        Found::Do(name, key) => (name.to_string(), key.to_string()),
                    };
                    if choice(ui, &t, &name, &hint, i == pick).clicked() {
                        chosen = Some(f.clone());
                    }
                }
            })
        });
        let away = ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
        match chosen {
            Some(Found::Node(k)) => self.go_node(k),
            Some(Found::Do(name, _)) => match name {
                "Open today" => self.go(Page::Day(dates::today())),
                "Calendar" => self.go(Page::Calendar),
                "Notebook" => self.go(Page::Node(self.ws.home())),
                "Graph" => self.go(Page::Graph),
                "Library" => self.go(Page::Library),
                "Tags" => self.go(Page::Tags),
                "Light or dark" => self.set_dark(!t.dark, ctx),
                "Open a folder…" => self.choose_folder(),
                _ => self.undo(false),
            },
            None if !escape && !away => self.palette = Some((query, pick)),
            None => {}
        }
    }
}

fn entry(ui: &mut Ui, t: &Theme, i: Icon, name: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 33.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name));
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 7.0, t.ink.gamma_multiply(if on { 0.10 } else { 0.05 }));
    }
    icon(ui, i, rect.left_center() + vec2(18.0, 0.0), t.accent);
    let font = if on { theme::semibold(15.0) } else { FontId::proportional(15.0) };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), font, t.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 46.0);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left() + 37.0, rect.center().y - g.size().y / 2.0), g, t.ink);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
