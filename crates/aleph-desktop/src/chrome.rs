//! What stands around the page: the sidebar, the bar over the page, the
//! search box and the notices.

use crate::app::{Aleph, Page};
use crate::emoji::Label;
use crate::theme::{self, Theme};
use crate::{icons, shell, welcome};
use aleph_core::dates;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

pub fn card(t: &Theme) -> egui::Frame {
    egui::Frame::new().fill(t.surface).stroke(Stroke::new(1.0, t.rule)).corner_radius(12.0).inner_margin(6.0).shadow(egui::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if t.dark { 120 } else { 36 }),
    })
}

/// One line of a list to choose from.
pub fn choice(ui: &mut Ui, t: &Theme, name: &str, hint: &str, picked: bool) -> Response {
    line(ui, t, name, hint, picked, 32.0)
}

pub fn line(ui: &mut Ui, t: &Theme, name: &str, hint: &str, picked: bool, tall: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, name));
    if picked || r.hovered() {
        ui.painter().rect_filled(rect, 8.0, t.ink.gamma_multiply(if picked { 0.08 } else { 0.05 }));
    }
    let hint = ui.painter().layout_no_wrap(hint.chars().take(24).collect(), FontId::proportional(12.0), t.muted);
    let room = rect.width() - hint.size().x - 28.0;
    let g = Label::new(ui.painter(), name, FontId::proportional(theme::BODY), t.ink, room);
    let y = rect.center().y - g.size().y / 2.0;
    g.paint(ui.painter(), pos2(rect.left() + 10.0, y));
    ui.painter().galley(pos2(rect.right() - hint.size().x - if tall > 36.0 { 17.0 } else { 10.0 }, rect.center().y - hint.size().y / 2.0), hint, t.faint);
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
        let mut inside = shell::begin(ui, &t, false);
        self.panes(&mut inside, &ctx, &t);
        shell::end(ui, &t);
        self.over(ui, &ctx, &t);
    }

    fn panes(&mut self, ui: &mut Ui, ctx: &egui::Context, t: &Theme) {
        let side = egui::Frame::new().fill(t.side).inner_margin(egui::Margin { left: 8, right: 8, top: 10, bottom: 10 });
        let writing = self.writing && !matches!(self.page, Page::Graph | Page::Map) && self.past.is_none();
        let left = !self.sidebar_shut && !writing;
        let right = self.has_side() && !writing;
        if left {
            egui::Panel::left("sidebar").exact_size(220.0).resizable(false).frame(side.corner_radius(shell::corners(ctx, true, false))).show_separator_line(true).show(ui, |ui| self.in_pane(false, ui, |s, ui| s.sidebar(ui)));
        }
        // Drawn before the page, so the page takes what is left.
        if right {
            egui::Panel::right("side").default_size(420.0).size_range(320.0..=760.0).frame(egui::Frame::new().fill(t.surface).corner_radius(shell::corners(ctx, false, true))).show(ui, |ui| self.in_pane(true, ui, |s, ui| s.side_pane(ui)));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface).corner_radius(shell::corners(ctx, !left, !right))).show(ui, |ui| {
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
    }

    /// What stands over the page: lists, boxes, notices.
    fn over(&mut self, ui: &mut Ui, ctx: &egui::Context, t: &Theme) {
        // Let go only now: either pane may be where the row was dropped.
        if ui.input(|i| i.pointer.any_released() || i.key_pressed(egui::Key::Escape)) {
            self.drag = None;
        }
        self.offer_list(ui);
        self.word_list(ui);
        self.settings_pane(ctx);
        self.date_box(ctx);
        self.ask_box(ctx);
        self.viewer(ctx);
        self.reader(ctx);
        self.capture_window(ctx);
        if let Some((text, until)) = &self.notice {
            let now = ctx.input(|i| i.time);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.1)));
            egui::Area::new(Id::new("notice")).anchor(Align2::CENTER_BOTTOM, vec2(110.0, -24.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                card(t).inner_margin(12.0).show(ui, |ui| {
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
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Workspace {name}")));
        if r.hovered() || self.folders_open {
            ui.painter().rect_filled(rect, 9.0, t.hover);
        }
        let g = Label::new(ui.painter(), &name, theme::medium(15.0), t.ink, rect.width() - 40.0);
        let y = rect.center().y - g.size().y / 2.0;
        g.paint(ui.painter(), pos2(rect.left() + 10.0, y));
        icons::paint(ui.painter(), icons::CHEVRON_UP_DOWN_16, rect.right_center() - vec2(18.0, -0.5), 16.0, t.faint);
        let pressed = r.clicked();
        if pressed {
            self.folders_open = !self.folders_open;
        }
        self.folders_menu(ui.ctx(), rect.left_bottom() + vec2(0.0, 4.0), pressed);
        r.on_hover_cursor(CursorIcon::PointingHand);
        ui.add_space(8.0);
        let home = Page::Node(self.ws.home());
        let on_day = matches!(self.page, Page::Day(_) | Page::Month(_) | Page::Year(_));
        let on_tag = matches!(self.page, Page::Tag(_));
        let on = |a: &Self, page: &Page| a.page == *page || (on_day && *page == Page::Calendar) || (on_tag && *page == Page::Tags);
        for (i, name, page) in [
            ([icons::CALENDAR_LTR_16, icons::CALENDAR_LTR_16_FILLED], "Calendar", Page::Calendar),
            ([icons::NOTEBOOK_16, icons::NOTEBOOK_16_FILLED], "Notebook", home),
            ([icons::MOLECULE_16, icons::MOLECULE_16_FILLED], "Graph", Page::Graph),
            ([icons::MAP_16, icons::MAP_16_FILLED], "Map", Page::Map),
        ] {
            if self.is_off(match page {
                Page::Graph => "go.graph",
                Page::Map => "go.map",
                _ => "",
            }) {
                continue;
            }
            if entry(ui, &t, i, name, on(self, &page)).clicked() {
                // The Calendar opens on today, as Aleph's does.
                self.go(if page == Page::Calendar && !on_day { Page::Day(dates::today()) } else { page });
            }
        }
        let folded = [
            ([icons::LIBRARY_16, icons::LIBRARY_16_FILLED], "Library", Page::Library),
            ([icons::TAG_16, icons::TAG_16_FILLED], "Tags", Page::Tags),
            ([icons::TEXT_FIELD_16, icons::TEXT_FIELD_16_FILLED], "Properties", Page::Fields),
            ([icons::DELETE_16, icons::DELETE_16_FILLED], "Trash", Page::Trash),
        ];
        // Coming to one of these opens them, so that its line shows where you are.
        let among = folded.iter().any(|f| on(self, &f.2));
        if among && !self.was_among {
            self.more = true;
        }
        self.was_among = among;
        // The lists scroll over what stands at the sidebar's foot.
        let foot = 34.0 + if self.more { 33.0 * folded.len() as f32 + 9.0 } else { 0.0 };
        let room = (ui.available_height() - foot).max(0.0);
        egui::ScrollArea::vertical().id_salt("sidebar lists").max_height(room).auto_shrink([false, true]).show(ui, |ui| self.sidebar_lists(ui));
        let left = ui.max_rect();
        let foot = Rect::from_min_max(pos2(left.left(), left.bottom() - foot), left.right_bottom());
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
            if self.more {
                ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, t.rule));
                ui.add_space(8.0);
                for (i, name, page) in folded {
                    if entry(ui, &t, i, name, on(self, &page)).clicked() {
                        self.go(page);
                    }
                }
            }
            let y = foot.bottom() - 16.0;
            let what = if self.more { "Fold Library, Tags, Properties and Trash" } else { "Library, Tags, Properties and Trash" };
            if tool(ui, &t, pos2(foot.left() + 16.0, y), if self.more { icons::CHEVRON_DOWN_16 } else { icons::CHEVRON_UP_16 }, 16.0, what, true) {
                self.more = !self.more;
                self.keep_settings();
            }
            if tool(ui, &t, pos2(foot.right() - 17.0, y), icons::SETTINGS_20, 20.0, "Settings", true) {
                self.run("app.settings", ui.ctx());
            }
        });
    }

    /// The workspaces opened before, and the ways to another.
    fn folders_menu(&mut self, ctx: &egui::Context, at: egui::Pos2, just: bool) {
        if !self.folders_open {
            return;
        }
        let t = self.theme.clone();
        let mut act = None;
        let shown = egui::Area::new(Id::new("workspaces")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            card(&t).show(ui, |ui| {
                ui.set_width(280.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                let (rect, _) = ui.allocate_exact_size(vec2(280.0, 22.0), Sense::hover());
                ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Workspaces", theme::semibold(12.0), t.faint);
                for dir in self.folders.iter().filter(|d| d.join("home.org").exists()) {
                    let here = *dir == self.ws.dir;
                    let r = choice(ui, &t, &welcome::name(dir), if here { "Open now" } else { "" }, here).on_hover_text(welcome::short(dir));
                    if r.clicked() && !here {
                        act = Some(Some(dir.clone()));
                    }
                }
                ui.add_space(3.0);
                if choice(ui, &t, "New workspace…", "", false).clicked() {
                    act = Some(welcome::new_place());
                }
                if choice(ui, &t, "Open…", "", false).clicked() {
                    act = Some(welcome::old_place());
                }
            });
        });
        let away = !just && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p) && !Rect::from_min_size(at - vec2(0.0, 36.0), vec2(204.0, 32.0)).contains(p)));
        if act.is_some() || away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.folders_open = false;
        }
        if let Some(Some(dir)) = act {
            self.open_folder(&dir, ctx);
            self.keep_settings();
        }
    }

    /// The pages open side by side, shown when there are two or more.
    fn tab_strip(&mut self, ui: &mut Ui) {
        if self.tabs.len() < 2 {
            return;
        }
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let round = shell::corners(ui.ctx(), self.sidebar_shut, !self.has_side());
        ui.painter().rect_filled(rect, egui::CornerRadius { sw: 0, se: 0, ..round }, t.sunken);
        let rect = if self.has_side() { rect } else { rect.with_max_x(rect.right() - shell::buttons_width(ui.ctx())) };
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
        if let Some(dir) = welcome::old_place() {
            self.open_folder(&dir, ctx);
            self.keep_settings();
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), shell::BAND), Sense::hover());
        let at = |i: usize| rect.left_center() + vec2(32.0 + i as f32 * 34.0, 0.0);
        let (icon, what) = if self.sidebar_shut { (icons::PANEL_LEFT_EXPAND_20, "Show sidebar") } else { (icons::PANEL_LEFT_CONTRACT_20, "Hide sidebar") };
        if tool(ui, &t, at(0), icon, 20.0, what, true) {
            self.run("app.sidebar", ui.ctx());
        }
        for (i, forward) in [false, true].into_iter().enumerate() {
            let (icon, name) = if forward { (icons::ARROW_RIGHT_20, "Forward") } else { (icons::ARROW_LEFT_20, "Back") };
            if tool(ui, &t, at(i + 1), icon, 20.0, name, self.can_step(forward)) {
                self.step(forward);
            }
        }
    }
}

