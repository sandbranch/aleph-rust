//! Everything a key, the palette or a row's menu can do, in one table, with
//! Aleph's names and keys (`packages/desktop/src/lib/action-catalog.ts`).

use crate::app::{Aleph, Page, Part, Row};
use crate::ask::Ask;
use aleph_core::Key;
use aleph_core::dates;
use aleph_core::inline::Target;
use aleph_core::line::Atom;
use aleph_core::org::Task;
use eframe::egui::{self, Key as K, Modifiers};

/// What [`Aleph::run`]'s `row.repeat` does again.
#[derive(Clone, Debug)]
pub enum Last {
    Tag(String, bool),
    Move(String),
    Day(chrono::NaiveDate),
    Field(String, Vec<String>),
}

pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    pub keys: &'static str,
    /// It is about a row, and does nothing with none.
    pub row: bool,
}

/// Keys as this computer's own keyboard names them.
pub fn keys_here(keys: &str) -> String {
    let keys = keys.replace("Arrow", "");
    if cfg!(target_os = "macos") { keys.replace("Ctrl", "Cmd").replace("Alt", "Option") } else { keys }
}

const fn row(id: &'static str, name: &'static str, keys: &'static str) -> Action {
    Action { id, name, keys, row: true }
}
const fn any(id: &'static str, name: &'static str, keys: &'static str) -> Action {
    Action { id, name, keys, row: false }
}

/// Control itself on a Mac, where Cmd+Option+Space is the Finder's.
const CAPTURE: &str = if cfg!(target_os = "macos") { "Control+Alt+Space" } else { "Ctrl+Alt+Space" };

pub const ACTIONS: &[Action] = &[
    row("row.open", "Open the row", "Ctrl+."),
    row("row.open-in-new-tab", "Open in new tab", ""),
    row("row.open-to-side", "Open to the side", ""),
    row("row.open-in-main-view", "Open in main view", ""),
    row("row.add-tag", "Add tag", "Ctrl+Shift+T"),
    row("row.add-field", "Add field", "Ctrl+Shift+F"),
    row("row.checkbox", "Add or remove checkbox", "Ctrl+Enter"),
    row("row.note", "Add or edit note", "Alt+Enter"),
    row("row.view", "View…", ""),
    row("row.move-to", "Move to…", "Ctrl+Shift+M"),
    row("row.place-in", "Place also in…", ""),
    row("row.bring-back", "Bring back on…", ""),
    row("row.repeat", "Repeat the last action", "Ctrl+Shift+Y"),
    row("row.duplicate", "Duplicate", "Ctrl+D"),
    row("row.icon", "Icon…", ""),
    row("row.connect", "Connect to…", ""),
    row("row.build-again", "Build the text again", ""),
    row("row.link-label", "Edit link label…", ""),
    row("row.link-address", "Edit link address…", ""),
    row("row.preview", "Show or hide link preview", ""),
    row("row.keep-page", "Keep page…", ""),
    row("row.open-kept", "Open the kept page", ""),
    row("row.other-names", "Other names…", ""),
    row("row.attach-file", "Attach file…", ""),
    row("row.pin", "Pin to sidebar", ""),
    row("row.unpin", "Unpin from sidebar", ""),
    row("row.turn-into-code", "Turn into code block", ""),
    row("row.turn-into-search", "Turn into search node", ""),
    row("row.turn-into-formula", "Turn into formula", ""),
    row("row.turn-into-text", "Turn into plain block", ""),
    row("row.language", "Language…", ""),
    row("row.history", "History", ""),
    row("row.show-in-graph", "Show in graph", ""),
    row("row.show-on-map", "Show on the Map", ""),
    row("row.copy-link", "Copy link", ""),
    row("row.copy-markdown", "Copy as Markdown", ""),
    row("row.wrap", "Put under a new row", ""),
    row("row.unwrap", "Unwrap", ""),
    row("row.indent", "Indent", "Tab"),
    row("row.outdent", "Outdent", "Shift+Tab"),
    row("row.move-up", "Move up", "Ctrl+Shift+ArrowUp"),
    row("row.move-down", "Move down", "Ctrl+Shift+ArrowDown"),
    row("row.new-child", "New child row", "Shift+Enter"),
    row("row.expand", "Expand", "Ctrl+ArrowDown"),
    row("row.collapse", "Collapse", "Ctrl+ArrowUp"),
    row("row.toggle", "Expand or collapse", "Ctrl+Space"),
    row("row.delete-instance", "Delete this row", "Ctrl+Shift+Backspace"),
    row("row.delete", "Delete block", ""),
    any("outline.expand-level", "Expand a level", "Ctrl+Alt+ArrowRight"),
    any("outline.collapse-level", "Collapse a level", "Ctrl+Alt+ArrowLeft"),
    any("outline.collapse-all", "Collapse all", ""),
    any("outline.collapse-others", "Collapse all but this branch", ""),
    any("text.bold", "Bold", "Ctrl+B"),
    any("text.italic", "Italic", "Ctrl+I"),
    any("text.underline", "Underline", "Ctrl+U"),
    any("text.strike", "Strikethrough", "Ctrl+Shift+X"),
    any("text.code", "Code", "Ctrl+E"),
    any("text.highlight", "Highlight", "Ctrl+Shift+H"),
    any("text.clear", "Clear formatting", ""),
    any("text.link", "Link to a node…", ""),
    any("text.search", "Search for the selection", ""),
    any("page.icon", "Icon of this page…", ""),
    any("page.connect", "Connect this page to…", ""),
    any("page.view", "View of this page…", ""),
    any("page.history", "History of this page", ""),
    any("page.markdown", "Copy the page as Markdown", ""),
    any("page.export-markdown", "Export page as Markdown…", ""),
    any("page.export-word", "Export page as Word…", ""),
    any("go.today", "Today", "Ctrl+Shift+1"),
    any("go.calendar", "Calendar", "Ctrl+1"),
    any("go.home", "Notebook", "Ctrl+2"),
    any("go.graph", "Graph", "Ctrl+3"),
    any("go.map", "Map", "Ctrl+4"),
    any("go.library", "Library", "Ctrl+5"),
    any("go.tags", "Tags", "Ctrl+6"),
    any("go.properties", "Properties", "Ctrl+7"),
    any("go.trash", "Trash", "Ctrl+8"),
    any("go.random", "Random node", "Ctrl+Shift+L"),
    any("go.back", "Back", "Ctrl+["),
    any("go.forward", "Forward", "Ctrl+]"),
    any("go.up-level", "Up a level", "Ctrl+Shift+."),
    any("go.first-row", "First row", "Ctrl+Home"),
    any("go.last-row", "Last row", "Ctrl+End"),
    any("app.palette", "Find a node, or an action", "Ctrl+K"),
    any("go.search", "Search", "Ctrl+F"),
    any("app.new-tab", "New tab", "Ctrl+T"),
    any("app.close-tab", "Close tab", "Ctrl+W"),
    any("app.reopen-tab", "Reopen closed tab", "Ctrl+Alt+T"),
    any("app.next-tab", "Next tab", "Ctrl+Tab"),
    any("app.previous-tab", "Previous tab", "Ctrl+Shift+Tab"),
    any("app.capture", "Quick capture", CAPTURE),
    any("app.new-window", "New window", "Ctrl+Shift+N"),
    any("app.select-all", "Select all", "Ctrl+A"),
    // The keys themselves come as a paste.
    any("app.paste-as-clones", "Paste as clones", "Ctrl+Shift+V"),
    any("app.writing-mode", "Writing mode", ""),
    any("app.close-side", "Close the side pane", ""),
    any("app.sidebar", "Show or hide the sidebar", "Ctrl+\\"),
    any("app.settings", "Settings", "Ctrl+,"),
    any("app.theme", "Light or dark", ""),
    any("app.larger", "Larger", "Ctrl+="),
    any("app.smaller", "Smaller", "Ctrl+-"),
    any("app.size", "Normal size", "Ctrl+0"),
    any("app.open", "Open a folder…", "Ctrl+O"),
    any("app.save", "Save now", "Ctrl+S"),
    any("app.redo", "Redo", "Ctrl+Shift+Z"),
    any("app.undo", "Undo", "Ctrl+Z"),
];

