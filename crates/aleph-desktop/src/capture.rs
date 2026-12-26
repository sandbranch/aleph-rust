//! Quick capture: a key held everywhere opens a small window over whatever is
//! in front, with one row in it. Enter lands the row at the end of today; Esc
//! or a click elsewhere puts the window away and keeps what was typed
//! (`packages/desktop/electron/main/capture-window.ts`, `useQuickCapture.ts`).

use crate::app::{Aleph, Edit, Page, Part, Row};
use crate::ask::Asking;
use aleph_core::capture::Draft;
use aleph_core::{Key, dates};
use eframe::egui::{self, Align2, Event, FontId, Id, Key as K, Pos2, Rect, Sense, Stroke, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WidgetInfo, WidgetType, pos2, vec2};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the row's menu and `/` offer on a draft: what the row holds, and Delete.
pub const OFFERS: [&str; 7] = ["row.add-tag", "row.note", "row.checkbox", "row.link-label", "row.link-address", "row.attach-file", "row.delete"];
const WIDE: f32 = 620.0;
/// With a list open under the row, and without.
const TALL: f32 = 440.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// At the end of today.
    Land,
    /// Kept for the next time.
    Away,
    Discard,
}

pub struct Capture {
    holder: Key,
    row: Key,
    /// What is live in this window: it trades places with the main window's while it is drawn.
    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    rows: Vec<Row>,
    edit: Option<Edit>,
    asking: Option<Asking>,
    menu: Option<Row>,
    caret_at: Option<Pos2>,
    asked_at: Option<Pos2>,
    /// It has had the keys, so losing them puts it away.
    had_keys: bool,
    fresh: bool,
    /// What the row said when it was last kept.
    kept: Draft,
    height: f32,
    listing: bool,
    end: Option<End>,
}

impl Aleph {
    fn folder_name(&self) -> String {
        self.ws.dir.display().to_string()
    }

    pub fn open_capture(&mut self) {
        if self.capture.is_some() {
            return;
        }
        self.focus_pane(false);
        self.end_edit();
        self.selected.clear();
        (self.asking, self.asking_at, self.menu, self.picking, self.viewing, self.pane, self.drag) = (None, None, None, None, None, None, None);
        let kept = self.drafts.get(&self.folder_name()).map(Draft::read).unwrap_or_default();
        let (holder, row) = self.ws.loose(&kept);
        self.capture = Some(Capture {
            holder,
            row,
            page: Page::Node(holder),
            back: vec![],
            forward: vec![],
            rows: vec![],
            edit: None,
            asking: None,
            menu: None,
            caret_at: None,
            asked_at: None,
            had_keys: false,
            fresh: true,
            kept,
            height: 0.0,
            listing: false,
            end: None,
        });
        self.trade_capture();
        self.edit_draft();
        self.trade_capture();
    }

    fn trade_capture(&mut self) {
        let Some(c) = &mut self.capture else { return };
        std::mem::swap(&mut self.page, &mut c.page);
        std::mem::swap(&mut self.back, &mut c.back);
        std::mem::swap(&mut self.forward, &mut c.forward);
        std::mem::swap(&mut self.rows, &mut c.rows);
        std::mem::swap(&mut self.edit, &mut c.edit);
        std::mem::swap(&mut self.asking, &mut c.asking);
        std::mem::swap(&mut self.asking_at, &mut c.asked_at);
        std::mem::swap(&mut self.menu, &mut c.menu);
        std::mem::swap(&mut self.caret_at, &mut c.caret_at);
        self.capturing = !self.capturing;
    }

    /// The caret at the end of the draft.
    fn edit_draft(&mut self) {
        self.rows = self.rows_of_page();
        if let Some(r) = self.rows.first().cloned() {
            self.edit_row(&r, Part::Text, usize::MAX);
        }
    }

    /// Whether an action goes ahead on the draft, which is one row that is nowhere yet.
    pub(crate) fn capture_runs(&mut self, id: &str) -> bool {
        let end = match id {
            "row.delete" | "row.delete-instance" => End::Discard,
            "app.close-tab" => End::Away,
            "text.search" => return false,
            "app.undo" | "app.redo" | "app.select-all" | "app.paste-as-clones" => return true,
            _ => return id.starts_with("text.") || OFFERS.contains(&id),
        };
        if let Some(c) = &mut self.capture {
            c.end = Some(end);
        }
        false
    }