/// A button that is its icon, 32 points across.
pub fn tool(ui: &Ui, t: &Theme, c: egui::Pos2, icon: char, size: f32, name: &str, can: bool) -> bool {
    let r = ui.interact(Rect::from_center_size(c, Vec2::splat(32.0)), Id::new(("tool", name)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
    if can && r.hovered() {
        ui.painter().rect_filled(r.rect, 7.0, t.hover);
    }
    icons::paint(ui.painter(), icon, c, size, if !can { t.rule_strong } else if r.hovered() { t.ink } else { t.muted });
    can && r.on_hover_text(name).clicked()
}

fn entry(ui: &mut Ui, t: &Theme, icon: [char; 2], name: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name));
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 9.0, t.ink.gamma_multiply(if on { 0.10 } else { 0.05 }));
    }
    icons::paint(ui.painter(), icon[usize::from(on)], rect.left_center() + vec2(18.5, 0.0), 17.0, t.accent);
    let g = Label::new(ui.painter(), name, if on { theme::semibold(15.0) } else { theme::medium(15.0) }, t.ink, rect.width() - 46.0);
    let y = rect.center().y - g.size().y / 2.0;
    g.paint(ui.painter(), pos2(rect.left() + 37.0, y));
    r.on_hover_cursor(CursorIcon::PointingHand)
}
