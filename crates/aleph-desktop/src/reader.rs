//! A PDF over the window: its pages, their thumbnails, words found in it, and
//! passages clipped as quotes under the row that links it (`PdfViewer.tsx`).

use crate::app::Aleph;
use crate::pdf::{Letters, Link, Reading, Said, Want};
use crate::theme::{self, Theme};
use aleph_core::Key;
use aleph_core::clippings::{Place, find_passage, passage_text};
use aleph_core::search::fold;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Key as K, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use std::collections::HashMap;

const GAP: f32 = 14.0;
const RAIL: f32 = 172.0;
const THUMB: f32 = 132.0;
const BAR: f32 = 46.0;
/// How long the clipping it opened at stands out.
const PULSE: f64 = 1.8;

pub struct Reader {
    /// The file, as a link names it.
    pub path: String,
    /// The row more clippings go under.
    host: Key,
    reading: Reading,
    pages: Vec<Vec2>,
    failed: Option<String>,
    drawn: HashMap<usize, (u32, egui::TextureHandle)>,
    thumbs: HashMap<usize, egui::TextureHandle>,
    letters: HashMap<usize, Letters>,
    /// Pixels to a point; none while a page fits the width.
    zoom: Option<f32>,
    /// Where to go next: a page, how far down it in points, and how far under the top of the window.
    to: Option<(usize, f32, f32)>,
    /// The zoom the last frame had, and what it had in its middle.
    was: (f32, Vec2),
    pub page: usize,
    rail: bool,
    typed_page: Option<String>,
    query: String,
    found: Vec<(usize, usize, usize)>,
    /// The query and the pages the found ones are of.
    found_for: (String, usize),
    /// The query it went to the first one of.
    shown_for: String,
    on: usize,
    /// The letters chosen: where it began and where it is, each a page and a letter.
    chosen: Option<[(usize, usize); 2]>,
    clipped_at: f64,
    marks: HashMap<usize, Vec<(Key, Vec<Rect>)>>,
    /// The clipping it opened at, and when it was found on its page.
    opened: Option<(Key, f64)>,
}

impl Reader {
    fn chosen_text(&self) -> String {
        let Some([a, b]) = self.span() else { return String::new() };
        let part = |p: usize| self.letters.get(&p).map(|l| l.text(if p == a.0 { a.1 } else { 0 }, if p == b.0 { b.1 } else { usize::MAX }));
        (a.0..=b.0).filter_map(part).collect::<Vec<_>>().join("\n")
    }

    /// The ends of what is chosen, the earlier first; none when nothing is.
    fn span(&self) -> Option<[(usize, usize); 2]> {
        let [a, b] = self.chosen?;
        (a != b).then(|| [a.min(b), a.max(b)])
    }

    fn find(&mut self) {
        let of = (self.query.clone(), self.letters.len());
        if of == self.found_for {
            return;
        }
        self.found_for = of;
        self.found.clear();
        let wanted: Vec<char> = fold(self.query.trim()).chars().collect();
        if wanted.is_empty() {
            return;
        }
        for p in 0..self.pages.len() {
            let Some(l) = self.letters.get(&p) else { continue };
            // A letter may fold to several, and a line's end is a space.
            let text: Vec<(usize, char)> = l.chars.iter().enumerate().flat_map(|(i, c)| fold(&if *c == '\n' { ' ' } else { *c }.to_string()).chars().map(move |f| (i, f)).collect::<Vec<_>>()).collect();
            let mut i = 0;
            while i + wanted.len() <= text.len() {
                if text[i..i + wanted.len()].iter().map(|x| x.1).eq(wanted.iter().copied()) {
                    self.found.push((p, text[i].0, text[i + wanted.len() - 1].0 + 1));
                    i += wanted.len();
                } else {
                    i += 1;
                }
            }
        }
        // Pages are read as it goes, so the first one found may come later.
        if self.shown_for != self.query && !self.found.is_empty() {
            self.shown_for = self.query.clone();
            // The first from the page in view on.
            self.on = self.found.iter().position(|f| f.0 >= self.page).unwrap_or(0);
            self.show_found();
        }
    }

    fn show_found(&mut self) {
        if let Some((p, a, b)) = self.found.get(self.on).copied()
            && let Some(r) = self.letters.get(&p).and_then(|l| l.lines(a, b).first().copied())
        {
            self.to = Some((p, r.top(), 160.0));
        }
    }

