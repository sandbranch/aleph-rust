//! What stands around the page: the sidebar, the bar over the page, the
//! search box and the notices.

use crate::app::{Aleph, Page};
use crate::ask::Ask;
use crate::emoji::Label;
use crate::theme::{self, Theme};
use aleph_core::{Key, dates};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

enum Icon {
    Calendar,
    Notebook,
    Graph,
    Map,
    Library,
    Tags,
    Fields,
    Trash,
    Dot,
    /// A node's own, an emoji.
    Own(String),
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
        Icon::Map => {
            p.circle_stroke(c, 6.8, s);
            line((-6.8, 0.0), (6.8, 0.0));
            p.add(Shape::ellipse_stroke(c, vec2(3.0, 6.8), s));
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
        Icon::Fields => {
            for (y, x) in [(-4.0, -2.0), (0.5, 2.5), (5.0, -0.5)] {
                line((-6.0, y), (6.0, y));
                p.circle(c + vec2(x, y), 1.9, ui.visuals().panel_fill, s);
            }
        }
        Icon::Trash => {
            line((-6.0, -4.5), (6.0, -4.5));
            line((-2.0, -6.5), (2.0, -6.5));
            line((-4.5, -4.5), (-3.5, 6.5));
            line((4.5, -4.5), (3.5, 6.5));
            line((-3.5, 6.5), (3.5, 6.5));
        }
        Icon::Dot => {
            p.circle_filled(c, 2.5, color);
        }
        Icon::Own(e) => crate::emoji::one(p, &e, c, 16.0, color),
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
    let g = Label::new(ui.painter(), name, FontId::proportional(14.0), t.ink, room);
    let y = rect.center().y - g.size().y / 2.0;
    g.paint(ui.painter(), pos2(rect.left() + 10.0, y));
    ui.painter().galley(pos2(rect.right() - hint.size().x - 10.0, rect.center().y - hint.size().y / 2.0), hint, t.faint);
    r
}

impl Aleph {
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        // The capture has the keys while it is open.
        if self.capture.is_none() {
            self.keys(&ctx);
        }
        let t = self.theme.clone();
        let side = egui::Frame::new().fill(t.surface).inner_margin(egui::Margin::symmetric(8, 12));
        let writing = self.writing && !matches!(self.page, Page::Graph | Page::Map) && self.past.is_none();
        if !self.sidebar_shut && !writing {
            egui::Panel::left("sidebar").exact_size(220.0).resizable(false).frame(side).show_separator_line(true).show(ui, |ui| self.in_pane(false, ui, |s, ui| s.sidebar(ui)));
        }
        // Drawn before the page, so the page takes what is left.
        if self.has_side() && !writing {
            egui::Panel::right("side").default_size(420.0).size_range(320.0..=760.0).frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| self.in_pane(true, ui, |s, ui| s.side_pane(ui)));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
            self.in_pane(false, ui, |s, ui| {
                if !writing {
                    s.tab_strip(ui);
                    s.bar(ui);
                }
                s.past_bar(ui);
                if s.past.is_some() {
                    s.past_page(ui);
                } else if s.page == Page::Graph {
                    s.graph_page(ui);
                } else if s.page == Page::Map {
                    s.map_page(ui);
                } else {
                    s.outline(ui);
                }
            });
        });
        // Let go only now: either pane may be where the row was dropped.
        if ui.input(|i| i.pointer.any_released() || i.key_pressed(egui::Key::Escape)) {
            self.drag = None;
        }
        self.offer_list(ui);
        self.settings_pane(&ctx);
        self.date_box(&ctx);
        self.ask_box(&ctx);
        self.viewer(&ctx);
        self.capture_window(&ctx);
        if let Some((text, until)) = &self.notice {
            let now = ctx.input(|i| i.time);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.1)));
            egui::Area::new(Id::new("notice")).anchor(Align2::CENTER_BOTTOM, vec2(110.0, -24.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                card(&t).inner_margin(12.0).show(ui, |ui| {
                    // As wide as its words, up to a line that is still easy to read.
                    let wide = ui.painter().layout_no_wrap(text.clone(), egui::TextStyle::Body.resolve(ui.style()), t.ink).size().x;
                    ui.set_width(wide.min(420.0));
                    ui.label(text)
                });
            });
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        ui.spacing_mut().item_spacing.y = 1.0;
        let name = self.ws.settings.name().or_else(|| Some(self.ws.dir.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        let name = self.ws.settings.emoji().map_or(name.clone(), |e| format!("{e} {name}"));
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        let g = Label::new(ui.painter(), &name, theme::semibold(15.0), t.ink, rect.width() - 16.0);
        let y = rect.center().y - 1.0 - g.size().y / 2.0;
        g.paint(ui.painter(), pos2(rect.left() + 10.0, y));
        r.on_hover_text(self.ws.dir.display().to_string());
        ui.add_space(6.0);
        let home = Page::Node(self.ws.home());
        let on_day = matches!(self.page, Page::Day(_) | Page::Month(_) | Page::Year(_));
        let on_tag = matches!(self.page, Page::Tag(_));
        for (i, name, page) in [
            (Icon::Calendar, "Calendar", Page::Calendar),
            (Icon::Notebook, "Notebook", home),
            (Icon::Graph, "Graph", Page::Graph),
            (Icon::Map, "Map", Page::Map),
            (Icon::Library, "Library", Page::Library),
            (Icon::Tags, "Tags", Page::Tags),
            (Icon::Fields, "Properties", Page::Fields),
            (Icon::Trash, "Trash", Page::Trash),
        ] {
            if self.is_off(match page {
                Page::Graph => "go.graph",
                Page::Map => "go.map",
                _ => "",
            }) {
                continue;
            }
            let on = self.page == page || (on_day && page == Page::Calendar) || (on_tag && page == Page::Tags);
            if entry(ui, &t, i, name, on).clicked() {
                // The Calendar opens on today, as Aleph's does.
                self.go(if page == Page::Calendar && !on_day { Page::Day(dates::today()) } else { page });
            }
        }
        let (count, lists) = self.ws.settings.sidebar();
        for (id, _) in lists.into_iter().filter(|l| l.1) {
            let (name, keys): (&str, Vec<Key>) = if id == "pinned" {
                ("Pinned", self.ws.roots().into_iter().find(|(p, _)| p == "favorites.org").map_or(vec![], |(_, k)| self.ws.rows(k).map(|k| self.ws.shown(k)).collect()))
            } else {
                ("Recent", self.recent_ids().iter().filter_map(|i| self.ws.find(i)).filter(|k| !self.ws.is_trashed(*k)).take(count).collect())
            };
            if keys.is_empty() {
                continue;
            }
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, theme::semibold(12.0), t.faint);
            for key in keys {
                let page = self.page_of(key);
                let i = self.ws.setting(key, "ICON").map_or(Icon::Dot, Icon::Own);
                if entry(ui, &t, i, &self.ws.title(key), self.page == page).clicked() {
                    self.go(page);
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.horizontal(|ui| {
                let quiet = |s: &str| egui::Button::new(egui::RichText::new(s).size(12.0).color(t.muted)).frame(false);
                if ui.add(quiet("Settings")).clicked() {
                    self.run("app.settings", ui.ctx());
                }
                if ui.add(quiet("Open folder…")).clicked() {
                    self.choose_folder(ui.ctx());
                }
            });
        });
    }

    /// The pages open side by side, shown when there are two or more.
    fn tab_strip(&mut self, ui: &mut Ui) {
        if self.tabs.len() < 2 {
            return;
        }
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, t.sunken);
        let wide = (rect.width() / self.tabs.len() as f32).min(190.0);
        let mut act = None;
        for i in 0..self.tabs.len() {
            let on = i == self.tab;
            let name = self.page_name(if on { &self.page } else { &self.tabs[i].page });
            let r = Rect::from_min_size(rect.min + vec2(i as f32 * wide, 3.0), vec2(wide - 2.0, 31.0));
            let hit = ui.interact(r, Id::new(("page tab", i)), Sense::click());
            hit.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, format!("Tab {name}")));
            if on || hit.hovered() {
                ui.painter().rect_filled(r, 6.0, if on { t.surface } else { t.hover });
            }
            let g = Label::new(ui.painter(), &name, FontId::proportional(13.0), if on { t.ink } else { t.muted }, wide - 40.0);
            let y = r.center().y - g.size().y / 2.0;
            g.paint(ui.painter(), pos2(r.left() + 10.0, y));
            let c = r.right_center() - vec2(14.0, 0.0);
            let shut = ui.interact(Rect::from_center_size(c, Vec2::splat(18.0)), Id::new(("shut tab", i)), Sense::click());
            shut.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close tab"));
            let s = Stroke::new(1.2, if shut.hovered() { t.ink } else { t.faint });
            ui.painter().line_segment([c - Vec2::splat(3.0), c + Vec2::splat(3.0)], s);
            ui.painter().line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], s);
            if shut.clicked() || hit.middle_clicked() {
                act = Some((i, true));
            } else if hit.clicked() {
                act = Some((i, false));
            }
        }
        match act {
            Some((i, true)) => self.close_tab(i),
            Some((i, false)) => self.to_tab(i),
            None => {}
        }
    }

    fn name_of(&self, id: &str) -> String {
        self.ws.find(id).map_or_else(|| "Gone".into(), |k| self.ws.title(k))
    }

    pub fn page_name(&self, page: &Page) -> String {
        match page {
            Page::Node(k) if self.ws.get(*k).is_none() => "Gone".into(),
            Page::Node(k) => self.named(*k),
            Page::Day(d) => dates::day_label(*d),
            Page::Month(d) => d.format("%B %Y").to_string(),
            Page::Year(y) => y.to_string(),
            Page::Tag(t) => format!("#{t}"),
            Page::Calendar => "Calendar".into(),
            Page::Library => "Library".into(),
            Page::Tags => "Tags".into(),
            Page::Fields => "Properties".into(),
            Page::Trash => "Trash".into(),
            Page::Graph => "Graph".into(),
            Page::Map => "Map".into(),
            Page::Connect(from, to) => format!("{} → {}", self.name_of(from), self.name_of(to)),
        }
    }

    pub fn choose_folder(&mut self, ctx: &egui::Context) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Choose a workspace folder").pick_folder() {
            self.open_folder(&dir, ctx);
            self.keep_settings();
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
        ui.painter().text(hint.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, self.keys_named("app.palette"), FontId::proportional(12.0), t.faint);
        // The view of the page's own list, beside the search.
        if self.page_node().is_some() {
            let at = Rect::from_min_size(hint.left_top() - vec2(66.0, 0.0), vec2(58.0, 26.0));
            let v = ui.interact(at, Id::new("page view"), Sense::click());
            v.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "View"));
            if v.hovered() {
                ui.painter().rect_filled(at, 6.0, t.hover);
            }
            ui.painter().text(at.center(), Align2::CENTER_CENTER, "View", FontId::proportional(13.0), t.muted);
            if v.clicked() {
                self.asking_at = Some(at.left_bottom());
                self.asked_now = true;
                self.run("page.view", ui.ctx());
            }
        }
        if r.clicked() {
            self.ask(Ask::Find);
            self.asked_now = true;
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
    let g = Label::new(ui.painter(), name, font, t.ink, rect.width() - 46.0);
    let y = rect.center().y - g.size().y / 2.0;
    g.paint(ui.painter(), pos2(rect.left() + 37.0, y));
    r.on_hover_cursor(CursorIcon::PointingHand)
}
