//! What a key does to the row being edited, and what goes to and from the
//! clipboard. The rules are Aleph's (`useBlockEditor.ts`, `useRowGestures.tsx`,
//! `paste-lines.ts`).

use crate::app::{Aleph, Edit, Page, Part, Row, Side};
use aleph_core::clip::{self, Lifted};
use aleph_core::inline::{self, Target};
use aleph_core::line::{Atom, Deleted, Kind, Line};
use aleph_core::org::Task;
use aleph_core::{Key, code, formula};
use eframe::egui::{self, Event, ImeEvent, Key as K, Modifiers};
use std::path::PathBuf;

const MAC: bool = cfg!(target_os = "macos");

/// What was copied here last. When the clipboard still holds its text, what is
/// pasted is this, with its links, its styles and its rows.
pub struct Clip {
    text: String,
    held: Held,
}

enum Held {
    Words(String),
    /// With the nodes the rows stand for, to place them once more.
    Rows { rows: Vec<Lifted>, nodes: Vec<String>, cut: bool },
}

/// How a paste lands.
#[derive(Clone, Copy, PartialEq)]
enum Where {
    Replace,
    Before,
    After,
}

impl Edit {
    pub fn is_upstream(&self) -> bool {
        self.upstream == Some(self.line.caret)
    }

    /// A list opened by a `#` inside a word: it may be no tag at all.
    fn is_unsure(&self) -> bool {
        self.line.kind() == Kind::Rich && self.line.trigger('@').is_none() && self.line.hash().is_some_and(|h| !h.2)
    }
}

impl Aleph {
    pub fn line_of(&self, node: Key, part: Part) -> Line {
        let b = self.ws.block(node);
        match b.kind.as_deref() {
            _ if part == Part::Note => Line::of(&b.note, Kind::Plain),
            Some("code") => Line::of(&b.content, Kind::Code),
            Some("formula") => Line::of(&formula::displayed(&b.content.replace(inline::ZWSP, "")), Kind::Plain),
            _ => {
                let raw = self.ws.typed_text(node);
                let mut out = String::new();
                let mut at = 0;
                for (from, to) in formula::spans(&raw) {
                    out.push_str(&raw[at..from]);
                    out.push_str(&formula::displayed(&raw[from..to]));
                    at = to;
                }
                Line::new(&(out + &raw[at..]))
            }
        }
    }

    /// Reads the edited line again for what its node has become.
    pub(crate) fn read_line(&mut self) {
        let Some(e) = &self.edit else { return };
        let mut line = self.line_of(e.row.node, e.part);
        line.place(e.line.caret, false);
        if let Some(e) = &mut self.edit {
            e.line = line;
        }
    }

    /// A gesture that can't be done shakes its row.
    pub fn ring(&mut self, uid: u64) {
        self.bell = Some((uid, self.now));
    }

    fn ring_edit(&mut self) {
        if let Some(uid) = self.edit.as_ref().map(|e| e.row.uid) {
            self.ring(uid);
        }
    }

    /// The chosen line of an open list, `None` while Enter is still the row's.
    pub fn picked(&self, len: usize) -> Option<usize> {
        let e = self.edit.as_ref()?;
        e.pick.map(|p| p.min(len - 1)).or_else(|| (!e.is_unsure()).then_some(0))
    }

    /// The node whose title the page lets be edited.
    pub fn title_key(&self) -> Option<Key> {
        match self.page {
            Page::Node(k) if self.ws.get(k).is_some() && !self.ws.is_file(k) && !self.ws.block(k).is_code() => Some(k),
            _ => None,
        }
    }

    pub fn title_row(&self, k: Key) -> Row {
        Row { uid: self.uid(0, k), key: k, node: k, depth: 0, up: 0, found: true, doc: false, beside: String::new() }
    }

    fn edit_title(&mut self, caret: usize) -> bool {
        let Some(k) = self.title_key() else { return false };
        self.edit_row(&self.title_row(k), Part::Title, caret);
        true
    }

