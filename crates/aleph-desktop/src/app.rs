//! The window: which page is open, the row being edited, and what a key does.
//! Drawing is in `outline.rs`, `chrome.rs` and `graph.rs`.

use crate::ask::Asking;
use crate::graph::Graph;
use crate::meaning::{Index, Job, Said};
use crate::text::Written;
use crate::theme::{self, Theme};
use aleph_core::doc::{Saved, Watch};
use aleph_core::inline::Target;
use aleph_core::line::{Atom, Line};
use aleph_core::org::Task;
use aleph_core::{Key, Workspace, dates, formula, search};
use chrono::NaiveDate;
use eframe::egui::{self, Event, ImeEvent, Key as K, Modifiers, Pos2};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Node(Key),
    Calendar,
    Day(NaiveDate),
    Library,
    Tags,
    Tag(String),
    /// The fields: Aleph's Properties.
    Fields,
    Trash,
    Graph,
    Map,
}

/// A row on screen. A node may stand in several places, so a row is known by
/// the way to it (`uid`), not by its node.
#[derive(Clone, Debug)]
pub struct Row {
    pub uid: u64,
    /// The heading in the outline: a placement line, or the node itself.
    pub key: Key,
    /// The node it shows, whose text and rows it holds.
    pub node: Key,
    pub depth: usize,
    /// The row above it in the tree.
    pub up: u64,
    /// Shown because it was found, so where it stands isn't this list's to change.
    pub found: bool,
    /// In a list laid out as a document: no bullet, and a row with rows is a heading.
    pub doc: bool,
    /// What its list's view shows beside it.
    pub beside: String,
}

/// A page kept open beside others, with its own way back.
#[derive(Clone)]
pub struct Tab {
    pub page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Text,
    Note,
    Title,
}

pub struct Edit {
    pub row: Row,
    pub part: Part,
    pub line: Line,
    pub preedit: String,
    /// Where across the line the caret goes up and down.
    pub goal: Option<f32>,
    /// The caret comes in from the row above or below, at `goal`.
    pub enter: Option<Side>,
    pub scroll: bool,
    pub laid: Option<Written>,
    /// The chosen line of the list `@` and `#` open, and whether Esc shut it.
    pub pick: usize,
    pub shut: bool,
    pub since: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Top,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    Node(Key),
    Day(NaiveDate),
    NewPage(String),
    Tag(String),
    /// A property, for a formula to read.
    Field(Key),
    /// A function's name and what it does.
    Call(&'static str, &'static str),
}

pub struct Aleph {
    pub ws: Workspace,
    pub theme: Theme,
    pub page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    pub open: HashSet<u64>,
    pub edit: Option<Edit>,
    /// The rows of the last frame, in the order they stand.
    pub rows: Vec<Row>,
    pub heights: HashMap<(u64, u32), f32>,
    pub drag: Option<Row>,
    pub asking: Option<Asking>,
    /// Where the next list to pick from opens, and that it opened this frame.
    pub asking_at: Option<Pos2>,
    pub asked_now: bool,
    /// The row whose menu is open.
    pub menu: Option<Row>,
    /// Rows chosen, by `uid`, and the two ends of a run of them.
    pub selected: Vec<u64>,
    pub anchor: Option<u64>,
    pub head: Option<u64>,
    pub scroll_to: Option<u64>,
    /// The tab chosen in a list laid out as tabs, by the list.
    pub chosen: HashMap<u64, u64>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub closed: Vec<Page>,
    pub sidebar_shut: bool,
    pub images: HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// Where the look and the last folder are kept; a test keeps none.
    pub settings: Option<PathBuf>,
    pub graph_on: Option<Key>,
    pub graph_shows: crate::graph::Shows,
    pub graph_find: String,
    pub map: crate::map::Map,
    /// The index by meaning, when the program has a place to keep one.
    pub index: Option<Index>,
    /// The nodes nearest a page, by its id; empty while it is asked.
    pub near: HashMap<String, Vec<(Key, f32)>>,
    /// How far a pass over every node, to find what changed, has come.
    sweep: Option<Vec<Key>>,
    pub reading: usize,
    seen: Vec<String>,
    near_asked: HashSet<String>,
    index_data: Option<PathBuf>,
    pub history: Option<aleph_core::history::History>,
    pub history_data: Option<PathBuf>,
    /// When the first and the last save that no version holds yet were.
    pub unkept: Option<(f64, f64)>,
    pub past: Option<crate::past::Past>,
    /// The page being drawn is a version's, to look at only.
    pub looking: bool,
    /// The node a click in a version led to, by its id.
    pub went: Option<String>,
    pub graph: Option<Graph>,
    pub caret_at: Option<Pos2>,
    pub notice: Option<(String, f64)>,
    pub scroll_top: bool,
    changed_at: Option<f64>,
    now: f64,
    watch: Arc<Mutex<Watch>>,
    outside: Arc<AtomicBool>,
}