    fn step(&mut self, back: bool) {
        let n = self.found.len();
        if n > 0 {
            self.on = (self.on + if back { n - 1 } else { 1 }) % n;
            self.show_found();
        }
    }
}

fn button(ui: &mut Ui, t: &Theme, name: &str, face: &str, on: bool) -> bool {
    let g = ui.painter().layout_no_wrap(face.into(), FontId::proportional(14.0), t.ink);
    let (rect, r) = ui.allocate_exact_size(vec2((g.size().x + 14.0).max(30.0), 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 6.0, t.ink.gamma_multiply(if on { 0.10 } else { 0.06 }));
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, t.ink);
    r.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl Aleph {
    /// Opens a PDF of the folder, at a clipping of it when one is given.
    pub fn read_pdf(&mut self, host: Key, path: &str, at: Option<Key>, ctx: &egui::Context) {
        self.end_edit();
        let place = at.and_then(|k| self.ws.clip_place(k));
        let to = place.map(|p| (p.page - 1, -(p.top.unwrap_or(0.0) as f32), 160.0));
        self.reader = Some(Reader {
            path: path.into(),
            host,
            reading: Reading::open(self.ws.dir.join(path), ctx),
            pages: vec![],
            failed: None,
            drawn: HashMap::new(),
            thumbs: HashMap::new(),
            letters: HashMap::new(),
            zoom: None,
            to,
            was: (0.0, Vec2::ZERO),
            page: place.map_or(0, |p| p.page - 1),
            rail: false,
            typed_page: None,
            query: String::new(),
            found: vec![],
            found_for: Default::default(),
            shown_for: String::new(),
            on: 0,
            chosen: None,
            clipped_at: f64::MIN,
            marks: HashMap::new(),
            opened: at.map(|k| (k, 0.0)),
        });
    }

    pub(crate) fn reader(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.reader.take() else { return };
        let all = ctx.content_rect();
        for said in r.reading.said.try_iter().collect::<Vec<_>>() {
            match said {
                Said::Opened(sizes) => r.pages = sizes,
                Said::Failed(why) => r.failed = Some(why),
                Said::Drawn { page, wide, picture } => {
                    let small = wide <= (THUMB * ctx.pixels_per_point()).ceil() as u32;
                    let tex = ctx.load_texture(format!("pdf {page} {wide}"), picture, egui::TextureOptions::LINEAR);
                    if small {
                        r.thumbs.insert(page, tex);
                    } else {
                        r.drawn.insert(page, (wide, tex));
                    }
                }
                Said::Read { page, letters } => {
                    r.letters.insert(page, letters);
                    r.marks.remove(&page);
                }
            }
        }
        let find = Id::new("find in the PDF");
        let finding = ctx.memory(|m| m.has_focus(find));
        let hit = |m: Modifiers, k: K| ctx.input_mut(|i| i.consume_key(m, k));
        let mut shut = false;
        if hit(Modifiers::NONE, K::Escape) {
            if r.query.is_empty() && r.chosen.is_none() {
                shut = true;
            } else {
                r.query.clear();
                r.chosen = None;
                ctx.memory_mut(|m| m.surrender_focus(find));
            }
        }
        if hit(Modifiers::COMMAND, K::F) {
            ctx.memory_mut(|m| m.request_focus(find));
        }
        if finding && (hit(Modifiers::SHIFT, K::Enter) || hit(Modifiers::NONE, K::Enter)) {
            r.step(ctx.input(|i| i.modifiers.shift));
        }
        let mut times = 1.0;
        if hit(Modifiers::COMMAND, K::Equals) || hit(Modifiers::COMMAND, K::Plus) {
            times = 1.2;
        }
        if hit(Modifiers::COMMAND, K::Minus) {
            times = 1.0 / 1.2;
        }
        if hit(Modifiers::COMMAND, K::Num0) {
            r.zoom = None;
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) && !finding && r.span().is_some() {
            ctx.copy_text(passage_text(&r.chosen_text()));
        }
        let t = self.theme.clone();
        let pane = Rect::from_center_size(all.center(), vec2((all.width() - 32.0).min(1180.0), all.height() - 32.0));
        egui::Area::new(Id::new("reader")).order(egui::Order::Foreground).fixed_pos(all.min).show(ctx, |ui| {
            let back = ui.allocate_rect(all, Sense::click());
            ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(110));
            if back.clicked() && back.interact_pointer_pos().is_some_and(|p| !pane.contains(p)) {
                shut = true;
            }
            ui.painter().rect(pane, 10.0, t.sunken, Stroke::new(1.0, t.rule), StrokeKind::Outside);
            let bar = Rect::from_min_size(pane.min, vec2(pane.width(), BAR));
            ui.painter().rect_filled(bar, egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, t.surface);
            ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, t.rule));
            let mut top = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            shut |= self.reader_bar(&mut top, &t, &mut r, find, &mut times);
            let mut room = Rect::from_min_max(pos2(pane.left(), bar.bottom() + 1.0), pane.max);
            if let Some(why) = &r.failed {
                ui.painter().text(room.center(), Align2::CENTER_CENTER, why, FontId::proportional(15.0), t.muted);
                return;
            }
            let mut want = Want { pages: vec![], all: !r.query.trim().is_empty() };
            if r.rail && !r.pages.is_empty() {
                let rail = Rect::from_min_size(room.min, vec2(RAIL, room.height()));
                room.min.x = rail.right();
                ui.painter().vline(rail.right(), rail.y_range(), Stroke::new(1.0, t.rule));
                let mut side = ui.new_child(egui::UiBuilder::new().max_rect(rail));
                thumbs(&mut side, &t, &mut r, &mut want);
            }
            let mut main = ui.new_child(egui::UiBuilder::new().max_rect(room));
            self.reader_pages(&mut main, &t, &mut r, times, &mut want);
            r.reading.want(want);
        });
        r.find();
        if !shut && self.reader.is_none() {
            self.reader = Some(r);
        }
    }

    /// The bar over the pages; true to close.
    fn reader_bar(&mut self, ui: &mut Ui, t: &Theme, r: &mut Reader, find: Id, times: &mut f32) -> bool {
        ui.spacing_mut().item_spacing.x = 4.0;
        if button(ui, t, "Thumbnails", "☰", r.rail) {
            r.rail = !r.rail;
        }
        let name = r.path.rsplit('/').next().unwrap_or(&r.path).to_string();
        let room = (ui.available_width() - 560.0).max(60.0);
        let mut job = egui::text::LayoutJob::simple_singleline(name, theme::semibold(14.0), t.ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let g = ui.painter().layout_job(job);
        let (rect, _) = ui.allocate_exact_size(vec2(room, 30.0), Sense::hover());
        ui.painter().galley(pos2(rect.left() + 6.0, rect.center().y - g.size().y / 2.0), g, t.ink);
        let mut close = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = button(ui, t, "Close the PDF", "×", false);
            if button(ui, t, "Open in another program", "↗", false) {
                let _ = crate::outside::open(self.ws.dir.join(&r.path));
            }
            if button(ui, t, "Larger", "+", false) {
                *times = 1.2;
            }
            if button(ui, t, "Fit the width", &format!("{:.0} %", r.was.0 * 100.0), r.zoom.is_none()) {
                r.zoom = None;
            }
            if button(ui, t, "Smaller", "\u{2212}", false) {
                *times = 1.0 / 1.2;
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(format!("of {}", r.pages.len())).size(13.0).color(t.muted));
            let mut text = r.typed_page.clone().unwrap_or_else(|| (r.page + 1).to_string());
            let e = ui.add(egui::TextEdit::singleline(&mut text).desired_width(34.0).horizontal_align(egui::Align::RIGHT));
            e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Page"));
            if e.has_focus() || e.changed() {
                r.typed_page = Some(text.clone());
            }
            if e.lost_focus() {
                r.typed_page = None;
                if let Some(p) = text.trim().parse::<usize>().ok().filter(|_| ui.input(|i| i.key_pressed(K::Enter))) {
                    r.to = Some((p.clamp(1, r.pages.len().max(1)) - 1, 0.0, GAP));
                }
            }
            ui.add_space(8.0);
            if !r.query.trim().is_empty() {
                if button(ui, t, "Next", "▼", false) {
                    r.step(false);
                }
                if button(ui, t, "Previous", "▲", false) {
                    r.step(true);
                }
                let reading = r.letters.len() < r.pages.len();
                let said = match r.found.len() {
                    0 if reading => "…".into(),
                    0 => "Not found".into(),
                    n => format!("{} of {n}", r.on + 1),
                };
                ui.label(egui::RichText::new(said).size(13.0).color(t.muted));
            }
            let e = ui.add(egui::TextEdit::singleline(&mut r.query).id(find).hint_text("Find").desired_width(130.0));
            e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Find in the PDF"));
        });
        close
    }

    fn reader_pages(&mut self, ui: &mut Ui, t: &Theme, r: &mut Reader, times: f32, want: &mut Want) {
        if r.pages.is_empty() {
            return;
        }
        let ppp = ui.ctx().pixels_per_point();
        let room = ui.available_size();
        let widest = r.pages.iter().map(|p| p.x).fold(1.0, f32::max);
        // A small page isn't blown up past reading.
        let fit = ((room.x - GAP * 2.0 - 10.0) / widest).min(2.0);
        let pinch = ui.input(|i| i.zoom_delta());
        let times = times * if ui.rect_contains_pointer(ui.max_rect()) { pinch } else { 1.0 };
        if times != 1.0 {
            r.zoom = Some((r.zoom.unwrap_or(fit) * times).clamp(0.2, 8.0));
        }
        let zoom = r.zoom.unwrap_or(fit).max(0.05);
        let tops: Vec<f32> = r.pages.iter().scan(GAP, |y, p| { let at = *y; *y += p.y * zoom + GAP; Some(at) }).collect();
        let size = vec2((widest * zoom + GAP * 2.0).max(room.x - 10.0), tops.last().map_or(0.0, |y| y + r.pages[r.pages.len() - 1].y * zoom + GAP));
        let mut area = egui::ScrollArea::both().id_salt("the PDF's pages").auto_shrink([false, false]);
        if let Some((p, down, under)) = r.to.take() {
            let p = p.min(r.pages.len() - 1);
            // Less than nothing is a part of the page's height.
            let down = if down < 0.0 { -down * r.pages[p].y } else { down };
            area = area.vertical_scroll_offset((tops[p] + down * zoom - under).max(0.0));
            if size.x > room.x {
                area = area.horizontal_scroll_offset((size.x - room.x) / 2.0);
            }
        } else if r.was.0 != zoom && r.was.0 > 0.0 {
            // What was in the middle stays there.
            let k = zoom / r.was.0;
            let to = r.was.1 * k - room / 2.0;
            area = area.scroll_offset(to.max(Vec2::ZERO));
        }
        let out = area.show_viewport(ui, |ui, view| {
            let (whole, touch) = ui.allocate_exact_size(size, Sense::click_and_drag());
            let place = |p: usize| Rect::from_min_size(pos2(whole.center().x - r.pages[p].x * zoom / 2.0, whole.top() + tops[p]), r.pages[p] * zoom);
            let seen: Vec<usize> = (0..r.pages.len()).filter(|p| tops[*p] < view.bottom() && tops[*p] + r.pages[*p].y * zoom > view.top()).collect();
            let middle = view.center().y;
            r.page = seen.iter().copied().min_by(|a, b| { let far = |p: usize| (tops[p] - middle).max(middle - tops[p] - r.pages[p].y * zoom).max(0.0); far(*a).total_cmp(&far(*b)) }).unwrap_or(r.page);
            // The pages in view, then those a scroll brings next.
            let near = seen.first().and_then(|p| p.checked_sub(1)).into_iter().chain(seen.last().map(|p| p + 1).filter(|p| *p < r.pages.len()));
            let first: Vec<usize> = seen.iter().copied().chain(near).collect();
            // While the zoom moves the pages are the old pictures, stretched.
            let still = r.was.0 == zoom;
            for p in &first {
                let wide = if still { (r.pages[*p].x * zoom * ppp).round() as u32 } else { r.drawn.get(p).map_or(0, |d| d.0) };
                if wide > 0 {
                    want.pages.push((*p, wide.max((THUMB * ppp).ceil() as u32 + 1)));
                }
            }
            if !still {
                ui.ctx().request_repaint();
            }
            r.drawn.retain(|p, _| first.contains(p));
            let letter_at = |r: &Reader, at: Pos2| {
                let p = first.iter().copied().min_by(|a, b| place(*a).distance_to_pos(at).total_cmp(&place(*b).distance_to_pos(at)))?;
                let l = r.letters.get(&p)?;
                Some((p, l.at(((at - place(p).min) / zoom).to_pos2())?))
            };
            if touch.drag_started_by(egui::PointerButton::Primary) {
                r.chosen = ui.input(|i| i.pointer.press_origin()).and_then(|at| letter_at(r, at)).map(|c| [c, c]);
            } else if touch.dragged_by(egui::PointerButton::Primary) {
                if let Some(at) = touch.interact_pointer_pos()
                    && let Some(c) = letter_at(r, at)
                    && let Some(s) = &mut r.chosen
                {
                    s[1] = c;
                }
                // Past an edge the pages come along.
                let edge = ui.clip_rect();
                if let Some(at) = touch.interact_pointer_pos() {
                    let by = (edge.top() - at.y).max(0.0) - (at.y - edge.bottom()).max(0.0);
                    if by != 0.0 {
                        ui.scroll_with_delta(vec2(0.0, by.clamp(-30.0, 30.0)));
                        ui.ctx().request_repaint();
                    }
                }
            } else if touch.double_clicked() {
                if let Some((p, i)) = touch.interact_pointer_pos().and_then(|at| letter_at(r, at))
                    && let Some(l) = r.letters.get(&p)
                {
                    let word = |c: &char| c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}');
                    let a = l.chars[..i].iter().rposition(|c| !word(c)).map_or(0, |n| n + 1);
                    let b = l.chars[i..].iter().position(|c| !word(c)).map_or(l.chars.len(), |n| n + i);
                    r.chosen = Some([(p, a), (p, b)]);
                }
            } else if touch.clicked() {
                r.chosen = None;
            }
            let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| ui.clip_rect().contains(*p));
            let mut last_box = None;
            let mut first_box = None;
            for p in seen {
                let rect = place(p);
                ui.painter().rect_filled(rect, 1.0, Color32::WHITE);
                if let Some(tex) = r.drawn.get(&p).map(|d| &d.1).or(r.thumbs.get(&p)) {
                    egui::Image::new(tex).paint_at(ui, rect);
                }
                ui.painter().rect_stroke(rect, 1.0, Stroke::new(1.0, t.rule), StrokeKind::Outside);
                let Some(l) = r.letters.get(&p) else { continue };
                let on_page = |b: &Rect| Rect::from_min_max(rect.min + b.min.to_vec2() * zoom, rect.min + b.max.to_vec2() * zoom);
                let wash = |b: &Rect, c: Color32| {
                    ui.painter().rect_filled(on_page(b), 1.5, c);
                };
                let marks = r.marks.entry(p).or_insert_with(|| {
                    let of = self.ws.clippings(&r.path, Some(r.host)).into_iter().filter(|c| c.2.page == p + 1);
                    of.filter_map(|(k, said, _)| find_passage(&l.chars, &said).map(|(a, b)| (k, l.lines(a, b)))).collect()
                });
                for (k, boxes) in marks.iter() {
                    let mut c = Color32::from_rgba_unmultiplied(250, 204, 21, 80);
                    if let Some((o, since)) = &mut r.opened
                        && o == k
                    {
                        if *since == 0.0 {
                            *since = self.now;
                        }
                        let left = 1.0 - (self.now - *since) / PULSE;
                        if left > 0.0 {
                            c = Color32::from_rgba_unmultiplied(250, 160, 21, (80.0 + 110.0 * left * (0.6 + 0.4 * (left * 18.0).cos())) as u8);
                            ui.ctx().request_repaint();
                        }
                    }
                    boxes.iter().for_each(|b| wash(b, c));
                }
                for (n, (_, a, b)) in r.found.iter().enumerate().filter(|(_, f)| f.0 == p) {
                    let c = if n == r.on { Color32::from_rgba_unmultiplied(255, 120, 0, 120) } else { Color32::from_rgba_unmultiplied(255, 200, 0, 90) };
                    l.lines(*a, *b).iter().for_each(|b| wash(b, c));
                }
                if let Some([a, b]) = r.span().filter(|s| s[0].0 <= p && p <= s[1].0) {
                    let boxes = l.lines(if p == a.0 { a.1 } else { 0 }, if p == b.0 { b.1 } else { usize::MAX });
                    boxes.iter().for_each(|b| wash(b, Color32::from_rgba_unmultiplied(60, 110, 240, 70)));
                    if p == a.0 {
                        first_box = boxes.first().map(|b| (on_page(b), b.top() / r.pages[p].y));
                    }
                    last_box = boxes.last().map(on_page).or(last_box);
                }
                if let Some(at) = pointer.filter(|at| rect.contains(*at)) {
                    let on = ((at - rect.min) / zoom).to_pos2();
                    let link = l.links.iter().find(|x| x.0.contains(on));
                    ui.ctx().set_cursor_icon(if link.is_some() { CursorIcon::PointingHand } else if l.boxes.iter().any(|b| b.contains(on)) { CursorIcon::Text } else { CursorIcon::Default });
                    if let Some((_, to)) = link.filter(|_| touch.clicked()) {
                        match to {
                            Link::Web(u) => ui.ctx().open_url(egui::OpenUrl::new_tab(u)),
                            Link::Page(p, down) => r.to = Some((*p, *down, 40.0)),
                        }
                    }
                }
            }
            (first_box, last_box, touch.dragged())
        });
        let content = out.state.offset + room / 2.0;
        r.was = (zoom, content);
        let (first_box, last_box, dragging) = out.inner;
        let done = self.now - r.clipped_at < 1.2;
        if let Some(end) = last_box.filter(|_| !dragging) {
            let edge = out.inner_rect;
            let (wide, tall) = (vec2(82.0, 30.0), 38.0);
            // Under where the pointer let go, or over it at the window's foot.
            let y = if end.bottom() + tall < edge.bottom() { end.bottom() + 8.0 } else { end.top() - tall };
            let at = pos2((end.right() - wide.x).clamp(edge.left() + 8.0, edge.right() - wide.x - 8.0), y.clamp(edge.top() + 4.0, edge.bottom() - tall));
            let b = Rect::from_min_size(at, wide);
            let press = ui.interact(b, Id::new("clip the passage"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Clip as a quote under the row");
            press.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Clip"));
            ui.painter().rect(b, 7.0, if press.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            ui.painter().text(b.center(), Align2::CENTER_CENTER, if done { "Clipped" } else { "Clip" }, FontId::proportional(14.0), t.ink);
            if press.clicked() && !done {
                let page = r.span().map_or(1, |s| s[0].0 + 1);
                let place = Place { page, top: Some(first_box.map_or(0.0, |f| f64::from(f.1))), left: None };
                self.ws.end_typing();
                if self.ws.clip_passage(r.host, &passage_text(&r.chosen_text()), place, &r.path).is_some() {
                    self.done(None);
                    self.refresh();
                    r.clipped_at = self.now;
                    r.marks.clear();
                }
            }
            if done {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
    }
}

fn thumbs(ui: &mut Ui, t: &Theme, r: &mut Reader, want: &mut Want) {
    let ppp = ui.ctx().pixels_per_point();
    let tall: Vec<f32> = r.pages.iter().map(|p| THUMB * p.y / p.x + 26.0).collect();
    let all: f32 = tall.iter().sum();
    egui::ScrollArea::vertical().id_salt("the PDF's thumbnails").auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), all + 10.0), Sense::hover());
        let mut y = 10.0;
        for (p, h) in tall.iter().enumerate() {
            let at = y;
            y += h;
            if at > view.bottom() || y < view.top() {
                continue;
            }
            let rect = Rect::from_min_size(pos2(whole.center().x - THUMB / 2.0, whole.top() + at), vec2(THUMB, h - 26.0));
            let on = p == r.page;
            ui.painter().rect_filled(rect, 1.0, Color32::WHITE);
            match r.thumbs.get(&p) {
                Some(tex) => egui::Image::new(tex).paint_at(ui, rect),
                None => want.pages.push((p, (THUMB * ppp).ceil() as u32)),
            }
            ui.painter().rect_stroke(rect, 1.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.rule }), StrokeKind::Outside);
            ui.painter().text(pos2(rect.center().x, rect.bottom() + 11.0), Align2::CENTER_CENTER, (p + 1).to_string(), FontId::proportional(12.0), if on { t.ink } else { t.muted });
            let touch = ui.interact(rect, Id::new(("pdf thumb", p)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            touch.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Page {}", p + 1)));
            if touch.clicked() {
                r.to = Some((p, 0.0, GAP));
            }
        }
    });
}