    /// Closes the capture, its row landed, kept or thrown away.
    pub fn end_capture(&mut self, end: End) {
        let Some(c) = self.capture.take() else { return };
        let draft = self.ws.draft_of(c.row);
        self.ws.drop_loose(c.holder);
        if end == End::Away {
            return self.keep_draft(&draft);
        }
        if end == End::Land && self.ws.file_capture(&draft, dates::today()).is_some() {
            self.done(None);
            self.refresh();
            let ctx = self.ctx().clone();
            self.preview_new("", &draft.content, &ctx);
        }
        self.keep_draft(&Draft::default());
    }

    /// Writes the draft down, so a quit or a crash loses nothing.
    fn keep_draft(&mut self, draft: &Draft) {
        let folder = self.folder_name();
        let had = if draft.is_blank() { self.drafts.remove(&folder) } else { self.drafts.insert(folder, draft.to_json()) };
        if had.is_some() || !draft.is_blank() {
            self.keep_settings();
        }
    }

    pub fn capture_window(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.capture else { return };
        let fresh = std::mem::take(&mut c.fresh);
        let tall = if c.listing { TALL } else { c.height.clamp(96.0, TALL) };
        let id = ViewportId::from_hash_of("capture");
        let mut look = ViewportBuilder::default()
            .with_title("Quick capture")
            .with_app_id("aleph-rust")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_inner_size([WIDE, tall]);
        // A fifth of the way down the screen.
        if let Some(s) = ctx.input(|i| i.viewport().monitor_size) {
            look = look.with_position(pos2((s.x - WIDE) / 2.0, s.y / 5.0));
        }
        if fresh {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        self.trade_capture();
        ctx.show_viewport_immediate(id, look, |ui, class| self.capture_ui(ui, class == egui::ViewportClass::EmbeddedWindow));
        self.trade_capture();
        let rested = self.now;
        let Some(c) = &mut self.capture else { return };
        if let Some(end) = c.end {
            return self.end_capture(end);
        }
        // Kept a moment after the last change.
        let now = self.ws.draft_of(c.row);
        if now != c.kept {
            if c.edit.as_ref().is_none_or(|e| rested - e.last > 0.3) {
                c.kept = now.clone();
                self.keep_draft(&now);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(350));
            }
        }
    }