/// Whether a key pressed is the one an action names.
fn is_pressed(keys: &str, key: K, physical: Option<K>, m: Modifiers) -> bool {
    if keys.is_empty() {
        return false;
    }
    let (mods, name) = keys.strip_suffix("++").map(|m| (m, "+")).or(keys.rsplit_once('+')).unwrap_or(("", keys));
    let Some(want) = K::from_name(name) else { return false };
    let has = |s: &str| mods.split('+').any(|w| w == s);
    // A digit or a sign with Shift comes as its symbol, another on each keyboard.
    (key == want || (physical == Some(want) && !want.name().chars().all(char::is_alphabetic))) && m.command == has("Ctrl") && (!cfg!(target_os = "macos") || (m.ctrl && !m.command) == has("Control")) && m.shift == has("Shift") && m.alt == has("Alt")
}

impl Aleph {
    /// An action of a section turned off in Settings.
    pub fn is_off(&self, id: &str) -> bool {
        match id {
            "go.graph" | "row.show-in-graph" => !self.shown.0,
            "go.map" | "row.show-on-map" => !self.shown.1,
            _ => false,
        }
    }

    /// The keys of an action now, as this computer's keyboard names them.
    pub fn keys_named(&self, id: &str) -> String {
        ACTIONS.iter().find(|a| a.id == id).map_or(String::new(), |a| keys_here(&self.keys_of(a)))
    }

    /// Runs what a key is for; `false` when it is for the text being typed.
    pub fn shortcut(&mut self, key: K, physical: Option<K>, m: Modifiers, ctx: &egui::Context) -> bool {
        if m.alt && !m.command && self.edit.is_none() && matches!(key, K::ArrowLeft | K::ArrowRight) {
            self.step(key == K::ArrowRight);
            return true;
        }
        if m.command && !m.shift && key == K::Y {
            self.undo(true);
            return true;
        }
        if !m.any() && self.edit.is_some() {
            return false;
        }
        // Ctrl+Enter leaves a code block.
        if m.command && !m.shift && !m.alt && key == K::Enter && let Some(row) = self.edit.as_ref().filter(|e| e.part == Part::Text && self.ws.block(e.row.node).is_code()).map(|e| e.row.clone()) {
            self.new_below(&row);
            return true;
        }
        let lines = self.edit.as_ref().is_some_and(|e| e.part == Part::Note || self.ws.block(e.row.node).is_code());
        if lines && !m.command && matches!(key, K::Tab | K::Enter) && !m.alt {
            return false;
        }
        let Some(a) = ACTIONS.iter().find(|a| !self.is_off(a.id) && is_pressed(&self.keys_of(a), key, physical, m)) else { return false };
        if a.row && self.targets().is_empty() {
            return false;
        }
        self.run(a.id, ctx);
        true
    }