    /// Whether a row holds nothing, so leaving it takes it away.
    pub fn is_spent(&self, row: &Row) -> bool {
        let Some(line) = self.ws.get(row.key) else { return false };
        // The tags its place gave it are nothing of its own, though they filed it in the Library.
        let given = line.parent.map_or(vec![], |p| self.ws.child_tags(p));
        let n = self.ws.node(row.node);
        let b = &n.block;
        let places = usize::from(row.key != row.node);
        (row.key == row.node || !given.is_empty())
            && !row.found
            && b.content.trim().is_empty()
            && b.note.is_empty()
            && (b.tags.is_empty() || b.tags == given)
            && b.kind.is_none()
            && b.properties.is_empty()
            && n.children.is_empty()
            && !self.ws.is_file(row.node)
            && !self.ws.is_trashed(row.node)
            && self.ws.mentions(row.node).is_empty()
            && self.ws.places(row.node).len() == places
    }

    /// A step of undo ends where typing turns to deleting, and at a pause.
    fn gesture(&mut self, deleting: bool) {
        let Some(e) = &mut self.edit else { return };
        if e.deleting != deleting || self.now - e.last > 2.0 {
            self.ws.end_typing();
        }
        e.deleting = deleting;
        e.last = self.now;
    }

    // --- events -----------------------------------------------------------------------

    pub fn keys(&mut self, ctx: &egui::Context) {
        if self.asking.is_some() || self.picking.is_some() || self.viewing.is_some() || self.reader.is_some() || self.settings_take(ctx) {
            return;
        }
        let (events, held) = ctx.input(|i| (i.events.clone(), i.modifiers));
        for (n, event) in events.into_iter().enumerate() {
            // What a key opened takes the keys after it, and not that key again.
            if self.asking.is_some() {
                return ctx.input_mut(|i| drop(i.events.drain(..n.min(i.events.len()))));
            }
            if let Event::Key { key, physical_key, pressed: true, modifiers, .. } = &event {
                if self.shortcut(*key, *physical_key, *modifiers, ctx) {
                    continue;
                }
                if *key == K::Escape && self.writing && self.edit.is_none() && self.selected.is_empty() {
                    self.writing = false;
                    continue;
                }
                if self.edit.is_none() && !self.selected.is_empty() {
                    self.select_key(*key, *modifiers);
                    continue;
                }
            }
            if self.edit.is_some() {
                self.edit_event(&event, held, ctx);
            } else if !self.selected.is_empty() {
                match event {
                    Event::Copy => self.copy_rows(false, ctx),
                    Event::Cut => self.copy_rows(true, ctx),
                    Event::Paste(t) if held.shift && self.paste_clones(&t) => {}
                    Event::Paste(t) => self.paste_after_rows(&t),
                    _ => {}
                }
            }
        }
        if self.asking.is_some() {
            return ctx.input_mut(|i| i.events.clear());
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            let row = self.edit.as_ref().map(|e| e.row.clone());
            self.attach(row.as_ref(), &dropped);
        }
    }