impl Aleph {
    pub fn new(ctx: &egui::Context, ws: Workspace, dark: bool) -> Self {
        theme::install_fonts(ctx);
        let theme = Theme::new(dark);
        theme.apply(ctx);
        let watch = Arc::new(Mutex::new(ws.watch()));
        let outside = Arc::new(AtomicBool::new(false));
        // Another program's edit shows here within two seconds. The thread ends with the window.
        let (w, o, c) = (Arc::downgrade(&watch), outside.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Some(w) = w.upgrade() else { return };
                if w.lock().is_ok_and(|w| w.changed()) {
                    o.store(true, Ordering::Relaxed);
                    c.request_repaint();
                }
            }
        });
        let page = Page::Node(ws.home());
        Self {
            ws,
            theme,
            page: page.clone(),
            back: vec![],
            forward: vec![],
            open: HashSet::new(),
            edit: None,
            rows: vec![],
            heights: HashMap::new(),
            drag: None,
            asking: None,
            asking_at: None,
            asked_now: false,
            menu: None,
            selected: vec![],
            anchor: None,
            head: None,
            scroll_to: None,
            chosen: HashMap::new(),
            tabs: vec![Tab { page, back: vec![], forward: vec![] }],
            tab: 0,
            closed: vec![],
            sidebar_shut: false,
            images: HashMap::new(),
            settings: None,
            graph_on: None,
            graph_shows: Default::default(),
            graph_find: String::new(),
            map: Default::default(),
            index: None,
            near: HashMap::new(),
            sweep: None,
            reading: 0,
            seen: vec![],
            near_asked: HashSet::new(),
            index_data: None,
            history: None,
            history_data: None,
            unkept: None,
            past: None,
            looking: false,
            went: None,
            graph: None,
            caret_at: None,
            notice: None,
            scroll_top: false,
            changed_at: None,
            now: 0.0,
            watch,
            outside,
        }
    }

    pub fn uid(&self, up: u64, key: Key) -> u64 {
        let mut h = DefaultHasher::new();
        up.hash(&mut h);
        // By the node it shows: a row keeps its name when the Library files its node.
        let node = self.ws.shown(key);
        match self.ws.id(node) {
            Some(id) => id.hash(&mut h),
            None => node.hash(&mut h),
        }
        h.finish()
    }

    // --- pages ---------------------------------------------------------------------

    pub fn go(&mut self, page: Page) {
        self.end_edit();
        self.past = None;
        if page == self.page {
            return;
        }
        self.back.push(std::mem::replace(&mut self.page, page));
        self.forward.clear();
        self.arrive();
    }

    fn arrive(&mut self) {
        self.map_stale();
        self.past = None;
        self.graph = None;
        self.scroll_top = true;
        self.selected.clear();
        self.menu = None;
    }

    pub fn page_of(&self, key: Key) -> Page {
        let key = self.ws.shown(key);
        match dates::read_day(&self.ws.block(key).content) {
            Some(d) if self.ws.day(d) == Some(key) => Page::Day(d),
            _ if self.ws.root("tags.org").is_some_and(|r| self.ws.node(key).parent == Some(r)) => Page::Tag(self.ws.block(key).content.clone()),
            _ => Page::Node(key),
        }
    }

    /// The node whose list the page is.
    pub fn page_node(&self) -> Option<Key> {
        match &self.page {
            Page::Node(k) => Some(*k),
            Page::Day(d) => self.ws.day(*d),
            Page::Tag(t) => self.ws.tag_node(t),
            _ => None,
        }
    }

    // --- tabs -----------------------------------------------------------------------

    fn park(&mut self) {
        self.end_edit();
        self.tabs[self.tab] = Tab { page: self.page.clone(), back: std::mem::take(&mut self.back), forward: std::mem::take(&mut self.forward) };
    }

    fn unpark(&mut self) {
        let t = self.tabs[self.tab].clone();
        (self.page, self.back, self.forward) = (t.page, t.back, t.forward);
        self.arrive();
        self.leave_gone();
    }

    pub fn new_tab(&mut self, page: Page) {
        self.park();
        self.tab += 1;
        self.tabs.insert(self.tab, Tab { page, back: vec![], forward: vec![] });
        self.unpark();
    }

    pub fn to_tab(&mut self, i: usize) {
        if i != self.tab && i < self.tabs.len() {
            self.park();
            self.tab = i;
            self.unpark();
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if self.tabs.len() < 2 {
            return;
        }
        self.park();
        self.closed.push(self.tabs.remove(i).page);
        if i < self.tab || self.tab == self.tabs.len() {
            self.tab -= 1;
        }
        self.unpark();
    }

    /// Every tab but the open one forgets pages named by rows that are no more.
    fn forget_tabs(&mut self) {
        self.tabs = vec![Tab { page: self.page.clone(), back: vec![], forward: vec![] }];
        self.tab = 0;
        self.closed.clear();
        self.selected.clear();
        self.menu = None;
        self.asking = None;
    }

    // --- what is kept between runs ------------------------------------------------------

    pub fn keep_settings(&self, ctx: &egui::Context) {
        let Some(path) = &self.settings else { return };
        let zoom = (f64::from(ctx.zoom_factor()) * 100.0).round() / 100.0;
        let text = serde_json::json!({ "dark": self.theme.dark, "zoom": zoom, "folder": self.ws.dir }).to_string();
        // Losing them costs a click, so a disk that is full or read-only stops nothing.
        let _ = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, text));
    }

    /// A node's own page: a day's is the Calendar's, a tag's its list.
    pub fn go_node(&mut self, key: Key) {
        let page = self.page_of(key);
        self.go(page);
    }

    pub fn can_step(&self, forward: bool) -> bool {
        !(if forward { &self.forward } else { &self.back }).is_empty()
    }

    pub fn step(&mut self, forward: bool) {
        self.end_edit();
        let (from, to) = if forward { (&mut self.forward, &mut self.back) } else { (&mut self.back, &mut self.forward) };
        while let Some(page) = from.pop() {
            if matches!(page, Page::Node(k) if self.ws.get(k).is_none()) {
                continue;
            }
            to.push(std::mem::replace(&mut self.page, page));
            self.arrive();
            return;
        }
    }

    pub fn follow(&mut self, target: &Target, ctx: &egui::Context) {
        match target {
            Target::Node(id) => match self.ws.find(id) {
                Some(key) => self.go_node(key),
                None => self.say("That node isn't in this workspace."),
            },
            Target::Web(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Target::File(path) => {
                let at = self.ws.dir.join(path);
                if !at.exists() {
                    self.say(&format!("There is no file {path} in this workspace."));
                } else if let Err(e) = open::that_detached(&at) {
                    self.say(&format!("{path} couldn't be opened: {e}"));
                }
            }
        }
    }

    pub fn say(&mut self, text: &str) {
        self.notice = Some((text.to_string(), self.now + 6.0));
    }

    pub fn set_dark(&mut self, dark: bool, ctx: &egui::Context) {
        self.theme = Theme::new(dark);
        self.theme.apply(ctx);
    }

    // --- the files -------------------------------------------------------------------

    pub fn save(&mut self) {
        self.changed_at = None;
        match self.ws.save() {
            Ok(Saved { conflicts, .. }) => {
                self.saved_at(self.now);
                self.seen.clear();
                self.sweep = self.index.is_some().then(|| self.ws.keys().collect());
                if let Ok(mut w) = self.watch.lock() {
                    *w = self.ws.watch();
                }
                if let Some((path, aside)) = conflicts.first() {
                    let text = format!("{path} was changed by another program. Your version is in “{aside}”.");
                    self.reload();
                    self.say(&text);
                }
            }
            Err(e) => {
                self.say(&format!("The save failed: {e}. Your changes are still here, and it will be tried again."));
                self.changed_at = Some(self.now + 5.0);
            }
        }
    }

    /// Reads the folder again, keeping the page and the open rows by their ids.
    fn reload(&mut self) {
        let dir = self.ws.dir.clone();
        let id = match self.page {
            Page::Node(k) if k != self.ws.home() => self.ws.id(k).map(str::to_string),
            _ => None,
        };
        let row = self.edit.as_ref().map(|e| (e.row.uid, e.part, e.line.clone()));
        self.keep_version("aleph");
        match Workspace::open(&dir) {
            Ok(ws) => self.ws = ws,
            Err(e) => return self.say(&format!("The folder couldn't be read again: {e}")),
        }
        self.keep_version("outside");
        if let Page::Node(_) = self.page {
            self.page = Page::Node(id.and_then(|id| self.ws.find(&id)).unwrap_or(self.ws.home()));
        }
        // The steps back name rows of the outline that was.
        self.back.retain(|p| !matches!(p, Page::Node(_)));
        self.forward.retain(|p| !matches!(p, Page::Node(_)));
        self.edit = None;
        self.graph = None;
        self.map = Default::default();
        self.drag = None;
        self.forget_tabs();
        self.near.clear();
        self.near_asked.clear();
        self.seen.clear();
        self.sweep = self.index.is_some().then(|| self.ws.keys().collect());
        self.leave_gone();
        self.rows = self.rows_of_page();
        if let Some((uid, part, line)) = row
            && let Some(row) = self.rows.iter().find(|r| r.uid == uid).cloned()
        {
            self.edit_row(&row, part, line.caret);
        }
        if let Ok(mut w) = self.watch.lock() {
            *w = self.ws.watch();
        }
    }

    pub fn open_folder(&mut self, dir: &Path, ctx: &egui::Context) {
        self.save();
        self.keep_version("aleph");
        let empty = std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none());
        match if empty { Workspace::create(dir) } else { Workspace::open(dir) } {
            Ok(ws) => {
                self.ws = ws;
                self.map = Default::default();
                self.page = Page::Node(self.ws.home());
                self.back.clear();
                self.forward.clear();
                self.open.clear();
                self.edit = None;
                self.images.clear();
                self.near.clear();
                self.near_asked.clear();
                if let Some(data) = self.index_data.clone() {
                    self.start_index(&data, ctx);
                }
                if let Some(data) = self.history_data.clone() {
                    self.start_history(&data);
                }
                self.forget_tabs();
                self.arrive();
                if let Ok(mut w) = self.watch.lock() {
                    *w = self.ws.watch();
                }
            }
            Err(e) => self.say(&e.to_string()),
        }
    }

    /// Starts the index by meaning for this workspace, its files in `data`.
    pub fn start_index(&mut self, data: &Path, ctx: &egui::Context) {
        let model = std::env::var_os("ALEPH_MODEL").map_or_else(|| data.join("granite-97m-w8e4.emb"), PathBuf::from);
        let mut h = DefaultHasher::new();
        self.ws.dir.hash(&mut h);
        let c = ctx.clone();
        self.index = Some(Index::start(model, data.join(format!("meaning/{:016x}", h.finish())), move || c.request_repaint()));
        self.index_data = Some(data.to_path_buf());
        self.sweep = Some(self.ws.keys().collect());
    }

    fn tick_index(&mut self, ctx: &egui::Context) {
        let Some(index) = &mut self.index else { return };
        for s in index.said() {
            let keys = |v: Vec<(String, f32)>| v.into_iter().filter_map(|(id, s)| Some((self.ws.find(&id)?, s))).collect::<Vec<_>>();
            match s {
                Said::Found(text, v) => {
                    let v = keys(v);
                    self.ws.answers.borrow_mut().found.insert(text, v);
                }
                Said::Near(id, v) => {
                    let v = keys(v);
                    self.near.insert(id, v);
                }
                Said::Left(n) => {
                    // What was answered while some were unread is asked again once all are.
                    if n == 0 {
                        let mut a = self.ws.answers.borrow_mut();
                        let again: Vec<String> = a.found.keys().cloned().collect();
                        a.asked.extend(again);
                        self.near_asked.clear();
                    }
                    self.reading = n;
                }
                Said::Fetched(n) => self.notice = Some((format!("Fetching the model: {} of {} MB", n / 1_000_000, crate::meaning::SIZE / 1_000_000), self.now + 6.0)),
                Said::Ready => {
                    self.sweep = Some(self.ws.keys().collect());
                    self.notice = Some(("The model is here. Your nodes are being read for meaning.".into(), self.now + 6.0));
                }
                Said::Failed(why) => self.notice = Some((why, self.now + 8.0)),
            }
        }
        if !index.is_there() {
            return;
        }
        let asked = std::mem::take(&mut self.ws.answers.borrow_mut().asked);
        asked.into_iter().for_each(|t| index.send(Job::Ask(t)));
        if let Page::Node(k) = self.page
            && let Some(id) = self.ws.get(k).and_then(|n| n.block.id.clone())
            && !self.near_asked.contains(&id)
            && self.ws.has_related(k)
        {
            let ids = |l: Vec<Key>| l.into_iter().filter_map(|k| self.ws.id(k).map(str::to_string)).collect();
            index.send(Job::Near(id.clone(), self.ws.levels(k).into_iter().map(ids).collect()));
            self.near_asked.insert(id);
        }
        // A pass goes some hundred nodes a frame, so typing never waits for it.
        if let Some(mut left) = self.sweep.take() {
            let defs = self.ws.definitions();
            for k in left.split_off(left.len().saturating_sub(400)) {
                if self.ws.get(k).is_none() {
                    continue;
                }
                let (Some(id), Some(text)) = (self.ws.id(k), self.ws.meaning_text(k, &defs)) else { continue };
                let mut h = DefaultHasher::new();
                text.hash(&mut h);
                let hash = h.finish();
                self.seen.push(id.to_string());
                if index.sent.insert(id.to_string(), hash) != Some(hash) {
                    index.send(Job::Text { id: id.to_string(), hash, text });
                }
            }
            if left.is_empty() {
                index.send(Job::Only(std::mem::take(&mut self.seen)));
            } else {
                self.sweep = Some(left);
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    pub fn fetch_model(&mut self) {
        if let Some(i) = &self.index {
            i.send(Job::Fetch);
            self.say("Fetching the model…");
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        self.now = ctx.input(|i| i.time);
        self.tick_index(ctx);
        self.tick_history(self.now);
        if self.unkept.is_some() {
            ctx.request_repaint_after(Duration::from_secs(31));
        }
        if self.outside.swap(false, Ordering::Relaxed) && self.ws.changed_outside() {
            if self.ws.is_dirty() {
                self.save();
            }
            if self.ws.changed_outside() {
                self.reload();
            }
        }
        if let Some(at) = self.changed_at {
            if self.now - at > 0.7 {
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
        }
        if self.notice.as_ref().is_some_and(|n| n.1 < self.now) {
            self.notice = None;
        }
    }

    /// Ends a step of undo and sets the save going.
    pub fn done(&mut self, typing: Option<Key>) {
        self.map_stale();
        self.ws.commit(typing);
        self.changed_at = Some(self.now);
    }

    // --- the rows ----------------------------------------------------------------------

    pub fn results(&self, node: Key) -> Result<Vec<Key>, String> {
        search::run(&self.ws, node, self.ws.block(node).query.as_deref().unwrap_or("{}"))
    }

    pub fn has_rows(&self, node: Key) -> bool {
        let b = self.ws.block(node);
        self.ws.rows(node).next().is_some() || b.is_search() || self.has_fields(node)
    }

    pub fn has_fields(&self, node: Key) -> bool {
        let b = self.ws.block(node);
        !b.properties.is_empty() || self.ws.node(node).children.iter().any(|k| self.ws.block(*k).kind.as_deref() == Some("properties")) || b.tags.iter().any(|t| !self.ws.tag_fields(t).is_empty())
    }

    /// Reads the rows again after a change that isn't typing, the caret kept.
    pub fn refresh(&mut self) {
        self.map_stale();
        self.graph = None;
        self.rows = self.rows_of_page();
        if let Some(e) = self.edit.take()
            && let Some(row) = self.row(e.row.uid)
        {
            // A space typed last isn't in the file, and is still in the line.
            let line = e.line;
            self.edit_row(&row, e.part, line.caret);
            if let Some(new) = self.edit.as_mut().filter(|n| n.line.raw().trim_end() == line.raw().trim_end()) {
                new.line = line;
            }
        }
    }

    pub fn rows_of_page(&self) -> Vec<Row> {
        crate::outline::items(self).into_iter().filter_map(|i| if let crate::outline::Item::Row(r) = i { Some(r) } else { None }).collect()
    }

    pub fn row(&self, uid: u64) -> Option<Row> {
        self.rows.iter().find(|r| r.uid == uid).cloned()
    }

    // --- editing -------------------------------------------------------------------------

    pub fn edit_row(&mut self, row: &Row, part: Part, caret: usize) {
        if self.edit.as_ref().is_some_and(|e| e.row.uid != row.uid || e.part != part) {
            self.end_edit();
        }
        if self.ws.get(row.node).is_none() || self.ws.is_trashed(row.node) {
            return;
        }
        self.selected.clear();
        let b = self.ws.block(row.node);
        let formula = b.kind.as_deref() == Some("formula");
        let mut line = Line::new(&if part == Part::Note { b.note.clone() } else if formula { b.content.replace('\u{200B}', "") } else { b.content.clone() });
        line.place(caret, false);
        self.edit = Some(Edit {
            row: row.clone(),
            part,
            line,
            preedit: String::new(),
            goal: None,
            enter: None,
            scroll: true,
            laid: None,
            pick: 0,
            shut: false,
            since: self.now,
        });
    }

    pub fn end_edit(&mut self) {
        if self.edit.take().is_some() {
            self.ws.end_typing();
        }
    }

    /// Edits a row made or moved just now, the rows read again first.
    pub fn edit_new(&mut self, uid: u64, caret: usize) {
        self.edit = None;
        self.rows = self.rows_of_page();
        if let Some(row) = self.row(uid) {
            self.edit_row(&row, Part::Text, caret);
        }
    }

    /// Takes what is typed into the outline.
    fn typed(&mut self) {
        let Some(e) = &mut self.edit else { return };
        e.scroll = true;
        e.goal = None;
        e.since = self.now;
        let node = e.row.node;
        let raw = e.line.raw();
        if e.part == Part::Note {
            self.ws.set_note(node, &raw);
            return self.done(Some(node));
        }
        let plain = self.ws.block(node).kind.is_none();
        let before = self.ws.block(node).clone();
        // `[] ` at the start of a line makes it a task, as `TODO ` does in the file.
        if plain && before.task.is_none() && (raw.starts_with("[] ") || raw.starts_with("TODO ")) {
            let n = if raw.starts_with('[') { 3 } else { 5 };
            let caret = e.line.caret;
            e.line = Line::new(&raw[n..]);
            e.line.place(caret.saturating_sub(n), false);
            let raw = e.line.raw();
            self.ws.set_text(node, &raw);
            self.ws.set_task(node, Some(Task::Todo));
            return self.done(None);
        }
        // `=` typed first, or after a name, begins a formula; without its `=` it is text again.
        let formula = before.kind.as_deref() == Some("formula");
        if (plain && before.task.is_none() && formula::begins(&raw)) || (formula && (!raw.contains('=') || raw.starts_with("=="))) {
            self.ws.set_setting(node, "KIND", (!formula).then_some("formula"));
        }
        let raw = if self.ws.block(node).kind.as_deref() == Some("formula") { formula::stored(&raw) } else { raw };
        self.ws.set_text(node, &raw);
        // Text that ends as tags do (`:a:`) was read as tags: the line shows what the file now says.
        let after = self.ws.block(node).clone();
        if after.tags != before.tags {
            let caret = e.line.caret;
            e.line = Line::new(&after.content);
            e.line.place(caret, false);
        }
        self.done(Some(node));
    }

    pub fn offers(&self) -> Option<(usize, Vec<Offer>)> {
        let e = self.edit.as_ref()?;
        if e.shut || e.part != Part::Text || self.ws.block(e.row.node).is_code() {
            return None;
        }
        let formula = self.is_formula(e.row.node);
        if formula && let Some(out) = self.formula_offers(&e.line) {
            return (!out.1.is_empty()).then_some(out);
        }
        if let Some((from, typed)) = e.line.trigger('@') {
            let mut out: Vec<Offer> = vec![];
            if typed.is_empty() {
                out.extend([dates::today(), dates::today() + chrono::Days::new(1)].map(Offer::Day));
                out.extend(self.ws.library().into_iter().take(5).map(Offer::Node));
            } else {
                out.extend(dates::read_typed(&typed).map(Offer::Day));
                out.extend(search::find(&self.ws, &typed, 8).into_iter().filter(|k| *k != e.row.node && !self.ws.is_file(*k)).take(6).map(Offer::Node));
                out.push(Offer::NewPage(typed));
            }
            return Some((from, out));
        }
        let (from, typed) = e.line.trigger('#').filter(|_| !formula)?;
        if typed.contains(char::is_whitespace) {
            return None;
        }
        let low = typed.to_lowercase();
        let mut out: Vec<Offer> = self.all_tags().into_iter().filter(|t| t.to_lowercase().contains(&low)).take(7).map(Offer::Tag).collect();
        let name: String = typed.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
        if !name.is_empty() && !out.contains(&Offer::Tag(name.clone())) {
            out.push(Offer::Tag(name));
        }
        (!out.is_empty()).then_some((from, out))
    }

    pub fn is_formula(&self, node: Key) -> bool {
        self.ws.get(node).is_some_and(|n| n.block.kind.as_deref() == Some("formula"))
    }

    /// In a formula: properties after `[@` or `[`, and functions by their first letters.
    fn formula_offers(&self, line: &Line) -> Option<(usize, Vec<Offer>)> {
        let at = line.atoms()[..line.caret].iter().rposition(|a| *a == Atom::Char('['));
        if let Some(at) = at {
            let own = line.atoms().get(at + 1) == Some(&Atom::Char('@'));
            let from = at + 1 + usize::from(own);
            let typed: Option<String> = line.atoms()[from.min(line.caret)..line.caret].iter().map(|a| if let Atom::Char(c) = a { Some(*c) } else { None }).collect();
            if let Some(typed) = typed.filter(|t| !t.contains(']')) {
                let low = search::fold(typed.trim());
                let fields = self.ws.definitions().into_iter().filter(|d| search::fold(&d.name).contains(&low)).take(8).map(|d| Offer::Field(d.key)).collect();
                return Some((from, fields));
            }
        }
        let (from, typed) = line.word()?;
        if from == 0 || line.atoms()[..from].iter().filter(|a| **a == Atom::Char('"')).count() % 2 == 1 || !line.atoms()[..from].contains(&Atom::Char('=')) {
            return None;
        }
        let up = typed.to_uppercase();
        let words = [
            ("THIS", "This formula’s node"),
            ("CHILDREN", "This formula’s children"),
            ("ABOVE", "The siblings above this formula"),
            ("PARENT", "This formula’s parent"),
            ("SIBLINGS", "The nodes beside this formula"),
            ("ANCESTORS", "Every node above this formula, nearest first"),
        ];
        let calls = formula::functions::SIGNATURES.iter().map(|s| (s.name, s.words)).chain([
            ("LET", "Names a value, so a formula can use it more than once"),
            ("ANCESTOR", "Finds a node above this formula, by a count of levels or a tag"),
        ]);
        let out = words.into_iter().chain(calls).filter(|(n, _)| n.starts_with(&up) && *n != up).take(8).map(|(n, w)| Offer::Call(n, w)).collect();
        Some((from, out))
    }

    pub fn take(&mut self, from: usize, offer: Offer) {
        let Some(node) = self.edit.as_ref().map(|e| e.row.node) else { return };
        self.ws.end_typing();
        let raw = match offer {
            Offer::Node(k) => self.ws.link_to(k),
            Offer::Day(d) => {
                let day = self.ws.ensure_day(d);
                self.ws.link_to(day)
            }
            Offer::NewPage(name) => {
                let page = self.ws.new_page(&name);
                self.ws.link_to(page)
            }
            Offer::Field(k) => self.ws.link_to(k) + "]",
            Offer::Call(name, _) => {
                let word = matches!(name, "THIS" | "CHILDREN" | "ABOVE" | "PARENT" | "SIBLINGS" | "ANCESTORS");
                if word { name.to_string() } else { format!("{name}(") }
            }
            Offer::Tag(tag) => {
                // The text loses the name typed before the tag files the node.
                if let Some(e) = &mut self.edit {
                    e.line.replace_back_to(from, "");
                    e.pick = 0;
                    let raw = e.line.raw();
                    self.ws.set_text(node, &raw);
                }
                self.ws.add_tag(node, &tag);
                self.done(None);
                return self.refresh();
            }
        };
        if let Some(e) = &mut self.edit {
            e.line.replace_back_to(from, &raw);
            e.pick = 0;
        }
        self.typed();
        self.ws.end_typing();
    }

    pub fn beside(&self, uid: u64, step: isize) -> Option<Row> {
        let i = self.rows.iter().position(|r| r.uid == uid)?;
        self.rows.get(i.checked_add_signed(step)?).cloned()
    }

    fn step_row(&mut self, step: isize, goal: Option<f32>) -> bool {
        let Some(e) = &self.edit else { return false };
        let next = if e.part == Part::Title { if step > 0 { self.rows.first().cloned() } else { None } } else { self.beside(e.row.uid, step) };
        let Some(row) = next else { return false };
        self.edit_row(&row, Part::Text, if step < 0 && goal.is_none() { usize::MAX } else { 0 });
        if let (Some(e), Some(_)) = (&mut self.edit, goal) {
            e.goal = goal;
            e.enter = Some(if step < 0 { Side::Bottom } else { Side::Top });
        }
        true
    }

    fn enter(&mut self) {
        let Some(e) = &self.edit else { return };
        let row = e.row.clone();
        if e.part == Part::Title {
            let new = self.ws.insert(row.node, 0, "");
            self.done(None);
            return self.edit_new(self.uid(row.uid, new), 0);
        }
        if row.found {
            return self.end_edit();
        }
        self.ws.end_typing();
        if e.line.caret == 0 && e.line.anchor == 0 && !e.line.is_empty() {
            if let Some((parent, at)) = self.ws.place(row.key) {
                self.ws.insert(parent, at, "");
                self.done(None);
                self.edit_new(row.uid, 0);
            }
            return;
        }
        // A quote's or a search's text is one line of its own: a new row comes after it, uncut.
        let whole = self.ws.block(row.node).kind.is_some();
        let (left, right) = if whole { (e.line.raw(), String::new()) } else { e.line.clone().split() };
        let inside = self.open.contains(&row.uid) && self.ws.rows(row.node).next().is_some();
        let new = self.ws.split(row.key, row.node, &left, &right, inside);
        self.done(None);
        let uid = self.uid(if inside { row.uid } else { row.up }, new);
        self.edit_new(uid, 0);
    }

    /// Backspace at a row's start, or Delete at its end: the two rows made one.
    fn join(&mut self, forward: bool) {
        let Some(e) = self.edit.as_ref().filter(|e| e.part == Part::Text && !e.row.found) else { return };
        let this = e.row.clone();
        let Some(other) = self.beside(this.uid, if forward { 1 } else { -1 }) else { return };
        let (into, from) = if forward { (this, other) } else { (other, this) };
        self.ws.end_typing();
        let b = self.ws.block(from.key).clone();
        let empty = b.placement.is_none() && b.content.is_empty() && b.note.is_empty() && b.kind.is_none();
        if from.key == from.node && empty && self.ws.node(from.key).children.is_empty() && self.ws.mentions(from.key).is_empty() {
            self.ws.remove(from.key);
            self.done(None);
            return self.edit_new(into.uid, if forward { 0 } else { usize::MAX });
        }
        if into.key != into.node || from.key != from.node || from.found || into.found || !self.ws.can_join(into.key, from.key) {
            return;
        }
        let at = Line::new(&self.ws.block(into.key).content).len();
        self.ws.join(into.key, from.key);
        if !self.ws.node(into.key).children.is_empty() {
            self.open.insert(into.uid);
        }
        self.done(None);
        self.edit_new(into.uid, at);
    }

    pub fn tick_task(&mut self, node: Key, make: bool) {
        let task = match self.ws.block(node).task {
            None if make => Some(Task::Todo),
            None => return,
            Some(Task::Todo) => Some(Task::Done),
            Some(Task::Done) => Some(Task::Todo),
        };
        self.ws.end_typing();
        self.ws.set_box(node, task);
        self.done(None);
    }

    /// Copies files into the workspace's `assets` and names each in a row.
    pub fn attach(&mut self, at: Option<&Row>, paths: &[PathBuf]) {
        let dir = self.ws.dir.join("assets");
        let mut links = vec![];
        for from in paths {
            let Some(name) = from.file_name().map(|n| n.to_string_lossy().replace(['[', ']'], "_")) else { continue };
            let (stem, ext) = name.rsplit_once('.').map_or((name.clone(), String::new()), |(a, b)| (a.to_string(), format!(".{b}")));
            // A file already there keeps its name; this one gets a number.
            let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{stem}-{n}{ext}") }).find(|n| !dir.join(n).exists()).unwrap_or_default();
            match std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(from, dir.join(&free))) {
                Ok(_) => links.push(format!("[[file:assets/{free}][{name}]]")),
                Err(e) => self.say(&format!("{name} couldn't be copied: {e}")),
            }
        }
        let place = match at {
            Some(r) if !r.found => self.ws.place(r.key).map(|(p, i)| (p, i + 1)),
            Some(r) => Some((r.node, usize::MAX)),
            None => self.page_node().map(|k| (k, usize::MAX)),
        };
        if let (Some((parent, i)), false) = (place, links.is_empty()) {
            for (n, l) in links.iter().enumerate() {
                self.ws.insert(parent, i.saturating_add(n), l);
            }
            self.done(None);
            self.refresh();
        }
    }

    /// Several lines pasted: a row each, nested by their indent, bullets taken off.
    fn paste(&mut self, text: &str) {
        let Some(e) = &mut self.edit else { return };
        let text = text.replace("\r\n", "\n");
        let one = !text.trim_end_matches('\n').contains('\n');
        if e.part == Part::Note || self.ws.block(e.row.node).is_code() || one {
            e.line.insert(if one { text.trim_end_matches('\n') } else { &text });
            return self.typed();
        }
        if e.part == Part::Title || e.row.found {
            e.line.insert(&text.replace('\n', " "));
            return self.typed();
        }
        self.ws.end_typing();
        let row = e.row.clone();
        let mut lines = text.lines().filter(|l| !l.trim().is_empty()).map(|l| {
            let body = l.trim_start();
            let indent: usize = l[..l.len() - body.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
            let body = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")).or_else(|| body.strip_prefix("• ")).unwrap_or(body);
            (indent, body.to_string())
        });
        let mut stack: Vec<(usize, Key)> = vec![];
        let mut last = row.clone();
        if e.line.is_empty() && let Some((indent, first)) = lines.next() {
            self.ws.set_text(row.node, &first);
            stack.push((indent, row.key));
        }
        for (indent, body) in lines {
            while stack.len() > 1 && stack[stack.len() - 1].0 >= indent {
                stack.pop();
            }
            let new = match stack.last() {
                Some((i, parent)) if *i < indent => self.ws.insert(self.ws.shown(*parent), usize::MAX, &body),
                Some(_) | None => {
                    let Some((parent, at)) = self.ws.place(last.key) else { return };
                    stack.clear();
                    let new = self.ws.insert(parent, at + 1, &body);
                    last.key = new;
                    new
                }
            };
            stack.push((indent, new));
        }
        self.done(None);
        let uid = if last.key == row.key { row.uid } else { self.uid(row.up, last.key) };
        self.edit_new(uid, usize::MAX);
    }

    pub fn undo(&mut self, forward: bool) {
        let kept = self.edit.as_ref().map(|e| (e.row.uid, e.part));
        let row = if forward { self.ws.redo() } else { self.ws.undo() };
        self.changed_at = Some(self.now);
        self.edit = None;
        self.graph = None;
        self.map_stale();
        self.selected.clear();
        self.leave_gone();
        self.rows = self.rows_of_page();
        let to = row.and_then(|k| self.rows.iter().find(|r| r.node == k || r.key == k).cloned());
        if let Some(r) = to {
            self.edit_row(&r, Part::Text, usize::MAX);
        } else if let Some((r, part)) = kept.and_then(|(u, p)| Some((self.row(u)?, p))) {
            self.edit_row(&r, part, usize::MAX);
        }
    }

    // --- keys ----------------------------------------------------------------------------

    pub fn keys(&mut self, ctx: &egui::Context) {
        if self.asking.is_some() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            if let Event::Key { key, physical_key, pressed: true, modifiers, .. } = &event {
                if self.shortcut(*key, *physical_key, *modifiers, ctx) {
                    // What it opened takes the next key.
                    if self.asking.is_some() {
                        return;
                    }
                    continue;
                }
                if self.edit.is_none() && !self.selected.is_empty() {
                    self.select_key(*key, *modifiers);
                    continue;
                }
            }
            if self.edit.is_some() {
                self.edit_event(&event, ctx);
            } else if !self.selected.is_empty() {
                let keys: Vec<Key> = self.targets().iter().map(|r| r.key).collect();
                match event {
                    Event::Copy => ctx.copy_text(self.ws.as_list(&keys)),
                    Event::Cut => {
                        ctx.copy_text(self.ws.as_list(&keys));
                        self.delete_rows(false);
                    }
                    _ => {}
                }
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            let row = self.edit.as_ref().map(|e| e.row.clone());
            self.attach(row.as_ref(), &dropped);
        }
    }

    fn edit_event(&mut self, event: &Event, ctx: &egui::Context) {
        let offers = self.offers();
        let Some(e) = &mut self.edit else { return };
        let lines = e.part == Part::Note || self.ws.block(e.row.node).is_code();
        match event {
            Event::Text(t) if !t.chars().all(char::is_control) => {
                e.shut &= !t.contains(['@', '#']);
                e.pick = 0;
                e.line.insert(t);
                self.typed();
            }
            Event::Paste(t) => self.paste(t),
            Event::Copy => {
                let raw = e.line.selected_raw();
                if !raw.is_empty() {
                    ctx.copy_text(raw);
                }
            }
            Event::Cut => {
                let raw = e.line.selected_raw();
                if !raw.is_empty() {
                    ctx.copy_text(raw);
                    e.line.delete_selection();
                    self.typed();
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
                e.line.insert(text);
                self.typed();
            }
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                if let Some((from, list)) = &offers {
                    match key {
                        K::ArrowDown => return e.pick = (e.pick + 1) % list.len(),
                        K::ArrowUp => return e.pick = (e.pick + list.len() - 1) % list.len(),
                        K::Enter | K::Tab if !m.any() => {
                            let offer = list[e.pick.min(list.len() - 1)].clone();
                            return self.take(*from, offer);
                        }
                        K::Escape => return e.shut = true,
                        _ => {}
                    }
                }
                self.edit_key(*key, *m, lines, ctx);
            }
            _ => {}
        }
    }

    fn edit_key(&mut self, key: K, m: Modifiers, lines: bool, ctx: &egui::Context) {
        let Some(e) = &mut self.edit else { return };
        // A word at a time is Alt on a Mac and Ctrl elsewhere.
        let word = if cfg!(target_os = "macos") { m.alt } else { m.ctrl };
        let to_edge = m.mac_cmd;
        e.since = self.now;
        if !matches!(key, K::ArrowUp | K::ArrowDown) {
            e.goal = None;
        }
        match key {
            K::ArrowLeft | K::ArrowRight if !to_edge => {
                let right = key == K::ArrowRight;
                let edge = if right { e.line.len() } else { 0 };
                e.scroll = true;
                if e.line.caret == edge && e.line.selection().is_empty() && !m.shift {
                    self.step_row(if right { 1 } else { -1 }, None);
                } else {
                    e.line.move_by(right, word, m.shift);
                }
            }
            K::Home | K::End | K::ArrowLeft | K::ArrowRight => {
                let end = matches!(key, K::End | K::ArrowRight);
                let at = e.laid.as_ref().filter(|_| !m.command).map_or(if end { e.line.len() } else { 0 }, |l| l.row_edge(e.line.caret, end));
                e.line.place(at, m.shift);
            }
            K::ArrowUp | K::ArrowDown => {
                let down = key == K::ArrowDown;
                let x = e.goal.unwrap_or_else(|| e.laid.as_ref().map_or(0.0, |l| l.caret(e.line.caret).left()));
                e.goal = Some(x);
                e.scroll = true;
                match e.laid.as_ref().and_then(|l| l.vertical(e.line.caret, down, x)) {
                    Some(at) => e.line.place(at, m.shift),
                    // Past the text's edge the rows themselves are chosen.
                    None if m.shift && e.part == Part::Text => {
                        let uid = e.row.uid;
                        self.end_edit();
                        self.select(uid, false);
                    }
                    None if m.shift => e.line.place(if down { usize::MAX } else { 0 }, true),
                    None => drop(self.step_row(if down { 1 } else { -1 }, Some(x))),
                }
            }
            // An empty task loses its box first, then the row goes.
            K::Backspace if e.line.is_empty() && e.part == Part::Text && self.ws.block(e.row.node).task.is_some() => {
                let node = e.row.node;
                self.ws.set_box(node, None);
                self.done(None);
            }
            K::Backspace | K::Delete => {
                let forward = key == K::Delete;
                if e.line.delete(forward, word) {
                    self.typed();
                } else if !lines {
                    self.join(forward);
                }
            }
            K::Enter if lines => {
                e.line.insert("\n");
                self.typed();
            }
            K::Enter => self.enter(),
            K::Tab if lines && e.part == Part::Text => {
                e.line.insert("    ");
                self.typed();
            }
            K::Tab => self.run("row.indent", ctx),
            K::Escape if e.part == Part::Note => {
                let row = e.row.clone();
                self.edit_row(&row, Part::Text, usize::MAX);
            }
            K::Escape => {
                let (uid, title) = (e.row.uid, e.part == Part::Title);
                self.end_edit();
                if !title {
                    self.select(uid, false);
                }
            }
            K::A if m.command => {
                // Once for the text, again for the rows.
                if e.line.selection().len() == e.line.len() { self.select_all() } else { e.line.select_all() }
            }
            K::B if m.command => {
                e.line.toggle_mark("*");
                self.typed();
            }
            K::I if m.command => {
                e.line.toggle_mark("/");
                self.typed();
            }
            K::E if m.command => {
                e.line.toggle_mark("~");
                self.typed();
            }
            K::U if m.command => {
                e.line.toggle_mark("_");
                self.typed();
            }
            K::X if m.command && m.shift => {
                e.line.toggle_mark("+");
                self.typed();
            }
            K::H if m.command && m.shift => {
                e.line.toggle_mark("==");
                self.typed();
            }
            _ => {}
        }
    }

    pub fn toggle(&mut self, uid: u64) {
        if !self.open.remove(&uid) {
            self.open.insert(uid);
        }
    }

    /// Puts the dragged row before, after or inside another.
    pub fn drop_row(&mut self, on: &Row, place: crate::outline::Drop) {
        let Some(row) = self.drag.take() else { return };
        // One of several chosen brings the others.
        let rows = if self.selected.contains(&row.uid) { self.targets() } else { vec![row] };
        if rows.iter().any(|r| r.uid == on.uid || r.found) {
            return;
        }
        let (parent, mut at) = match place {
            crate::outline::Drop::Inside => (on.node, 0),
            _ => match self.ws.place(on.key) {
                Some((p, i)) => (p, if place == crate::outline::Drop::After { i + 1 } else { i }),
                None => return,
            },
        };
        self.end_edit();
        let mut any = false;
        for r in &rows {
            if self.ws.move_to(r.key, parent, at) {
                any = true;
                at = self.ws.place(r.key).map_or(at, |p| p.1 + 1);
            }
        }
        if any {
            if place == crate::outline::Drop::Inside {
                self.open.insert(on.uid);
            }
            self.done(None);
            self.selected.clear();
        } else {
            self.say("A node can't go inside itself.");
        }
    }
}

impl eframe::App for Aleph {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.ws.is_dirty() {
            self.save();
        }
        self.keep_version("aleph");
    }
}