    /// The rows an action is about: the chosen ones, the menu's, or the one being edited.
    pub fn targets(&self) -> Vec<Row> {
        if let Some(r) = &self.menu {
            return vec![r.clone()];
        }
        if !self.selected.is_empty() {
            // A row under a chosen one goes with it.
            let mut out: Vec<Row> = vec![];
            let mut inside: Vec<u64> = vec![];
            for r in &self.rows {
                if inside.contains(&r.up) {
                    inside.push(r.uid);
                } else if self.selected.contains(&r.uid) {
                    inside.push(r.uid);
                    out.push(r.clone());
                }
            }
            return out;
        }
        if let Some(e) = &self.edit {
            return vec![e.row.clone()];
        }
        vec![]
    }

    /// Those of the rows whose place is this list's to change, and the caret when it is in one.
    fn movable(&self) -> Option<(Vec<Row>, Option<usize>)> {
        let rows = self.targets();
        let caret = self.edit.as_ref().filter(|e| rows.len() == 1 && e.row.uid == rows[0].uid).map(|e| (e.part, e.line.caret));
        if rows.is_empty() || rows.iter().any(|r| r.found || r.depth == usize::MAX) || caret.is_some_and(|c| c.0 != Part::Text) {
            return None;
        }
        Some((rows, caret.map(|c| c.1)))
    }

    fn moved(&mut self, rows: &[(u64, Key)], caret: Option<usize>) {
        self.done(None);
        let uids: Vec<u64> = rows.iter().map(|(up, k)| self.uid(*up, *k)).collect();
        if let (Some(c), Some(uid)) = (caret, uids.first()) {
            return self.edit_new(*uid, c);
        }
        self.edit = None;
        self.rows = self.rows_of_page();
        if !self.selected.is_empty() {
            self.selected = uids;
        }
    }

    fn indent(&mut self) {
        let Some((rows, caret)) = self.movable() else { return };
        let first = &rows[0];
        let Some(i) = self.rows.iter().position(|r| r.uid == first.uid) else { return };
        let Some(above) = self.rows[..i].iter().rev().take_while(|r| r.depth >= first.depth).find(|r| r.up == first.up && !r.found).cloned() else { return self.ring(first.uid) };
        let mut out = vec![];
        for r in rows.iter().filter(|r| r.up == first.up) {
            let end = self.ws.node(above.node).children.len();
            if self.ws.move_to(r.key, above.node, end) {
                out.push((above.uid, r.key));
            }
        }
        if !out.is_empty() {
            self.open.insert(above.uid);
            self.moved(&out, caret);
        }
    }

    pub(crate) fn outdent(&mut self) {
        let Some((rows, caret)) = self.movable() else { return };
        let Some(up) = self.row(rows[0].up).filter(|r| !r.found) else { return self.ring(rows[0].uid) };
        let Some((parent, mut at)) = self.ws.place(up.key) else { return };
        let mut out = vec![];
        for r in rows.iter().filter(|r| r.up == up.uid) {
            if self.ws.move_to(r.key, parent, at + 1) {
                at += 1;
                out.push((up.up, r.key));
            }
        }
        if !out.is_empty() {
            self.moved(&out, caret);
        }
    }

    fn shift(&mut self, down: bool) {
        let Some((rows, caret)) = self.movable() else { return };
        let Some((parent, _)) = self.ws.place(rows[0].key) else { return };
        if self.ws.setting(parent, "SORT").is_some() {
            self.ring(rows[0].uid);
            return self.say("This list is sorted, so its rows keep their order. Its View can put it back in the order you gave it.");
        }
        let shown: Vec<Key> = self.ws.rows(parent).collect();
        let at = |k: Key| shown.iter().position(|s| *s == k);
        let places: Vec<usize> = rows.iter().filter_map(|r| at(r.key)).collect();
        let (Some(first), Some(last)) = (places.iter().min(), places.iter().max()) else { return };
        // The one row they go past moves instead, so the chosen ones stay together.
        let Some(other) = (if down { shown.get(last + 1) } else { first.checked_sub(1).and_then(|i| shown.get(i)) }) else { return self.ring(rows[0].uid) };
        let Some((_, to)) = self.ws.place(shown[if down { *first } else { *last }]) else { return };
        if self.ws.move_to(*other, parent, if down { to } else { to + 1 }) {
            let kept: Vec<(u64, Key)> = rows.iter().map(|r| (r.up, r.key)).collect();
            self.moved(&kept, caret);
        }
    }