    fn capture_ui(&mut self, ui: &mut egui::Ui, embedded: bool) {
        let ctx = ui.ctx().clone();
        self.capture_keys(&ctx);
        let t = self.theme.clone();
        let all = if embedded { Rect::from_min_size(ui.max_rect().min, vec2(WIDE.min(ui.available_width()), ui.available_height())) } else { ui.max_rect() };
        if !embedded {
            ui.painter().rect_filled(all, 0.0, t.surface);
            ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
        }
        let head = all.min + vec2(18.0, 20.0);
        let r = ui.painter().text(head, Align2::LEFT_CENTER, "Today", crate::theme::semibold(13.0), t.muted);
        ui.painter().text(pos2(r.right() + 8.0, head.y), Align2::LEFT_CENTER, dates::day_label(dates::today()), FontId::proportional(13.0), t.faint);
        let mut h = 0.0;
        if let Some(row) = self.rows.first().cloned() {
            self.caret_at = None;
            h = self.draft_row(ui, &row, all.min + vec2(12.0, 40.0), all.width() - 72.0);
        }
        let rect = Rect::from_center_size(pos2(all.right() - 30.0, all.top() + 54.0), Vec2::splat(30.0));
        let add = ui.interact(rect, Id::new("capture add"), Sense::click()).on_hover_text("Add to today (Enter)");
        add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add to today"));
        ui.painter().rect_filled(rect, 7.0, t.accent);
        let (c, s) = (rect.center(), Stroke::new(1.6, t.surface));
        for (a, b) in [((6.0, -5.0), (6.0, 2.0)), ((6.0, 2.0), (-6.0, 2.0)), ((-6.0, 2.0), (-2.0, -2.0)), ((-6.0, 2.0), (-2.0, 6.0))] {
            ui.painter().line_segment([c + vec2(a.0, a.1), c + vec2(b.0, b.1)], s);
        }
        self.offer_list(ui);
        self.ask_box(&ctx);
        let (focused, away) = ctx.input(|i| {
            let out = |p: Pos2| !all.expand(12.0).contains(p);
            (i.viewport().focused, i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(out))
        });
        let listing = self.asking.is_some() || self.offers().is_some();
        // Something put the caret away: the row takes it back.
        if self.edit.is_none() && self.asking.is_none() {
            self.selected.clear();
            self.edit_draft();
        }
        let Some(cap) = &mut self.capture else { return };
        if (cap.listing, cap.height) != (listing, h + 58.0) {
            (cap.listing, cap.height) = (listing, h + 58.0);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        if add.clicked() {
            cap.end = Some(End::Land);
        } else if embedded {
            if away && !listing {
                cap.end = cap.end.or(Some(End::Away));
            }
        } else if focused == Some(true) {
            cap.had_keys = true;
        } else if (cap.had_keys && focused == Some(false)) || ctx.input(|i| i.viewport().close_requested()) {
            cap.end = cap.end.or(Some(End::Away));
        }
    }

    /// The keys one at a time: some of them are the window's, and none makes a second row.
    fn capture_keys(&mut self, ctx: &egui::Context) {
        let mut events = std::collections::VecDeque::from(ctx.input_mut(|i| std::mem::take(&mut i.events)));
        loop {
            if self.asking.is_some() {
                break;
            }
            let Some(event) = events.pop_front() else {
                // Files let go here have no event of their own.
                self.keys(ctx);
                break;
            };
            let end = self.capture.as_ref().and_then(|c| c.end);
            if end.is_some() {
                return;
            }
            if let Event::Key { key, pressed: true, modifiers: m, .. } = &event
                && let Some(e) = &self.edit
            {
                let text = e.part == Part::Text;
                let picks = self.offers().is_some_and(|(_, l)| self.picked(l.len()).is_some());
                let listed = self.offers().is_some();
                let spent = e.line.is_empty() && self.ws.block(e.row.node).task.is_none();
                let edge = matches!(key, K::ArrowUp | K::ArrowDown) && m.shift;
                let end = match key {
                    K::Enter if !m.any() && !picks => Some(Some(End::Land)),
                    K::Enter if m.shift_only() => Some(None),
                    K::Escape if text && !listed && !e.tools => Some(Some(End::Away)),
                    K::Tab if !listed => Some(None),
                    K::Backspace if text && spent => Some(None),
                    _ if edge => Some(None),
                    _ => None,
                };
                if let Some(end) = end {
                    if let (Some(end), Some(c)) = (end, &mut self.capture) {
                        c.end = Some(end);
                        return;
                    }
                    continue;
                }
            }
            // Pasted lines are one row's words.
            let event = match event {
                Event::Paste(s) if self.edit.as_ref().is_some_and(|e| e.part == Part::Text) => Event::Paste(s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")),
                e => e,
            };
            ctx.input_mut(|i| i.events = vec![event]);
            self.keys(ctx);
            ctx.input_mut(|i| i.events.clear());
        }
        ctx.input_mut(|i| i.events.extend(events));
    }

    // --- the key held everywhere -----------------------------------------------------------

    pub(crate) fn tick_hotkey(&mut self) {
        let keys = crate::actions::ACTIONS.iter().find(|a| a.id == "app.capture").map_or(String::new(), |a| self.keys_of(a));
        let Some(h) = &mut self.hotkey else { return };
        h.hold(&keys);
        if h.pressed.swap(false, Ordering::Relaxed) {
            self.open_capture();
        }
    }
}

/// A key the system gives this program whatever has the focus. Wayland gives
/// none away, so there the key works in Aleph's own window.
pub struct Hotkey {
    manager: GlobalHotKeyManager,
    keys: String,
    held: Option<HotKey>,
    pressed: Arc<AtomicBool>,
}

impl Hotkey {
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|w| !w.is_empty()) {
            return None;
        }
        let manager = GlobalHotKeyManager::new().ok()?;
        let pressed = Arc::new(AtomicBool::new(false));
        let (p, ctx) = (pressed.clone(), ctx.clone());
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                p.store(true, Ordering::Relaxed);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        }));
        Some(Self { manager, keys: String::new(), held: None, pressed })
    }

    /// Holds these keys and lets go of those before. Another program may have them already.
    fn hold(&mut self, keys: &str) {
        if self.keys == keys {
            return;
        }
        self.keys = keys.to_string();
        if let Some(h) = self.held.take() {
            let _ = self.manager.unregister(h);
        }
        let parts: Vec<&str> = keys.split('+').map(|k| if k == "Ctrl" { "CmdOrCtrl" } else { k }).collect();
        self.held = parts.join("+").parse::<HotKey>().ok().filter(|h| self.manager.register(*h).is_ok());
    }
}
