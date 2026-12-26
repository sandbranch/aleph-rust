//! The side pane: a second page beside the first. The pane with the focus is
//! the live one, whose page, way back and rows are `Aleph`'s own fields; the
//! other's wait in `other` and trade places with them while it is drawn.

use crate::app::{Aleph, Page, Row};
use aleph_core::Key;
use eframe::egui::{self, FontId, Id, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType, vec2};

#[derive(Clone)]
pub struct Pane {
    pub page: Page,
    pub back: Vec<Page>,
    pub forward: Vec<Page>,
    pub rows: Vec<Row>,
}

impl Aleph {
    /// Whether the side pane is open.
    pub fn has_side(&self) -> bool {
        self.other.is_some()
    }

    fn trade(&mut self) {
        let Some(o) = &mut self.other else { return };
        std::mem::swap(&mut self.page, &mut o.page);
        std::mem::swap(&mut self.back, &mut o.back);
        std::mem::swap(&mut self.forward, &mut o.forward);
        std::mem::swap(&mut self.rows, &mut o.rows);
        self.at_side = !self.at_side;
    }

    /// Gives a pane the focus.
    pub fn focus_pane(&mut self, side: bool) {
        if self.at_side != side && self.has_side() {
            self.end_edit();
            self.selected.clear();
            self.menu = None;
            self.trade();
        }
    }

    /// Draws with a pane's page as the live one. A press in it gives it the focus.
    pub fn in_pane(&mut self, side: bool, ui: &mut Ui, draw: impl FnOnce(&mut Self, &mut Ui)) {
        let here = ui.max_rect();
        let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten().is_some_and(|p| here.contains(p)));
        if pressed && self.asking.is_none() {
            self.focus_pane(side);
        }
        if self.at_side == side || !self.has_side() {
            return draw(self, ui);
        }
        let live = (self.edit.take(), std::mem::take(&mut self.scroll_top), self.scroll_to.take(), self.caret_at);
        self.trade();
        draw(self, ui);
        // What began an edit there has the focus now.
        if self.edit.is_none() {
            self.trade();
            (self.edit, self.scroll_top, self.scroll_to, self.caret_at) = live;
        }
    }

    pub fn open_to_side(&mut self, page: Page) {
        self.let_go(&page);
        if self.has_side() {
            self.focus_pane(true);
            return self.go(page);
        }
        self.end_edit();
        self.selected.clear();
        self.menu = None;
        self.other = Some(Pane { page, back: vec![], forward: vec![], rows: vec![] });
        self.trade();
        self.scroll_top = true;
        self.rows = self.rows_of_page();
    }

    pub fn open_in_main(&mut self, page: Page) {
        self.focus_pane(false);
        self.go(page);
    }

    pub fn close_side(&mut self) {
        self.focus_pane(false);
        self.other = None;
    }

    /// The page the other pane shows went away with its node.
    pub fn leave_gone_beside(&mut self) {
        let gone = |a: &Self, p: &Page| matches!(p, Page::Node(k) if a.ws.get(*k).is_none() || a.ws.is_trashed(*k));
        if self.other.as_ref().is_some_and(|o| gone(self, &o.page)) {
            if self.at_side {
                if let Some(o) = &mut self.other {
                    o.page = Page::Node(self.ws.home());
                }
            } else {
                self.other = None;
            }
        }
    }

    /// The other pane's page by its node's id, to find it in the folder read again.
    pub fn other_id(&self) -> Option<String> {
        match self.other.as_ref()?.page {
            Page::Node(k) => self.ws.id(k).map(str::to_string),
            _ => None,
        }
    }

    pub fn find_other(&mut self, id: Option<String>) {
        let found: Option<Key> = id.and_then(|i| self.ws.find(&i));
        let home = self.ws.home();
        if let Some(o) = &mut self.other {
            o.rows.clear();
            o.back.retain(|p| !matches!(p, Page::Node(_)));
            o.forward.retain(|p| !matches!(p, Page::Node(_)));
            if matches!(o.page, Page::Node(_)) {
                o.page = Page::Node(found.unwrap_or(home));
            }
        }
    }

    pub fn side_pane(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), crate::shell::BAND), Sense::hover());
        let rect = rect.with_max_x(rect.right() - crate::shell::buttons_width(ui.ctx()));
        let mut act = None;
        let button = |ui: &Ui, x: f32, name: &str, can: bool| {
            let r = ui.interact(Rect::from_center_size(rect.left_center() + vec2(x, 0.0), Vec2::splat(28.0)), Id::new(("side", name)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
            if can && r.hovered() {
                ui.painter().rect_filled(r.rect, 6.0, t.hover);
            }
            (r.rect.center(), Stroke::new(1.4, if can { t.muted } else { t.rule }), can && r.on_hover_text(name).clicked())
        };
        for (i, forward) in [false, true].into_iter().enumerate() {
            let (c, s, hit) = button(ui, 22.0 + i as f32 * 30.0, if forward { "Forward in the side pane" } else { "Back in the side pane" }, self.can_step(forward));
            let d = if forward { 1.0 } else { -1.0 };
            for (a, b) in [((-6.0, 0.0), (6.0, 0.0)), ((6.0, 0.0), (1.0, -4.5)), ((6.0, 0.0), (1.0, 4.5))] {
                ui.painter().line_segment([c + vec2(a.0 * d, a.1), c + vec2(b.0 * d, b.1)], s);
            }
            if hit {
                act = Some(if forward { "forward" } else { "back" });
            }
        }
        // An arrow out to the left, for the main view, and a cross.
        let (c, s, hit) = button(ui, rect.width() - 52.0, "Open in main view", true);
        ui.painter().rect_stroke(Rect::from_center_size(c, vec2(14.0, 11.0)), 2.0, s, egui::StrokeKind::Middle);
        ui.painter().line_segment([c + vec2(2.5, -5.5), c + vec2(2.5, 5.5)], s);
        if hit {
            act = Some("main");
        }
        let (c, s, hit) = button(ui, rect.width() - 22.0, "Close the side pane", true);
        ui.painter().line_segment([c - Vec2::splat(4.0), c + Vec2::splat(4.0)], s);
        ui.painter().line_segment([c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)], s);
        if hit {
            act = Some("close");
        }
        let mut job = egui::text::LayoutJob::simple_singleline(self.page_name(&self.page), FontId::proportional(13.0), t.muted);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 180.0);
        let title = ui.painter().layout_job(job);
        let size = title.size();
        ui.painter().galley(rect.center() - size / 2.0, title, t.muted);
        self.outline(ui);
        match act {
            Some("forward") => self.step(true),
            Some("back") => self.step(false),
            Some("main") => {
                let page = self.page.clone();
                self.close_side();
                self.go(page);
            }
            Some(_) => self.close_side(),
            None => {}
        }
    }
}