    /// Takes the rows from where they stand; `whole` takes their nodes from everywhere.
    pub fn delete_rows(&mut self, whole: bool) {
        let rows: Vec<Row> = self.targets().into_iter().filter(|r| whole || !r.found).collect();
        let Some(first) = rows.first() else { return };
        let before = self.beside(first.uid, -1).map(|r| r.uid);
        let after = rows.last().and_then(|l| {
            let i = self.rows.iter().position(|r| r.uid == l.uid)?;
            self.rows[i + 1..].iter().find(|r| r.depth <= l.depth).map(|r| r.uid)
        });
        let editing = self.edit.is_some();
        self.ws.end_typing();
        for r in &rows {
            self.ws.delete(if whole { r.node } else { r.key });
        }
        self.done(None);
        self.edit = None;
        self.selected.clear();
        self.leave_gone();
        self.rows = self.rows_of_page();
        let next = before.and_then(|u| self.row(u)).or_else(|| after.and_then(|u| self.row(u)));
        match next {
            Some(r) if editing => self.edit_row(&r, Part::Text, usize::MAX),
            None if editing => {
                if let Some(k) = self.title_key() {
                    self.edit_row(&self.title_row(k), Part::Title, usize::MAX);
                }
            }
            Some(r) if self.menu.is_none() => self.select(r.uid, false),
            _ => {}
        }
    }

    /// A page whose node went to the Trash isn't stayed on.
    pub fn leave_gone(&mut self) {
        // The draft's own page is in no file, and stays.
        if self.capturing {
            return;
        }
        self.leave_gone_beside();
        if matches!(self.page, Page::Node(k) if self.ws.get(k).is_none() || self.ws.is_trashed(k)) {
            self.page = Page::Node(self.ws.home());
            self.scroll_top = true;
        }
    }

    pub fn select(&mut self, uid: u64, extend: bool) {
        let anchor = if extend { self.anchor.unwrap_or(uid) } else { uid };
        self.anchor = Some(anchor);
        self.head = Some(uid);
        let at = |u: u64| self.rows.iter().position(|r| r.uid == u);
        self.selected = match (at(anchor), at(uid)) {
            (Some(a), Some(b)) => self.rows[a.min(b)..=a.max(b)].iter().map(|r| r.uid).collect(),
            _ => vec![uid],
        };
        self.scroll_to = Some(uid);
    }

    /// Keys while rows are chosen and no text is edited.
    pub fn select_key(&mut self, key: K, m: Modifiers) {
        let Some(head) = self.head else { return };
        match key {
            K::ArrowUp | K::ArrowDown if m.shift => {
                if let Some(r) = self.beside(head, if key == K::ArrowDown { 1 } else { -1 }) {
                    self.select(r.uid, true);
                }
            }
            // The caret goes back to the row the choice began in, or to an end of what the pointer chose.
            K::ArrowUp | K::ArrowDown | K::Enter => {
                let chosen: Vec<Row> = self.rows.iter().filter(|r| self.selected.contains(&r.uid)).cloned().collect();
                let from = self.origin.and_then(|(u, c)| Some((self.row(u)?, c)));
                let end = if key == K::ArrowUp { chosen.first() } else { chosen.last() };
                if let Some((r, caret)) = from.or_else(|| Some((end?.clone(), usize::MAX))) {
                    self.selected.clear();
                    self.edit_row(&r, Part::Text, caret);
                }
            }
            K::Backspace | K::Delete => self.delete_rows(false),
            K::Escape => self.selected.clear(),
            _ => {}
        }
    }

    /// Chooses more: the rows beside, then the row above them, then the rows
    /// beside that, up to every row of the page. A row brings its branch.
    pub fn widen(&mut self) {
        let from = self.targets();
        self.edit = None;
        self.rows = self.rows_of_page();
        let Some(first) = from.iter().min_by_key(|r| r.depth) else {
            self.selected = self.rows.iter().map(|r| r.uid).collect();
            (self.anchor, self.head) = (self.selected.first().copied(), self.selected.last().copied());
            return;
        };
        let beside: Vec<u64> = match self.row(first.uid) {
            Some(_) => self.rows.iter().filter(|r| r.up == first.up).map(|r| r.uid).collect(),
            // From the title: every row of the page.
            None => self.rows.iter().filter(|r| r.depth == 0).map(|r| r.uid).collect(),
        };
        let had = !self.selected.is_empty() && beside.iter().all(|u| self.selected.contains(u));
        let mut chosen = match self.row(first.up) {
            Some(up) if had => vec![up.uid],
            _ => beside,
        };
        for r in &self.rows {
            if chosen.contains(&r.up) && !chosen.contains(&r.uid) {
                chosen.push(r.uid);
            }
        }
        let ends: Vec<u64> = self.rows.iter().filter(|r| chosen.contains(&r.uid)).map(|r| r.uid).collect();
        (self.anchor, self.head) = (ends.first().copied(), ends.last().copied());
        self.selected = ends;
    }

    /// Writes a node to a file chosen in the system's dialog.
    fn export(&mut self, key: Key, word: bool) {
        let doc = self.ws.document(key);
        let (kind, ext) = if word { ("Word document", "docx") } else { ("Markdown", "md") };
        let name = format!("{}.{ext}", aleph_core::export::file_name(&doc.title));
        let Some(to) = rfd::FileDialog::new().set_title(format!("Export as {kind}")).set_file_name(name).add_filter(kind, &[ext]).save_file() else { return };
        let bytes = if word { doc.word() } else { Ok(doc.markdown().into_bytes()) };
        match bytes.and_then(|b| std::fs::write(&to, b)) {
            Ok(()) => self.say(&format!("Exported to {}.", to.display())),
            Err(e) => self.say(&format!("The page couldn't be exported: {e}")),
        }
    }