    fn edit_event(&mut self, event: &Event, held: Modifiers, ctx: &egui::Context) {
        let offers = self.offers();
        let Some(e) = &mut self.edit else { return };
        if matches!(event, Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Key { pressed: true, .. }) && std::mem::take(&mut e.tools) && matches!(event, Event::Key { key: K::Escape, .. }) {
            return;
        }
        match event {
            Event::Text(t) if !t.chars().all(char::is_control) => {
                e.shut &= !t.contains(['@', '#', '/']) && e.line.kind() != Kind::Plain;
                e.pick = None;
                self.gesture(false);
                if let Some(e) = &mut self.edit {
                    e.line.type_text(t);
                }
                self.typed();
            }
            Event::Paste(t) => {
                if !held.shift || !self.paste_clones(t) {
                    self.paste(t);
                }
            }
            Event::Copy => self.copy_words(ctx),
            // Ctrl+Shift+X comes as a cut, whatever else is held.
            Event::Cut if held.command && held.shift => self.run("text.strike", ctx),
            Event::Cut => {
                self.copy_words(ctx);
                self.gesture(true);
                if self.edit.as_mut().is_some_and(|e| e.line.delete_selection()) {
                    self.typed();
                    self.ws.end_typing();
                }
            }
            Event::Ime(ImeEvent::Preedit { text, .. }) => {
                if !text.is_empty() {
                    e.line.delete_selection();
                }
                e.preedit = text.clone();
            }
            Event::Ime(ImeEvent::Commit(text)) => {
                e.preedit.clear();
                e.line.type_text(text);
                self.typed();
            }
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                if let Some((from, list)) = &offers {
                    let (n, at) = (list.len(), self.picked(list.len()));
                    let Some(e) = &mut self.edit else { return };
                    match key {
                        K::ArrowDown => return e.pick = Some(at.map_or(0, |i| (i + 1) % n)),
                        K::ArrowUp => return e.pick = Some(at.map_or(n - 1, |i| (i + n - 1) % n)),
                        K::Enter | K::Tab if !m.any() && at.is_some() => return self.take(*from, list[at.unwrap_or(0)].clone(), ctx),
                        K::Escape => return e.shut = true,
                        _ => {}
                    }
                }
                self.edit_key(*key, *m, ctx);
            }
            _ => {}
        }
    }

    fn edit_key(&mut self, key: K, m: Modifiers, ctx: &egui::Context) {
        // The text keys every Mac field has.
        let (key, to_end) = match key {
            K::A if MAC && m.ctrl => (K::Home, false),
            K::E if MAC && m.ctrl => (K::End, false),
            K::B if MAC && m.ctrl => (K::ArrowLeft, false),
            K::F if MAC && m.ctrl => (K::ArrowRight, false),
            K::P if MAC && m.ctrl => (K::ArrowUp, false),
            K::N if MAC && m.ctrl => (K::ArrowDown, false),
            K::H if MAC && m.ctrl => (K::Backspace, false),
            K::D if MAC && m.ctrl => (K::Delete, false),
            K::K if MAC && m.ctrl => (K::Delete, true),
            k => (k, false),
        };
        let Some(e) = &mut self.edit else { return };
        // A word at a time is Alt on a Mac and Ctrl elsewhere.
        let word = if MAC { m.alt } else { m.ctrl };
        let part = e.part;
        let is_code = e.line.kind() == Kind::Code && part != Part::Note;
        let upstream = e.is_upstream();
        e.since = self.now;
        if !matches!(key, K::ArrowUp | K::ArrowDown) {
            e.goal = None;
        }
        if matches!(key, K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight | K::Home | K::End) {
            self.ws.end_typing();
            e.scroll = true;
        }
        match key {
            K::ArrowLeft | K::ArrowRight if !m.mac_cmd => {
                let right = key == K::ArrowRight;
                let edge = if right { e.line.len() } else { 0 };
                let bare = e.line.selection().is_empty() && !m.shift;
                if e.line.caret == edge && bare {
                    if part == Part::Note {
                        self.leave_note(right);
                    } else if !self.step_row(if right { 1 } else { -1 }, None) && !right {
                        self.edit_title(usize::MAX);
                    }
                    return;
                }
                let next = if right { e.line.atoms().get(e.line.caret) } else { e.line.caret.checked_sub(1).and_then(|i| e.line.atoms().get(i)) };
                // A web link is chosen whole on the way past it.
                if bare && !word && matches!(next, Some(Atom::Pill { target: Target::Web(_), .. })) {
                    let to = if right { e.line.caret + 1 } else { e.line.caret - 1 };
                    e.line.place(to, true);
                } else {
                    e.line.move_by(right, word, m.shift);
                }
            }
            K::Home | K::End | K::ArrowLeft | K::ArrowRight => {
                let end = matches!(key, K::End | K::ArrowRight);
                let whole = (if end { e.line.len() } else { 0 }, false);
                let (at, up) = e.laid.as_ref().filter(|_| !m.command || m.mac_cmd).map_or(whole, |l| l.row_edge(e.line.caret, upstream, end));
                e.line.place(at, m.shift);
                e.upstream = up.then_some(at);
            }
            K::ArrowUp | K::ArrowDown => self.up_or_down(key == K::ArrowDown, m),
            K::Backspace | K::Delete => self.delete(key == K::Delete, word, to_end || (m.mac_cmd && key == K::Backspace), to_end),
            K::Enter if is_code => self.code_edit(|c, a, b, _| code::newline(c, a, b)),
            K::Enter => self.enter(),
            K::Tab if is_code && m.shift => self.code_edit(code::outdent),
            K::Tab if is_code => self.code_edit(code::indent),
            K::Tab if part == Part::Note => {}
            K::Tab => self.run(if m.shift { "row.outdent" } else { "row.indent" }, ctx),
            K::Escape if part == Part::Note => self.leave_note(false),
            K::Escape => self.end_edit(),
            _ => {}
        }
    }

    /// Once for the text, again for the rows around it.
    pub fn choose_more(&mut self) {
        let Some(e) = &mut self.edit else { return self.widen() };
        if e.line.selection().len() < e.line.len() || e.part == Part::Note {
            return e.line.select_all();
        }
        let (uid, caret) = (e.row.uid, e.line.caret);
        self.ws.end_typing();
        self.widen();
        self.origin = Some((uid, caret));
    }

    fn up_or_down(&mut self, down: bool, m: Modifiers) {
        let Some(e) = &mut self.edit else { return };
        let (len, caret, row) = (e.line.len(), e.line.caret, e.row.clone());
        let edge = if down { len } else { 0 };
        if MAC && m.alt && !m.command {
            // By paragraph: to this one's edge, then to the next one's.
            if caret != edge || m.shift {
                return e.line.place(edge, m.shift);
            }
            if self.step_row(if down { 1 } else { -1 }, None)
                && let Some(e) = &mut self.edit
            {
                e.line.place(if down { usize::MAX } else { 0 }, false);
            }
            return;
        }
        let x = e.goal.unwrap_or_else(|| e.laid.as_ref().map_or(0.0, |l| l.caret(caret, e.is_upstream()).left()));
        let to = e.laid.as_ref().and_then(|l| l.vertical(caret, e.is_upstream(), down, x));
        if let Some((at, up)) = to {
            e.goal = Some(x);
            e.line.place(at, m.shift);
            e.upstream = up.then_some(at);
            return;
        }
        if m.shift {
            // To the text's edge first; past it the rows themselves are chosen.
            if caret != edge || e.part != Part::Text {
                return e.line.place(edge, true);
            }
            let anchor = e.line.anchor;
            let first = if len == 0 { self.beside(row.uid, if down { 1 } else { -1 }).map_or(row.uid, |r| r.uid) } else { row.uid };
            self.ws.end_typing();
            self.edit = None;
            self.select(first, false);
            self.origin = Some((row.uid, anchor));
            return;
        }
        if e.part == Part::Note {
            if caret == edge {
                return self.leave_note(down);
            }
            return e.line.place(edge, false);
        }
        if self.step_row(if down { 1 } else { -1 }, Some(x)) {
            return;
        }
        let title = self.edit.as_ref().is_some_and(|e| e.part == Part::Title);
        if !down && !title && self.edit_title(0) {
            if let Some(e) = &mut self.edit {
                (e.goal, e.enter) = (Some(x), Some(Side::Bottom));
            }
        } else if down && title && row.node == self.page_node().unwrap_or(row.node) && self.rows.is_empty() {
            self.first_row(row.node, row.uid);
        } else if let Some(e) = &mut self.edit {
            e.line.place(edge, false);
        }
    }

    /// Back to the row from its note, or on past it.
    fn leave_note(&mut self, on: bool) {
        let Some(row) = self.edit.as_ref().map(|e| e.row.clone()) else { return };
        if on && let Some(next) = self.beside(row.uid, 1) {
            return self.edit_row(&next, Part::Text, 0);
        }
        self.edit_text(&row);
    }

    /// The caret at the end of what a note belongs to: its row, or the title.
    fn edit_text(&mut self, row: &Row) {
        if self.is_title(row) {
            self.edit_title(usize::MAX);
        } else {
            self.edit_row(row, Part::Text, usize::MAX);
        }
    }

    fn is_title(&self, row: &Row) -> bool {
        self.title_key().is_some_and(|k| self.uid(0, k) == row.uid) && self.row(row.uid).is_none()
    }

    fn code_edit(&mut self, f: impl Fn(&str, usize, usize, &str) -> code::Edited) {
        let Some(e) = &self.edit else { return };
        let (text, at) = (e.line.raw(), e.line.selection());
        let unit = code::unit(&text, &self.language(e.row.node).unwrap_or_default());
        let new = f(&text, at.start, at.end, &unit);
        self.gesture(false);
        if let Some(e) = &mut self.edit {
            e.line = Line::of(&new.code, Kind::Code);
            e.line.place(new.start, false);
            e.line.place(new.end, true);
        }
        self.typed();
    }

    // --- Enter and Backspace ------------------------------------------------------------

    fn first_row(&mut self, node: Key, up: u64) {
        let new = self.ws.new_row(node, 0, "");
        self.done(None);
        self.edit_new(self.uid(up, new), 0);
    }

    fn enter(&mut self) {
        let Some(e) = &self.edit else { return };
        let row = e.row.clone();
        self.ws.end_typing();
        if self.is_title(&row) {
            return self.first_row(row.node, row.uid);
        }
        if row.found {
            return self.end_edit();
        }
        if e.part == Part::Note {
            return self.new_below(&row);
        }
        let b = self.ws.block(row.node).clone();
        // A quote's, a search's or a formula's text is one line of its own: a new row comes after it, uncut.
        if b.kind.is_some() {
            return self.new_below(&row);
        }
        let task = b.task.is_some().then_some(Task::Todo);
        let (caret, chosen) = (e.line.caret, !e.line.selection().is_empty());
        if e.line.is_empty() && self.ws.node(row.key).children.is_empty() {
            let before = self.ws.place(row.key);
            self.outdent();
            if self.ws.place(row.key) == before {
                self.ring(row.uid);
            }
            return;
        }
        let mut line = e.line.clone();
        line.delete_selection();
        if line.caret == 0 && !line.is_empty() && (chosen || caret == 0) {
            if chosen {
                self.ws.set_text(row.node, &line.raw());
            }
            if let Some((parent, at)) = self.ws.place(row.key) {
                let new = self.ws.new_row(parent, at, "");
                self.ws.set_task(new, task);
                self.done(None);
                self.edit_new(self.uid(row.up, new), 0);
            }
            return;
        }
        let (left, right) = line.split();
        let inside = self.open.contains(&row.uid) && self.ws.rows(row.node).next().is_some();
        let new = self.ws.split(row.key, row.node, &left, &right, inside);
        self.ws.set_task(new, task);
        self.done(None);
        let uid = self.uid(if inside { row.uid } else { row.up }, new);
        self.edit_new(uid, 0);
    }

    /// A new row under a row, or under its first line when it is open.
    pub fn new_below(&mut self, row: &Row) {
        if self.is_title(row) || (self.open.contains(&row.uid) && self.ws.rows(row.node).next().is_some()) {
            return self.first_row(row.node, row.uid);
        }
        let Some((parent, at)) = self.ws.place(row.key).filter(|_| !row.found) else { return self.end_edit() };
        self.ws.end_typing();
        let new = self.ws.new_row(parent, at + 1, "");
        self.done(None);
        self.edit_new(self.uid(row.up, new), 0);
    }

    fn delete(&mut self, forward: bool, word: bool, line: bool, to_end: bool) {
        let Some(e) = &self.edit else { return };
        let (part, row) = (e.part, e.row.clone());
        let b = self.ws.block(row.node).clone();
        if e.line.is_empty() && !forward {
            match part {
                Part::Note => {
                    self.ws.set_note(row.node, "");
                    self.done(None);
                    return self.edit_text(&row);
                }
                // An empty task loses its box first, then the row goes.
                Part::Text | Part::Title if b.task.is_some() => {
                    self.ws.set_box(row.node, None);
                    return self.done(None);
                }
                Part::Text if matches!(b.kind.as_deref(), Some("code" | "search" | "formula")) => {
                    self.ws.turn_into(row.node, None);
                    self.done(None);
                    return self.read_line();
                }
                _ => {}
            }
        }
        self.gesture(true);
        let Some(e) = &mut self.edit else { return };
        e.pick = None;
        let pill = e.line.selection().len() == 1 && e.line.atoms().get(e.line.selection().start).is_some_and(Atom::is_pill);
        let did = if line {
            let (at, _) = e.laid.as_ref().map_or((0, false), |l| l.row_edge(e.line.caret, e.upstream == Some(e.line.caret), to_end));
            if e.line.delete_to(at) { Deleted::Gone } else { Deleted::Nothing }
        } else {
            e.line.delete(forward, word)
        };
        match did {
            Deleted::Chosen => {}
            Deleted::Gone => {
                self.typed();
                // A row that was only the link goes with it.
                if pill && part == Part::Text && self.is_spent(&row) {
                    self.remove_row(&row, forward);
                }
            }
            Deleted::Nothing if part == Part::Text && self.line_of(row.node, part).kind() != Kind::Code => self.join(forward),
            Deleted::Nothing => {}
        }
    }

    /// Takes an empty row away, the caret to the row above or below.
    fn remove_row(&mut self, row: &Row, forward: bool) {
        let (above, below) = (self.beside(row.uid, -1), self.beside(row.uid, 1));
        self.ws.remove(row.key);
        if row.key != row.node {
            self.ws.remove(row.node);
        }
        self.done(None);
        self.edit = None;
        self.rows = self.rows_of_page();
        match if forward { below.clone().or(above) } else { above } {
            Some(r) => self.edit_new(r.uid, if forward && below.is_some() { 0 } else { usize::MAX }),
            None if self.edit_title(usize::MAX) => {}
            None => {
                if let Some(r) = below {
                    self.edit_new(r.uid, 0);
                }
            }
        }
    }

    /// Backspace at a row's start, or Delete at its end: the two rows made one.
    fn join(&mut self, forward: bool) {
        let Some(e) = self.edit.as_ref().filter(|e| !e.row.found) else { return self.ring_edit() };
        let (this, empty) = (e.row.clone(), e.line.is_empty());
        self.ws.end_typing();
        if self.is_spent(&this) {
            return self.remove_row(&this, forward);
        }
        let Some(other) = self.beside(this.uid, if forward { 1 } else { -1 }) else {
            // The first row leaves the title as it is.
            if forward || !self.edit_title(usize::MAX) {
                self.ring(this.uid);
            }
            return;
        };
        let (into, from) = if forward { (this.clone(), other.clone()) } else { (other.clone(), this.clone()) };
        if self.is_spent(&other) {
            self.ws.remove(other.key);
            self.done(None);
            return self.edit_new(this.uid, if forward { usize::MAX } else { 0 });
        }
        if empty && !forward {
            // It still holds something, so it stays.
            return self.edit_row(&other, Part::Text, usize::MAX);
        }
        if into.key != into.node || from.key != from.node || from.found || into.found || !self.ws.can_join(into.key, from.key) {
            return self.ring(this.uid);
        }
        let at = Line::new(&self.ws.block(into.key).content).len();
        self.ws.join(into.key, from.key);
        if !self.ws.node(into.key).children.is_empty() {
            self.open.insert(into.uid);
        }
        self.done(None);
        self.edit_new(into.uid, at);
    }

    // --- styles -------------------------------------------------------------------------

    /// Puts a style on the chosen text, a step of its own.
    pub fn style(&mut self, id: &str) {
        self.ws.end_typing();
        let Some(e) = &mut self.edit else { return };
        let did = match id {
            "text.bold" => e.line.toggle(|s| &mut s.bold),
            "text.italic" => e.line.toggle(|s| &mut s.italic),
            "text.underline" => e.line.toggle(|s| &mut s.underline),
            "text.strike" => e.line.toggle(|s| &mut s.strike),
            "text.highlight" => e.line.toggle(|s| &mut s.highlight),
            "text.code" => e.line.toggle_code(),
            _ => e.line.clear_styles(),
        };
        if !did {
            return self.ring_edit();
        }
        self.typed();
        self.ws.end_typing();
    }

    // --- the clipboard --------------------------------------------------------------------

    fn put_on_clipboard(&mut self, text: String, html: &str, held: Held, ctx: &egui::Context) {
        let mut done = false;
        // Formatted text goes beside the plain where the system's clipboard is this program's to reach.
        if self.settings.is_some() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            if self.clipboard.is_none() {
                self.clipboard = arboard::Clipboard::new().ok();
            }
            done = self.clipboard.as_mut().is_some_and(|c| c.set().html(html, Some(&text)).is_ok());
        }
        if !done {
            ctx.copy_text(text.clone());
        }
        self.clip = Some(Clip { text, held });
    }

    fn copy_words(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.edit else { return };
        let (text, raw) = (e.line.selected_text(), e.line.selected_raw());
        if !raw.is_empty() {
            let html = if e.line.kind() == Kind::Rich { clip::html(&raw) } else { clip::html(&inline::from_text(&raw)) };
            self.put_on_clipboard(text, &html, Held::Words(raw), ctx);
        }
    }

    fn copy_rows(&mut self, cut: bool, ctx: &egui::Context) {
        let rows = self.targets();
        let keys: Vec<Key> = rows.iter().map(|r| r.key).collect();
        let nodes = rows.iter().map(|r| self.ws.ensure_id(r.node)).collect();
        let lifted = keys.iter().map(|k| self.ws.lift(*k)).collect();
        self.put_on_clipboard(self.ws.as_org(&keys), &self.ws.as_html(&keys), Held::Rows { rows: lifted, nodes, cut }, ctx);
        if cut {
            self.delete_rows(false);
        }
    }

    /// What was copied here, when the clipboard still holds it.
    fn held(&self, text: &str) -> Option<&Held> {
        let same = |a: &str, b: &str| a.trim_end_matches('\n') == b.trim_end_matches('\n');
        self.clip.as_ref().filter(|c| same(&c.text.replace("\r\n", "\n"), text)).map(|c| &c.held)
    }

    fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.ws.end_typing();
        let Some(e) = &mut self.edit else { return };
        e.shut = true;
        let row = e.row.clone();
        if e.line.kind() == Kind::Code || e.part == Part::Note {
            e.line.paste(&text);
            self.typed();
            return self.ws.end_typing();
        }
        let plain = e.line.kind() == Kind::Plain;
        let one_line = e.part == Part::Title || row.found || plain;
        match self.held(&text) {
            Some(Held::Words(raw)) => {
                let raw = raw.replace('\n', " ");
                return self.put_words(&raw, true);
            }
            Some(Held::Rows { rows, cut, .. }) if !one_line => {
                let (rows, cut) = (rows.clone(), *cut);
                return self.put_rows(&row, &rows, cut);
            }
            _ => {}
        }
        if let Some(node) = clip::node_address(&text).and_then(|id| self.ws.find(id)) {
            let link = self.ws.link_to(node);
            return self.put_words(&link, true);
        }
        let Some(e) = &mut self.edit else { return };
        if !plain && let Some(url) = clip::web_address(&text) {
            if !e.line.selection().is_empty() && e.line.link_to(&url) {
                self.typed();
                return self.ws.end_typing();
            }
            return self.put_words(&format!("[[{url}]]"), true);
        }
        let whole = text.trim_end_matches('\n');
        if one_line || !whole.contains('\n') {
            return self.put_words(&whole.lines().map(str::trim).filter(|l| !l.is_empty() || !whole.contains('\n')).collect::<Vec<_>>().join(" "), false);
        }
        if clip::has_structure(&text) {
            return self.put_rows(&row, &clip::rows_of(&text), false);
        }
        self.put_lines(&row, &text);
    }

    /// Words at the caret: Org's own, or text to be read for its links.
    pub(crate) fn put_words(&mut self, text: &str, org: bool) {
        let live = org || inline::pieces(text).iter().any(|p| p.link.is_some());
        if let Some(e) = &mut self.edit {
            if live { e.line.insert(text) } else { e.line.paste(text) }
        }
        self.typed();
        self.ws.end_typing();
    }

    /// Lines without depth: the first goes on at the caret, each other makes a
    /// row, and what stood after the caret ends the last.
    fn put_lines(&mut self, row: &Row, text: &str) {
        let Some((parent, at)) = self.ws.place(row.key) else { return };
        let Some(e) = &mut self.edit else { return };
        e.line.delete_selection();
        let lines = clip::plain_lines(text, e.line.caret == 0);
        let mut tail = e.line.clone();
        let mut head = e.line.clone();
        head.delete_to(head.len());
        tail.delete_to(0);
        head.paste(&lines[0]);
        self.ws.set_text(row.node, &head.raw());
        let mut last = (row.uid, head.len());
        for (i, text) in lines.iter().enumerate().skip(1) {
            let mut line = Line::new("");
            line.paste(text);
            let end = line.len();
            if i + 1 == lines.len() {
                line = Line::new(&Line::joined(&line.raw(), &tail.raw()));
            }
            let new = self.ws.new_row(parent, at + i, &line.raw());
            last = (self.uid(row.up, new), end);
        }
        if lines.len() == 1 {
            self.ws.set_text(row.node, &Line::joined(&head.raw(), &tail.raw()));
        }
        self.done(None);
        self.edit_new(last.0, last.1);
    }

    fn put_rows(&mut self, row: &Row, rows: &[Lifted], cut: bool) {
        let Some(e) = &self.edit else { return };
        let how = if self.is_spent(row) {
            Where::Replace
        } else if e.line.caret == 0 && !e.line.is_empty() {
            Where::Before
        } else {
            Where::After
        };
        self.edit = None;
        if let Some((up, key)) = self.land(row, rows, how, cut) {
            self.done(None);
            self.edit_new(self.uid(up, key), usize::MAX);
        }
    }

    /// Puts rows beside a row, or in its stead; the last of them.
    fn land(&mut self, row: &Row, rows: &[Lifted], how: Where, cut: bool) -> Option<(u64, Key)> {
        let (parent, at) = self.ws.place(row.key)?;
        if cut {
            // They come back from the Trash as they were, their ids with them.
            for r in rows {
                let gone = self.ws.trash().into_iter().find(|k| r.id().is_some() && self.ws.id(*k) == r.id());
                gone.into_iter().for_each(|k| self.ws.delete_for_good(k));
            }
            if let Some(Clip { held: Held::Rows { cut, .. }, .. }) = &mut self.clip {
                *cut = false;
            }
        }
        let mut to = if how == Where::After { at + 1 } else { at };
        if how == Where::Replace {
            self.ws.remove(row.key);
        }
        let mut last = None;
        for r in rows {
            let new = self.ws.put(r, parent, to, true);
            to += 1;
            self.open_all(new, row.up);
            last = Some((row.up, new));
        }
        last
    }

    /// Opens a row, and every row with rows under it.
    fn open_all(&mut self, key: Key, up: u64) {
        let uid = self.uid(up, key);
        if self.ws.shown(key) != key {
            return;
        }
        let under = self.ws.node(key).children.clone();
        if !under.is_empty() {
            self.open.insert(uid);
        }
        under.into_iter().for_each(|k| self.open_all(k, uid));
    }

    /// The nodes copied, or the one an address names, placed here once more.
    /// `false` when the clipboard holds neither, so it is pasted as it is.
    fn paste_clones(&mut self, text: &str) -> bool {
        let text = text.replace("\r\n", "\n");
        let ids = match (self.held(&text), clip::node_address(&text)) {
            (Some(Held::Rows { nodes, .. }), _) => nodes.clone(),
            (_, Some(id)) => vec![id.to_string()],
            _ => return false,
        };
        let Some(row) = self.targets().into_iter().rfind(|r| !r.found) else { return false };
        let nodes: Vec<Key> = ids.iter().filter_map(|i| self.ws.find(i)).collect();
        let spent = self.is_spent(&row);
        let Some((parent, at)) = self.ws.place(row.key) else { return false };
        self.ws.end_typing();
        let mut last = None;
        for (i, k) in nodes.iter().enumerate() {
            last = self.ws.place_also(*k, parent, at + 1 + i).or(last);
        }
        let Some(last) = last else {
            self.ring(row.uid);
            return true;
        };
        if spent {
            self.ws.remove(row.key);
        }
        self.done(None);
        self.selected.clear();
        self.edit_new(self.uid(row.up, last), usize::MAX);
        true
    }

    /// Rows pasted while rows are chosen go after the last of them.
    fn paste_after_rows(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        let Some(row) = self.targets().into_iter().rfind(|r| !r.found) else { return };
        let (rows, cut) = match self.held(&text) {
            Some(Held::Rows { rows, cut, .. }) => (rows.clone(), *cut),
            Some(Held::Words(_)) | None => (clip::rows_of(&text), false),
        };
        if let Some((up, key)) = self.land(&row, &rows, Where::After, cut) {
            self.done(None);
            self.rows = self.rows_of_page();
            self.select(self.uid(up, key), false);
        }
    }
}