    /// What a row can do, for its menu and for `/`.
    pub fn row_actions(&self, r: &Row) -> Vec<&'static Action> {
        let ws = &self.ws;
        let b = ws.block(r.node);
        let pinned = ws.is_pinned(r.node);
        let fits = |id: &str| match id {
            "row.pin" => !pinned,
            "row.unpin" => pinned,
            "row.turn-into-code" => !b.is_code(),
            "row.turn-into-search" => !b.is_search(),
            "row.turn-into-formula" => b.kind.as_deref() != Some("formula"),
            "row.turn-into-text" => b.kind.is_some(),
            "row.language" => b.is_code(),
            "row.show-on-map" => ws.setting(r.node, "GEO").is_some(),
            "row.toggle" | "row.expand" | "row.collapse" => false,
            "row.open-to-side" => !self.at_side,
            "row.open-in-main-view" => self.at_side,
            "row.repeat" => self.last.is_some(),
            "row.preview" => !crate::web::links(&b.content).is_empty(),
            "row.keep-page" => self.web_here(r).is_some(),
            "row.open-kept" => self.web_here(r).is_some_and(|u| !ws.kept_pages(&u).is_empty()),
            "row.icon" => self.takes_icon(r.node),
            "row.connect" => !self.ws.is_file(r.node),
            "row.build-again" => self.ws.built_row(r.node).is_some_and(|b| b.stopped),
            "row.link-label" => self.link_here(r).is_some(),
            "row.link-address" => self.link_here(r).is_some_and(|(_, _, t)| matches!(t, Target::Web(_))),
            "row.move-to" | "row.duplicate" | "row.wrap" | "row.indent" | "row.outdent" | "row.move-up" | "row.move-down" => !r.found,
            "row.delete-instance" => !r.found && r.key != r.node,
            "row.unwrap" => !r.found && ws.rows(r.node).next().is_some(),
            _ => true,
        };
        ACTIONS.iter().filter(|a| a.row && fits(a.id) && Self::fits_the_tree(r, a.id) && (!self.capturing || crate::capture::OFFERS.contains(&a.id))).collect()
    }

    /// A tag, a day, a file and a picture have none of their own.
    pub fn takes_icon(&self, k: Key) -> bool {
        matches!(self.page_of(k), Page::Node(_)) && !self.ws.is_file(k) && !self.ws.block(k).content.starts_with("[[file:")
    }

    /// The link the menu was opened on, or the one the caret stands beside: its place, label and target.
    pub fn link_here(&self, r: &Row) -> Option<(usize, String, Target)> {
        let line = self.line_of(r.node, Part::Text);
        let at = self.on_link.or_else(|| {
            let e = self.edit.as_ref().filter(|e| e.row.uid == r.uid && e.part == Part::Text)?;
            let near = [e.line.selection().start, e.line.caret, e.line.caret.wrapping_sub(1)];
            near.into_iter().find(|i| line.atoms().get(*i).is_some_and(Atom::is_pill))
        })?;
        match line.atoms().get(at) {
            Some(Atom::Pill { label, target, .. }) => Some((at, label.clone(), target.clone())),
            _ => None,
        }
    }

    /// The web address the menu was opened on, or the row's first.
    fn web_here(&self, r: &Row) -> Option<String> {
        match self.link_here(r) {
            Some((_, _, Target::Web(u))) => Some(u),
            _ => crate::web::links(&self.ws.block(r.node).content).into_iter().next(),
        }
    }

    /// Puts nodes last on a day, those that aren't there yet; how many.
    pub fn bring_back(&mut self, nodes: &[Key], day: chrono::NaiveDate) -> usize {
        let to = self.ws.ensure_day(day);
        let there = |ws: &aleph_core::Workspace, k: Key| ws.node(to).children.iter().any(|c| ws.shown(*c) == k);
        nodes.iter().filter(|k| !there(&self.ws, **k) && self.ws.place_also(**k, to, usize::MAX).is_some()).count()
    }

    /// Does again to these rows what was done last: a tag, a move, a day or a value.
    fn repeat(&mut self, rows: &[Row]) {
        let Some(last) = self.last.clone() else { return self.ring(rows[0].uid) };
        let nodes: Vec<Key> = rows.iter().map(|r| r.node).collect();
        let changed = match &last {
            Last::Tag(tag, on) => {
                let to: Vec<Key> = nodes.into_iter().filter(|k| self.ws.block(*k).tags.contains(tag) != *on).collect();
                for k in &to {
                    if *on { self.ws.add_tag(*k, tag) } else { self.ws.remove_tag(*k, tag) }
                }
                to.len()
            }
            Last::Move(id) => match self.ws.find(id).filter(|k| !self.ws.is_trashed(*k)) {
                Some(to) => {
                    let from: Vec<Key> = rows.iter().filter(|r| !r.found && self.ws.node(r.key).parent != Some(to)).map(|r| r.key).collect();
                    from.into_iter().filter(|k| self.ws.move_to(*k, to, usize::MAX)).count()
                }
                None => 0,
            },
            Last::Day(day) => self.bring_back(&nodes, *day),
            Last::Field(field, held) => {
                let name = self.ws.definition(field).map(|d| d.name).unwrap_or_default();
                let is = |ws: &aleph_core::Workspace, k: Key| ws.own_fields(k).into_iter().any(|f| (f.def.as_ref() == Some(field) || f.name == name) && f.values == *held);
                let to: Vec<Key> = nodes.into_iter().filter(|k| !is(&self.ws, *k)).collect();
                to.iter().for_each(|k| self.ws.set_field(*k, field, held));
                to.len()
            }
        };
        if changed == 0 {
            return self.ring(rows[0].uid);
        }
        self.done(None);
        self.refresh();
    }

    fn wrap(&mut self, rows: &[Row]) {
        let Some((parent, at)) = self.ws.place(rows[0].key) else { return };
        let over = self.ws.insert(parent, at, "");
        for r in rows {
            self.ws.move_to(r.key, over, usize::MAX);
        }
        self.done(None);
        let uid = self.uid(rows[0].up, over);
        self.open.insert(uid);
        self.selected.clear();
        self.edit_new(uid, 0);
    }

    fn unwrap(&mut self, row: &Row) {
        let Some((parent, at)) = self.ws.place(row.key).filter(|_| row.key == row.node) else { return };
        for (i, k) in self.ws.rows(row.key).collect::<Vec<_>>().into_iter().enumerate() {
            self.ws.move_to(k, parent, at + 1 + i);
        }
        self.ws.delete(row.key);
        self.done(None);
        self.edit = None;
        self.selected.clear();
    }

    /// Opens or closes every row that is as deep as the deepest ones open.
    fn level(&mut self, more: bool) {
        let deepest = self.rows.iter().filter(|r| self.open.contains(&r.uid)).map(|r| r.depth).max();
        let depth = match (more, deepest) {
            (true, d) => d.map_or(0, |d| d + 1),
            (false, Some(d)) => d,
            (false, None) => return,
        };
        let rows: Vec<Row> = self.rows.iter().filter(|r| r.depth == depth).cloned().collect();
        for r in rows {
            if more && self.has_rows(r.node) { self.open.insert(r.uid) } else { self.open.remove(&r.uid) };
        }
    }

    pub fn run(&mut self, id: &str, ctx: &egui::Context) {
        if self.capturing && !self.capture_runs(id) {
            return;
        }
        let rows = self.targets();
        let one = rows.first().cloned();
        self.ws.end_typing();
        match (id, one) {
            ("row.open", Some(r)) => self.go_node(r.node),
            ("row.open-in-new-tab", Some(r)) => self.new_tab(self.page_of(r.node)),
            ("row.open-to-side", Some(r)) => self.open_to_side(self.page_of(r.node)),
            ("row.open-in-main-view", Some(r)) => self.open_in_main(self.page_of(r.node)),
            ("row.add-tag", Some(_)) => self.ask(Ask::Tag(rows.iter().map(|r| r.node).collect())),
            ("row.add-field", Some(r)) => self.ask(Ask::Field(r.node)),
            ("row.checkbox", Some(_)) => {
                // None, to do, done, and none again; of several, the least done leads.
                let states: Vec<_> = rows.iter().map(|r| self.ws.block(r.node).task).collect();
                let next = if states.contains(&None) { Some(Task::Todo) } else if states.contains(&Some(Task::Todo)) { Some(Task::Done) } else { None };
                for (r, had) in rows.iter().zip(states) {
                    if had.is_none() || next != Some(Task::Todo) {
                        self.ws.set_box(r.node, next);
                    }
                }
                self.done(None);
            }
            ("row.note", Some(r)) => {
                let on_note = self.edit.as_ref().is_some_and(|e| e.part == Part::Note);
                self.selected.clear();
                self.edit_row(&r, if on_note { Part::Text } else { Part::Note }, usize::MAX);
            }
            ("row.view", Some(r)) => self.ask(Ask::View(r.node)),
            ("row.move-to", Some(_)) => self.ask(Ask::Move(rows.iter().filter(|r| !r.found).map(|r| r.key).collect())),
            ("row.place-in", Some(_)) => self.ask(Ask::Place(rows.iter().map(|r| r.node).collect())),
            ("row.duplicate", Some(_)) => {
                // The copies of rows that stand together go after the last of them.
                let mut last = None;
                let own: Vec<&Row> = rows.iter().filter(|r| !r.found).collect();
                let runs: Vec<Vec<Key>> = own.chunk_by(|a, b| matches!((self.ws.place(a.key), self.ws.place(b.key)), (Some(a), Some(b)) if a.0 == b.0 && a.1 + 1 == b.1)).map(|run| run.iter().map(|r| r.key).collect()).collect();
                for run in runs {
                    let Some(mut after) = run.last().copied() else { continue };
                    for key in run {
                        let up = own.iter().find(|r| r.key == key).map_or(0, |r| r.up);
                        if let (Some(new), Some((parent, at))) = (self.ws.duplicate(key), self.ws.place(after)) {
                            // The copy itself may stand between the row and where it goes.
                            let at = self.ws.place(after).map_or(at, |p| p.1);
                            self.ws.move_to(new, parent, at + 1);
                            after = new;
                            last = Some((up, new));
                        }
                    }
                }
                self.done(None);
                if let Some((up, new)) = last {
                    if self.edit.is_some() { self.edit_new(self.uid(up, new), usize::MAX) } else { self.refresh() }
                }
            }
            ("row.icon", Some(r)) => self.ask(Ask::Icon(r.node)),
            ("row.connect", Some(r)) => self.ask(Ask::Connect(r.node)),
            ("row.build-again", Some(r)) => {
                self.ws.build_again(r.node);
                self.done(None);
                self.refresh();
            }
            ("page.icon", _) => match self.page_node().filter(|k| self.takes_icon(*k)) {
                Some(k) => self.ask(Ask::Icon(k)),
                None => self.say("This page has no icon."),
            },
            ("page.connect", _) => {
                let on = if let Page::Day(d) = self.page { self.ws.day(d) } else { self.title_key() };
                match on {
                    Some(k) => self.ask(Ask::Connect(k)),
                    None => self.say("This page is no node to connect."),
                }
            }
            ("row.link-label" | "row.link-address", Some(r)) => {
                if let Some((at, label, target)) = self.link_here(&r) {
                    let address = id == "row.link-address";
                    self.ask(Ask::Relink(r.node, at, address));
                    if let (Some(a), Some(text)) = (&mut self.asking, if address { if let Target::Web(w) = target { Some(w) } else { None } } else { Some(label) }) {
                        a.query = text;
                    }
                }
            }
            ("row.keep-page", Some(r)) => {
                if let Some(url) = self.web_here(&r) {
                    self.ask(Ask::Keep(url));
                }
            }
            ("row.open-kept", Some(r)) => {
                if let Some(k) = self.web_here(&r).and_then(|u| self.ws.kept_pages(&u).first().copied()) {
                    self.go(Page::Node(k));
                }
            }
            ("row.preview", Some(r)) => self.toggle_previews(&r, ctx),
            ("row.other-names", Some(r)) => self.ask(Ask::Names(r.node)),
            ("row.attach-file", Some(r)) => {
                if let Some(paths) = rfd::FileDialog::new().set_title("Attach files").pick_files() {
                    self.attach(Some(&r), &paths);
                }
            }
            ("row.pin" | "row.unpin", Some(r)) => {
                self.ws.toggle_pin(r.node);
                self.done(None);
            }
            ("row.turn-into-code" | "row.turn-into-search" | "row.turn-into-formula" | "row.turn-into-text", Some(_)) => {
                let kind = match id {
                    "row.turn-into-code" => Some("code"),
                    "row.turn-into-search" => Some("search"),
                    "row.turn-into-formula" => Some("formula"),
                    _ => None,
                };
                for r in &rows {
                    let b = self.ws.block(r.node).clone();
                    self.ws.turn_into(r.node, kind);
                    // Code turned to text is a row a line.
                    if b.is_code() && kind.is_none() {
                        self.ws.set_note(r.node, &b.note);
                        let lines = aleph_core::clip::plain_lines(&b.content, true);
                        self.ws.set_text(r.node, &aleph_core::inline::from_text(&lines[0]));
                        if let Some((parent, at)) = self.ws.place(r.key) {
                            for (i, l) in lines.iter().enumerate().skip(1) {
                                self.ws.insert(parent, at + i, &aleph_core::inline::from_text(l));
                            }
                        }
                    }
                }
                self.done(None);
                self.refresh();
            }
            ("row.language", Some(r)) => self.ask(Ask::Language(r.node)),
            ("row.history", Some(r)) => self.open_history(r.node),
            ("page.history", _) => match self.page_node() {
                Some(k) => self.open_history(k),
                None => self.say("This page has no history of its own."),
            },
            ("row.show-in-graph", Some(r)) => self.show_in_graph(r.node),
            ("row.show-on-map", Some(r)) => self.show_on_map(r.node),
            ("go.map", _) => self.go(Page::Map),
            ("row.copy-link", Some(r)) => {
                let link = self.ws.link_to(r.node);
                self.done(None);
                ctx.copy_text(link);
                self.say("The link is copied. Paste it in any row.");
            }
            ("row.copy-markdown", Some(r)) => ctx.copy_text(self.ws.as_markdown(r.node)),
            ("row.wrap", Some(r)) if !r.found => self.wrap(&rows),
            ("row.unwrap", Some(r)) if !r.found => self.unwrap(&r),
            ("row.indent", _) => self.indent(),
            ("row.outdent", _) => self.outdent(),
            ("row.move-up", _) => self.shift(false),
            ("row.move-down", _) => self.shift(true),
            ("row.new-child", Some(r)) => {
                let new = self.ws.insert(r.node, 0, "");
                self.open.insert(r.uid);
                self.done(None);
                self.selected.clear();
                self.edit_new(self.uid(r.uid, new), 0);
            }
            ("row.expand", _) => self.open.extend(rows.iter().map(|r| r.uid)),
            ("row.collapse", _) => self.open.retain(|u| !rows.iter().any(|r| r.uid == *u)),
            ("row.toggle", _) => rows.iter().for_each(|r| self.toggle(r.uid)),
            ("row.delete-instance", _) => self.delete_rows(false),
            ("row.delete", _) => self.delete_rows(true),
            ("outline.expand-level", _) => self.level(true),
            ("outline.collapse-level", _) => self.level(false),
            ("outline.collapse-all", _) => self.open.clear(),
            ("text.link", _) => {
                let bare = self.edit.as_ref().is_none_or(|e| e.line.selection().is_empty());
                if bare { self.say("Choose the words to link first.") } else { self.ask(Ask::Link) }
            }
            ("text.search", _) => {
                let words = self.edit.as_ref().map(|e| e.line.selected_text()).unwrap_or_default();
                self.ask(Ask::Find);
                if let Some(a) = &mut self.asking {
                    a.query = words.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            (_, _) if id.starts_with("text.") => self.style(id),
            ("row.bring-back", Some(_)) => self.ask(Ask::Day(rows.iter().map(|r| r.node).collect())),
            ("row.repeat", Some(_)) => self.repeat(&rows),
            ("outline.collapse-others", one) => {
                // The caret's row, those over it and those under it stay as they are.
                let mut keep: Vec<u64> = vec![];
                let mut at = one.map(|r| r.uid);
                while let Some(u) = at {
                    keep.push(u);
                    at = self.row(u).map(|r| r.up).filter(|u| !keep.contains(u));
                }
                let own = keep.first().copied();
                let mut under: Vec<u64> = own.into_iter().collect();
                for r in &self.rows {
                    if under.contains(&r.up) {
                        under.push(r.uid);
                    }
                }
                self.open.retain(|u| keep.contains(u) || under.contains(u));
            }
            ("app.close-side", _) => self.close_side(),
            ("app.new-window", _) => {
                self.save();
                let dir = self.ws.dir.clone();
                match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(dir).spawn()) {
                    Ok(mut window) => drop(std::thread::spawn(move || window.wait())),
                    Err(e) => self.say(&format!("A new window couldn’t be opened: {e}")),
                }
            }
            ("app.select-all", _) => self.choose_more(),
            ("app.paste-as-clones", _) => self.say(&format!("Copy rows, then press {} where they should also stand.", keys_here("Ctrl+Shift+V"))),
            ("app.writing-mode", _) => {
                self.writing = !self.writing && !matches!(self.page, Page::Graph | Page::Map);
            }
            ("page.view", _) => match self.page_node() {
                Some(k) => self.ask(Ask::View(k)),
                None => self.say("This page has no view of its own."),
            },
            ("page.export-markdown" | "page.export-word", _) => {
                self.end_edit();
                match self.page_node() {
                    Some(k) => self.export(k, id == "page.export-word"),
                    None => self.say("This page is no node to export."),
                }
            }
            ("page.markdown", _) => {
                if let Some(k) = self.page_node() {
                    ctx.copy_text(self.ws.as_markdown(k));
                    self.say("The page is copied as Markdown.");
                }
            }
            ("go.today", _) => self.go(Page::Day(dates::today())),
            ("go.calendar", _) => self.go(Page::Calendar),
            ("go.home", _) => self.go(Page::Node(self.ws.home())),
            ("go.graph", _) => self.go(Page::Graph),
            ("go.library", _) => self.go(Page::Library),
            ("go.tags", _) => self.go(Page::Tags),
            ("go.properties", _) => self.go(Page::Fields),
            ("go.trash", _) => self.go(Page::Trash),
            ("go.random", _) => {
                let all: Vec<Key> = self.ws.keys().filter(|k| aleph_core::search::is_listed(&self.ws, *k) && !self.ws.title(*k).is_empty()).collect();
                let at = ctx.input(|i| (i.time * 1000.0) as usize).wrapping_mul(2_654_435_761);
                if let Some(k) = all.get(at % all.len().max(1)) {
                    self.go_node(*k);
                }
            }
            ("go.back", _) => self.step(false),
            ("go.forward", _) => self.step(true),
            ("go.up-level", _) => {
                if let Page::Node(k) = self.page {
                    let up = self.ws.path_to(k).pop();
                    match up {
                        Some(p) if !self.ws.is_file(p) || p == self.ws.home() => self.go_node(p),
                        Some(_) => self.go(Page::Library),
                        None => {}
                    }
                }
            }
            ("go.first-row" | "go.last-row", _) => {
                let r = if id == "go.first-row" { self.rows.first() } else { self.rows.last() };
                if let Some(r) = r.cloned() {
                    self.edit_row(&r, Part::Text, usize::MAX);
                }
            }
            ("app.palette" | "go.search", _) => self.ask(Ask::Find),
            ("app.new-tab", _) => self.new_tab(Page::Node(self.ws.home())),
            ("app.close-tab", _) if self.at_side => self.close_side(),
            ("app.close-tab", _) => self.close_tab(self.tab),
            ("app.reopen-tab", _) => {
                if let Some(p) = self.closed.pop() {
                    self.new_tab(p);
                }
            }
            ("app.next-tab", _) => self.to_tab((self.tab + 1) % self.tabs.len()),
            ("app.previous-tab", _) => self.to_tab((self.tab + self.tabs.len() - 1) % self.tabs.len()),
            ("app.sidebar", _) => self.sidebar_shut = !self.sidebar_shut,
            ("app.settings", _) if self.pane.is_some() => self.pane = None,
            ("app.settings", _) => self.open_settings(crate::settings::Section::Workspace),
            ("app.theme", _) => {
                self.set_dark(!self.theme.dark, ctx);
                self.keep_settings();
            }
            ("app.larger" | "app.smaller" | "app.size", _) => {
                self.zoom = match id {
                    "app.larger" => (self.zoom + 0.1).min(3.0),
                    "app.smaller" => (self.zoom - 0.1).max(0.5),
                    _ => 1.0,
                };
                self.apply_look(ctx);
                self.keep_settings();
            }
            ("app.open", _) => self.choose_folder(ctx),
            ("app.capture", _) => self.open_capture(),
            ("app.save", _) => self.save(),
            ("app.undo", _) => self.undo(false),
            ("app.redo", _) => self.undo(true),
            _ => {}
        }
        self.menu = None;
        self.on_link = None;
    }
}
