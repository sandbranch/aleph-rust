//! The window: which page is open, the row being edited, and what a key does.
//! Drawing is in `outline.rs`, `chrome.rs` and `graph.rs`.

use crate::ask::Asking;
use crate::graph::Graph;
use crate::meaning::{Index, Job, Said};
use crate::text::Written;
use crate::theme::{self, Theme};
use aleph_core::doc::{Saved, Watch};
use aleph_core::inline::{self, Target};
use aleph_core::line::{Atom, Kind, Line};
use aleph_core::org::Task;
use aleph_core::{Key, Workspace, dates, formula, search};
use chrono::NaiveDate;
use eframe::egui::{self, Pos2};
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
    /// By its first day.
    Month(NaiveDate),
    Year(i32),
    Library,
    Tags,
    Tag(String),
    /// The fields: Aleph's Properties.
    Fields,
    Trash,
    Graph,
    Map,
    /// The ways between two nodes, by their ids.
    Connect(String, String),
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
    /// The caret's place when it is the end of a wrapped line, not the start of the next.
    pub upstream: Option<usize>,
    /// The line chosen by the arrows in the list `@` and `#` open, and whether
    /// the list is shut: by Esc, or because nothing was typed for one.
    pub pick: Option<usize>,
    pub shut: bool,
    pub since: f64,
    /// What the last change was, and when: a step of undo ends where it turns.
    pub deleting: bool,
    pub last: f64,
    /// The words were chosen with the mouse, so the small bar of styles stands over them.
    pub tools: bool,
    /// The button that began the edit is still down, so the words it passes are chosen.
    pub dragging: bool,
    /// The row's text as the edit found it.
    pub was: String,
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
    /// What `/` can do with the row.
    Run(&'static str, &'static str, &'static str),
    /// A property, for a formula to read.
    Field(Key),
    /// A function's name and what it does.
    Call(&'static str, &'static str),
}

pub struct Aleph {
    pub ws: Workspace,
    pub theme: Theme,
    pub page: Page,
    pub(crate) back: Vec<Page>,
    pub(crate) forward: Vec<Page>,
    /// The pane without the focus, when the side pane is open, and whether the live one is it.
    pub other: Option<crate::side::Pane>,
    pub at_side: bool,
    pub open: HashSet<u64>,
    pub edit: Option<Edit>,
    /// The rows of the last frame, in the order they stand.
    pub rows: Vec<Row>,
    pub heights: HashMap<(u64, u32), f32>,
    letters: crate::letters::Letters,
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
    /// The row and the caret a choice of rows began from, when a key began it.
    pub origin: Option<(u64, usize)>,
    /// The row a refused gesture shakes, and the one an undo changed, with when.
    pub bell: Option<(u64, f64)>,
    pub changed: Option<(u64, f64)>,
    /// What was done last to a row, to do again.
    pub last: Option<crate::actions::Last>,
    /// The page alone in the window, the caret's line held in its middle.
    pub writing: bool,
    pub clip: Option<crate::keys::Clip>,
    pub clipboard: Option<arboard::Clipboard>,
    pub scroll_to: Option<u64>,
    /// The tab chosen in a list laid out as tabs, by the list.
    pub chosen: HashMap<u64, u64>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub closed: Vec<Page>,
    pub sidebar_shut: bool,
    /// Whether the sidebar's foot shows the Library, Tags, Properties and the Trash.
    pub more: bool,
    pub(crate) was_among: bool,
    /// The workspaces opened on this computer, the last one first, and whether their menu is open.
    pub folders: Vec<PathBuf>,
    pub(crate) folders_open: bool,
    pub images: HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// Where the look and the last folder are kept; a test keeps none.
    pub settings: Option<PathBuf>,
    /// The quick capture, while its window is open, and whether what is live now is it.
    pub capture: Option<crate::capture::Capture>,
    pub capturing: bool,
    /// The drafts put away, by folder.
    pub drafts: serde_json::Map<String, serde_json::Value>,
    pub hotkey: Option<crate::capture::Hotkey>,
    pub web: crate::web::Web,
    pub keeping: crate::keep::Keeping,
    pub tree: crate::tree::Tree,
    /// The unlinked mentions of the page last asked for, and when a change made them old.
    unlinked: std::cell::RefCell<Option<(Key, Vec<Key>)>>,
    pub(crate) unlinked_old: Option<f64>,
    /// The ways between two nodes that a page asks for.
    pub trail: Option<crate::trail::Question>,
    /// The trail whose question is asked again on its page.
    pub(crate) trail_again: Option<Key>,
    /// What the node to connect reaches.
    pub(crate) reached: std::cell::RefCell<Option<(Key, std::rc::Rc<HashSet<Key>>)>>,
    /// The window's own context, for what is read outside a frame.
    ctx: egui::Context,
    /// The picture looked at by itself.
    pub viewing: Option<crate::viewer::Viewer>,
    pub reader: Option<crate::reader::Reader>,
    /// First pages of PDFs, drawn on a thread of their own.
    pub(crate) covers: crate::outline::Covers,
    /// The link the open menu was asked on: its place in the row's text.
    pub on_link: Option<usize>,
    /// The date picker, when it is open.
    pub picking: Option<crate::date::Picker>,
    /// The Settings window, when it is open.
    pub pane: Option<crate::settings::Pane>,
    pub mode: crate::settings::Mode,
    /// The size chosen with the keys, before the text size of Settings.
    pub zoom: f32,
    /// Whether the Graph and the Map are shown.
    pub shown: (bool, bool),
    /// Whether the Map draws streets from the web; not asked yet with none.
    pub streets: Option<bool>,
    pub world: crate::whereabouts::World,
    pub spell: crate::spell::Spell,
    /// Whether scripts may connect, what answers them, and why it doesn't.
    pub api: bool,
    pub(crate) answering: Option<aleph_core::tools::http::Api>,
    pub(crate) unanswered: Option<(std::path::PathBuf, String)>,
    /// The folders the iPhone app reads, and what writes for it and files what it leaves.
    pub phone_folders: Vec<PathBuf>,
    pub phone_pace: crate::phone::Pace,
    pub(crate) phone: Option<crate::phone::Phone>,
    /// How wide a page's text may be.
    pub column: f32,
    pub continuous: bool,
    /// The keys given to actions in Settings.
    pub given: Vec<(String, Option<String>)>,
    /// The nodes opened last, by folder, the latest first.
    pub recent: serde_json::Map<String, serde_json::Value>,
    /// The day the Calendar should show, and for how many frames yet: heights settle as days are drawn.
    pub to_day: Option<(NaiveDate, u8)>,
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
    /// When the versions last went into the folder.
    pub carried: f64,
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
    pub(crate) changed_at: Option<f64>,
    pub(crate) now: f64,
    pub(crate) watch: Arc<Mutex<Watch>>,
    outside: Arc<AtomicBool>,
}

fn read_letters(ws: &Workspace, letters: &mut crate::letters::Letters) {
    for k in ws.keys() {
        let b = ws.block(k);
        letters.read(&b.content);
        letters.read(&b.note);
    }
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
        let mut letters = crate::letters::Letters::default();
        read_letters(&ws, &mut letters);
        Self {
            ws,
            theme,
            page: page.clone(),
            back: vec![],
            forward: vec![],
            other: None,
            at_side: false,
            open: HashSet::new(),
            edit: None,
            rows: vec![],
            heights: HashMap::new(),
            letters,
            drag: None,
            asking: None,
            asking_at: None,
            asked_now: false,
            menu: None,
            selected: vec![],
            anchor: None,
            head: None,
            origin: None,
            bell: None,
            changed: None,
            last: None,
            writing: false,
            clip: None,
            clipboard: None,
            scroll_to: None,
            chosen: HashMap::new(),
            tabs: vec![Tab { page, back: vec![], forward: vec![] }],
            tab: 0,
            closed: vec![],
            sidebar_shut: false,
            more: false,
            was_among: false,
            folders: vec![],
            folders_open: false,
            images: HashMap::new(),
            settings: None,
            capture: None,
            capturing: false,
            drafts: Default::default(),
            hotkey: None,
            web: Default::default(),
            keeping: Default::default(),
            tree: Default::default(),
            unlinked: Default::default(),
            unlinked_old: None,
            trail: None,
            trail_again: None,
            reached: Default::default(),
            ctx: ctx.clone(),
            viewing: None,
            reader: None,
            covers: Default::default(),
            on_link: None,
            picking: None,
            pane: None,
            mode: if dark { crate::settings::Mode::Dark } else { crate::settings::Mode::Light },
            zoom: 1.0,
            shown: (true, true),
            streets: None,
            world: Default::default(),
            spell: Default::default(),
            api: false,
            phone_folders: vec![],
            phone_pace: Default::default(),
            phone: None,
            answering: None,
            unanswered: None,
            column: 660.0,
            continuous: false,
            given: vec![],
            recent: Default::default(),
            to_day: None,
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
            carried: 0.0,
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

    pub(crate) fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    pub fn uid(&self, up: u64, key: Key) -> u64 {
        let mut h = DefaultHasher::new();
        up.hash(&mut h);
        // The same row in both panes is two rows on screen.
        if self.at_side {
            1u8.hash(&mut h);
        }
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
        // With continuous scrolling a day is a place on the Calendar's page.
        let page = match page {
            Page::Day(d) if self.continuous => {
                self.to_day = Some((d, 4));
                Page::Calendar
            }
            p => p,
        };
        // The Graph and the Map take the whole page.
        if matches!(page, Page::Graph | Page::Map) {
            self.focus_pane(false);
        }
        self.let_go(&page);
        self.end_edit();
        self.past = None;
        if page == self.page {
            return;
        }
        self.back.push(std::mem::replace(&mut self.page, page));
        self.forward.clear();
        self.arrive();
    }

    /// A year or a month whose level has a tag has a node to hold its properties.
    pub fn settle_level(&mut self) {
        match self.page {
            Page::Year(y) if self.ws.calendar_tag("year").is_some() => drop(self.ws.ensure_year(y)),
            Page::Month(d) if self.ws.calendar_tag("month").is_some() => drop(self.ws.ensure_month(d)),
            _ => {}
        }
    }

    fn arrive(&mut self) {
        self.settle_level();
        self.note_recent();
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
            _ => match self.ws.path_of(key).and_then(|p| p.strip_prefix("calendar/")).and_then(|p| NaiveDate::parse_from_str(&format!("{}-01", p.trim_end_matches(".org")), "%Y-%m-%d").ok()) {
                Some(d) => Page::Month(d),
                None if self.ws.level_of_calendar(key) == Some("year") => self.ws.title(key).trim().parse().map_or(Page::Node(key), Page::Year),
                None => Page::Node(key),
            },
        }
    }

    /// The node whose list the page is.
    pub fn page_node(&self) -> Option<Key> {
        match &self.page {
            Page::Node(k) => Some(*k),
            Page::Day(d) => self.ws.day(*d),
            Page::Month(d) => self.ws.root(&format!("calendar/{}.org", d.format("%Y-%m"))),
            Page::Year(y) => self.ws.root(&format!("calendar/{y:04}.org")),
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
        self.let_go(&page);
        self.focus_pane(false);
        self.park();
        self.tab += 1;
        self.tabs.insert(self.tab, Tab { page, back: vec![], forward: vec![] });
        self.unpark();
    }

    pub fn to_tab(&mut self, i: usize) {
        self.focus_pane(false);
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

    pub fn keep_settings(&self) {
        let Some(path) = &self.settings else { return };
        let zoom = (f64::from(self.zoom) * 100.0).round() / 100.0;
        let text = serde_json::json!({ "theme": self.mode.name(), "zoom": zoom, "folder": self.ws.dir, "graph": self.shown.0, "map": self.shown.1, "streets": self.streets, "spell": self.spell.chosen, "search_world": self.world.search, "made": self.world.made, "made_at": crate::whereabouts::grain_name(self.world.grain), "api": self.api, "phone": self.phone_folders, "recent": self.recent, "drafts": self.drafts, "tree": self.tree.open, "more": self.more, "folders": self.folders }).to_string();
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
                } else if aleph_core::clippings::is_pdf(path) && !self.looking {
                    let host = self.pdf_host(path);
                    self.read_pdf(host, path, None, ctx);
                } else if ["png", "jpg", "jpeg", "gif", "webp"].contains(&path.rsplit('.').next().unwrap_or("").to_lowercase().as_str()) {
                    self.view_picture(ctx, at);
                } else if let Err(e) = crate::outside::open(&at) {
                    self.say(&format!("{path} couldn't be opened: {e}"));
                }
            }
        }
    }

    /// The row a PDF's clippings go under when no row was pressed: the page's
    /// first that links it, or else any that does.
    fn pdf_host(&self, path: &str) -> Key {
        let holds = |k: &Key| aleph_core::clippings::files_in(&self.ws.block(*k).content).any(|f| f == path);
        let here = self.rows.iter().map(|r| r.node).chain(self.page_node()).find(&holds);
        here.or_else(|| self.ws.keys().filter(|k| !self.ws.is_trashed(*k)).find(&holds)).or(self.page_node()).unwrap_or_else(|| self.ws.home())
    }

    pub fn say(&mut self, text: &str) {
        self.notice = Some((text.to_string(), self.now + 6.0));
    }

    pub fn set_dark(&mut self, dark: bool, ctx: &egui::Context) {
        self.mode = if dark { crate::settings::Mode::Dark } else { crate::settings::Mode::Light };
        self.apply_look(ctx);
    }

    /// Puts the page's node first among the last ones opened.
    fn note_recent(&mut self) {
        let key = match &self.page {
            Page::Node(k) if *k != self.ws.home() && !self.ws.is_file(*k) => Some(*k),
            Page::Tag(t) => self.ws.tag_node(t),
            _ => None,
        };
        let Some(id) = key.and_then(|k| self.ws.id(k)).map(str::to_string) else { return };
        let mut ids = self.recent_ids();
        if ids.first() == Some(&id) {
            return;
        }
        ids.retain(|i| *i != id);
        ids.insert(0, id);
        ids.truncate(60);
        self.recent.insert(self.ws.dir.display().to_string(), serde_json::json!(ids));
        self.keep_settings();
    }

    pub fn recent_ids(&self) -> Vec<String> {
        let ids = self.recent.get(&self.ws.dir.display().to_string()).and_then(|v| v.as_array());
        ids.into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    }

    // --- the files -------------------------------------------------------------------

    pub fn save(&mut self) {
        self.changed_at = None;
        match self.ws.save() {
            Ok(Saved { conflicts, merged, twice, .. }) => {
                self.saved_at(self.now);
                self.tell_phone();
                self.seen.clear();
                self.sweep = self.index.is_some().then(|| self.ws.keys().collect());
                if let Ok(mut w) = self.watch.lock() {
                    *w = self.ws.watch();
                }
                if let Some(path) = merged.first() {
                    let more = match twice {
                        0 => String::new(),
                        1 => " One row was changed in both, and the other text is in a row after it.".into(),
                        n => format!(" {n} rows were changed in both, and the other texts are in rows after them."),
                    };
                    let text = format!("{path} was changed by another program too. Its changes and yours are both in it.{more}");
                    self.reload();
                    self.say(&text);
                } else if let Some((path, aside)) = conflicts.first() {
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
    pub(crate) fn reload(&mut self) {
        let dir = self.ws.dir.clone();
        let id = match self.page {
            Page::Node(k) if k != self.ws.home() => self.ws.id(k).map(str::to_string),
            _ => None,
        };
        let other = self.other_id();
        let row = self.edit.as_ref().map(|e| (e.row.uid, e.part, e.line.clone()));
        self.keep_version("aleph");
        let copies = self.ws.copies().len();
        let captured = self.capture.is_some();
        self.end_capture(crate::capture::End::Away);
        match Workspace::open(&dir) {
            Ok(ws) => {
                self.ws = ws;
                read_letters(&self.ws, &mut self.letters);
            }
            Err(e) => return self.say(&format!("The folder couldn't be read again: {e}")),
        }
        self.keep_version("outside");
        self.tell_phone();
        if self.ws.copies().len() > copies {
            self.say("Your sync service left a copy of a file written on two computers at once. Settings \u{203a} Storage merges it.");
        }
        self.find_other(other);
        if let Page::Node(_) = self.page {
            self.page = Page::Node(id.and_then(|id| self.ws.find(&id)).unwrap_or(self.ws.home()));
        }
        // The steps back name rows of the outline that was.
        self.back.retain(|p| !matches!(p, Page::Node(_)));
        self.forward.retain(|p| !matches!(p, Page::Node(_)));
        self.edit = None;
        self.graph = None;
        (self.trail, self.trail_again) = (None, None);
        self.reached.take();
        self.map = Default::default();
        self.drag = None;
        self.forget_tabs();
        self.near.clear();
        self.near_asked.clear();
        self.seen.clear();
        self.tree.forget_found();
        self.sweep = self.index.is_some().then(|| self.ws.keys().collect());
        self.leave_gone();
        self.rows = self.rows_of_page();
        if let Some((uid, part, line)) = row
            && let Some(row) = self.rows.iter().find(|r| r.uid == uid).cloned()
        {
            self.edit_row(&row, part, line.caret);
        }
        if captured {
            self.open_capture();
        }
        if let Ok(mut w) = self.watch.lock() {
            *w = self.ws.watch();
        }
    }

    /// Puts a workspace first among those opened.
    pub fn opened(&mut self, dir: &Path) {
        let dir = dir.to_path_buf();
        self.folders.retain(|d| *d != dir);
        self.folders.insert(0, dir);
        self.folders.truncate(8);
    }

    pub fn open_folder(&mut self, dir: &Path, ctx: &egui::Context) {
        self.end_capture(crate::capture::End::Away);
        self.close_side();
        self.save();
        self.keep_version("aleph");
        let empty = std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none());
        match if empty { Workspace::create(dir) } else { Workspace::open(dir) } {
            Ok(ws) => {
                self.ws = ws;
                self.opened(dir);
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
                self.pane = None;
                self.apply_look(ctx);
            }
            Err(e) => self.say(&e.to_string()),
        }
    }

    /// Starts the index by meaning for this workspace, its files in `data`.
    pub fn start_index(&mut self, data: &Path, ctx: &egui::Context) {
        let c = ctx.clone();
        self.index = Some(Index::start(crate::meaning::model_in(data), crate::meaning::vectors_of(data, &self.ws.dir), move || c.request_repaint()));
        self.index_data = Some(data.to_path_buf());
        self.sweep = Some(self.ws.keys().collect());
    }

    fn tick_index(&mut self, ctx: &egui::Context) {
        self.tick_web(ctx);
        let Some(index) = &mut self.index else { return };
        let mut between = vec![];
        let mut news = false;
        for s in index.said() {
            let keys = |v: Vec<(String, f32)>| v.into_iter().filter_map(|(id, s)| Some((self.ws.find(&id)?, s))).collect::<Vec<_>>();
            match s {
                Said::Between(ends, scores) => between.push((ends, scores)),
                Said::Found(text, v) => {
                    let v = keys(v);
                    let ids = |v: &[(Key, f32)]| v.iter().map(|n| n.0).collect::<Vec<_>>();
                    let was = self.ws.answers.borrow_mut().found.insert(text, v.clone());
                    news |= was.map(|w| ids(&w)) != Some(ids(&v));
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
        if news {
            self.tell_phone();
        }
        for (ends, scores) in between {
            self.trail_scores(&ends, &scores);
        }
        let Some(index) = self.index.as_mut().filter(|i| i.is_there()) else { return };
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
                let hash = crate::meaning::hash_of(&text);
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
        // What is typed anywhere, before it is a node's.
        ctx.input(|i| {
            for e in &i.events {
                if let egui::Event::Text(t) | egui::Event::Paste(t) | egui::Event::Ime(egui::ImeEvent::Commit(t)) = e {
                    self.letters.read(t);
                }
            }
        });
        self.letters.settle(ctx);
        self.tend_api();
        self.now = ctx.input(|i| i.time);
        if self.mode == crate::settings::Mode::Auto && ctx.system_theme().is_some_and(|s| (s == egui::Theme::Dark) != self.theme.dark) {
            self.apply_look(ctx);
        }
        self.tick_index(ctx);
        self.tick_world(ctx);
        self.tick_spell(ctx);
        self.tick_trail();
        self.tick_hotkey();
        self.tick_keep();
        self.tick_covers(ctx);
        self.tick_history(self.now);
        self.tick_phone(ctx);
        if self.unkept.is_some() {
            ctx.request_repaint_after(Duration::from_secs(31));
        }
        if self.outside.swap(false, Ordering::Relaxed) && self.ws.changed_outside() {
            if self.ws.is_dirty() {
                self.save();
            }
            if self.ws.changed_outside() {
                self.reload();
                self.apply_look(ctx);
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
        self.unlinked_old = Some(self.now);
        // Typing builds its own row; whatever else changed may reach any.
        if typing.is_none() {
            read_letters(&self.ws, &mut self.letters);
            self.ws.settle_built(None);
        }
        self.ws.commit(typing);
        self.changed_at = Some(self.now);
    }

    // --- the rows ----------------------------------------------------------------------

    /// The nodes that say a node's name with no link, read again once typing rests.
    pub(crate) fn unlinked(&self, key: Key) -> Vec<Key> {
        if self.looking {
            return vec![];
        }
        let mut kept = self.unlinked.borrow_mut();
        let old = self.unlinked_old.is_some_and(|at| self.now - at > 0.6);
        match &*kept {
            Some((k, all)) if *k == key && !old => all.iter().copied().filter(|k| self.ws.get(*k).is_some()).collect(),
            _ => kept.insert((key, self.ws.unlinked(key))).1.clone(),
        }
    }

    pub fn results(&self, node: Key) -> Result<Vec<Key>, String> {
        search::run(&self.ws, node, self.ws.block(node).query.as_deref().unwrap_or("{}"))
    }

    pub fn has_rows(&self, node: Key) -> bool {
        let b = self.ws.block(node);
        self.ws.rows(node).next().is_some() || b.is_search() || self.has_fields(node) || self.formula_list(node).is_some()
    }

    /// The list a formula's row comes to, to show under it.
    pub(crate) fn formula_list(&self, node: Key) -> Option<formula::eval::List> {
        if !self.is_formula(node) {
            return None;
        }
        match self.ws.value_of(node) {
            formula::eval::Arg::Many(l) if !l.items.is_empty() => Some(l),
            _ => None,
        }
    }

    pub fn has_fields(&self, node: Key) -> bool {
        let b = self.ws.block(node);
        !b.properties.is_empty() || self.ws.node(node).children.iter().any(|k| self.ws.block(*k).kind.as_deref() == Some("properties")) || self.ws.carried(node).any(|t| !self.ws.tag_fields(t).is_empty())
    }

    /// Reads the rows again after a change that isn't typing, the caret kept.
    pub fn refresh(&mut self) {
        self.unlinked.take();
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
                (new.shut, new.deleting, new.last) = (e.shut, e.deleting, e.last);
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
        if self.ws.get(row.node).is_none() || (self.ws.is_trashed(row.node) && !self.capturing) {
            return;
        }
        self.selected.clear();
        let mut line = self.line_of(row.node, part);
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
            upstream: None,
            pick: None,
            shut: true,
            since: self.now,
            deleting: false,
            last: self.now,
            tools: false,
            dragging: false,
            was: self.text_now(row.node, part),
        });
    }

    /// Leaves the row being edited. One left empty goes; with something to
    /// redo it stays, since an undo may be what emptied it.
    pub fn end_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        self.ws.settle_built(None);
        self.ws.commit(Some(e.row.node));
        self.ws.end_typing();
        if e.part == Part::Text && self.ws.get(e.row.node).is_some() {
            let now = self.text_now(e.row.node, e.part);
            if now != e.was && !self.capturing {
                self.preview_new(&e.was, &now, &self.ctx.clone());
            }
        }
        if e.part != Part::Text || self.ws.can_redo() || !self.is_spent(&e.row) {
            return;
        }
        if !self.ws.take_back(e.row.key) {
            if e.row.key != e.row.node {
                self.ws.remove(e.row.node);
                self.ws.remove(e.row.key);
            } else {
                self.ws.delete(e.row.key);
            }
        }
        self.done(None);
        // The pane beside may show the row that went.
        self.leave_gone();
        self.rows = self.rows_of_page();
    }

    /// Lets the caret go from a row whose own page opens now.
    pub fn let_go(&mut self, page: &Page) {
        if matches!(page, Page::Node(k) if self.edit.as_ref().is_some_and(|e| e.row.node == *k)) {
            self.edit = None;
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
    pub(crate) fn typed(&mut self) {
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
        // Alone in a row, these make it something else.
        let becomes = match raw.as_str() {
            "?" => Some("search"),
            "```" => Some("code"),
            _ => None,
        };
        if becomes.is_some() && !self.capturing && plain && before.task.is_none() && e.part == Part::Text {
            self.ws.end_typing();
            self.ws.set_text(node, "");
            self.ws.turn_into(node, becomes);
            self.done(None);
            return self.refresh();
        }
        // `name::` typed first makes the row a field of the row above it.
        if plain && !self.capturing && e.part == Part::Text && self.typed_field(&raw, &before.content) {
            return;
        }
        let Some(e) = &mut self.edit else { return };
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
        if (plain && !self.capturing && before.task.is_none() && formula::begins(&raw)) || (formula && (!raw.contains('=') || raw.starts_with("=="))) {
            self.ws.set_setting(node, "KIND", (!formula).then_some("formula"));
            let kind = if formula { Kind::Rich } else { Kind::Plain };
            let (caret, text) = (e.line.caret, raw.replace(inline::ZWSP, ""));
            e.line = Line::of(&text, kind);
            e.line.place(caret, false);
            e.shut = formula;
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

    /// The second colon of `name::`: a bare row goes and its field asks for a
    /// value; one with more to it becomes the value. False leaves the text.
    fn typed_field(&mut self, raw: &str, before: &str) -> bool {
        let Some((name, rest)) = Workspace::field_prefix(raw) else { return false };
        // Typed now, by one key: a paste, or a line that had it, stays as it is.
        let Some(at) = raw.find("::") else { return false };
        let Some(e) = &self.edit else { return false };
        if e.line.caret != raw[..at].chars().count() + 2 || format!("{}{}", &raw[..=at], &raw[at + 2..]).trim_end() != before.trim_end() {
            return false;
        }
        let row = e.row.clone();
        let Some((parent, _)) = self.ws.place(row.key).filter(|p| !row.found && row.key == row.node && !self.ws.is_file(p.0)) else { return false };
        let (name, rest) = (name.to_string(), rest.to_string());
        let above = self.rows.iter().position(|r| r.uid == row.uid).and_then(|i| self.rows.get(i.checked_sub(1)?)).map(|r| r.uid);
        // Undo gives the text back as it was typed.
        self.ws.set_text(row.node, raw);
        self.done(Some(row.node));
        let bare = rest.is_empty() && self.ws.rows(row.node).next().is_none() && self.ws.block(row.node).note.is_empty();
        self.ws.end_typing();
        let known = self.ws.definitions().iter().any(|d| d.name.eq_ignore_ascii_case(&name));
        let field = self.ws.ensure_field(&name, "free");
        if !known && let Some(k) = self.ws.find(&field) {
            self.ws.set_setting(k, "MULTI", None);
        }
        if bare {
            self.ws.delete(row.key);
        } else if !self.ws.row_into_field(row.node, &field, &rest) {
            self.say(&format!("“{name}” can't take this row as its value."));
            return false;
        }
        self.done(None);
        match above {
            Some(uid) => self.edit_new(uid, usize::MAX),
            None => {
                self.edit = None;
                self.refresh();
            }
        }
        if bare {
            self.ask(crate::ask::Ask::Value(parent, field));
        }
        true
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
        // The nearest of the two leads: `/add tag` has no `#`, and a tag no `/`.
        if let Some((from, typed)) = e.line.trigger('/').filter(|(_, t)| !formula && !t.contains(['/', '#'])) {
            let words = search::fold(&typed);
            let fits = |name: &str| words.split_whitespace().all(|w| search::fold(name).contains(w));
            let mut out: Vec<Offer> = self.row_actions(&e.row).into_iter().filter(|a| fits(a.name)).map(|a| Offer::Run(a.id, a.name, a.keys)).collect();
            // Those that begin with what is typed come first.
            out.sort_by_key(|o| !matches!(o, Offer::Run(_, n, _) if search::fold(n).starts_with(&words)));
            out.truncate(9);
            return (!out.is_empty()).then_some((from, out));
        }
        let (from, typed, _) = e.line.hash().filter(|_| !formula)?;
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
        let at = line.atoms()[..line.caret].iter().rposition(|a| a.is('['));
        if let Some(at) = at {
            let own = line.atoms().get(at + 1).is_some_and(|a| a.is('@'));
            let from = at + 1 + usize::from(own);
            let typed: Option<String> = line.atoms()[from.min(line.caret)..line.caret].iter().map(|a| if let Atom::Char(c, _) = a { Some(*c) } else { None }).collect();
            if let Some(typed) = typed.filter(|t| !t.contains(']')) {
                let low = search::fold(typed.trim());
                let fields = self.ws.definitions().into_iter().filter(|d| search::fold(&d.name).contains(&low)).take(8).map(|d| Offer::Field(d.key)).collect();
                return Some((from, fields));
            }
        }
        let (from, typed) = line.word()?;
        if from == 0 || line.atoms()[..from].iter().filter(|a| a.is('"')).count() % 2 == 1 || !line.atoms()[..from].iter().any(|a| a.is('=')) {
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
        let mut out: Vec<Offer> = words.into_iter().chain(calls).filter(|(n, _)| n.starts_with(&up) && *n != up).take(8).map(|(n, w)| Offer::Call(n, w)).collect();
        // Then the nodes it may mean. One whose value comes from this formula would only make a ring.
        if typed.chars().count() > 1
            && let Some(me) = self.edit.as_ref().map(|e| e.row.node)
        {
            let fits = |k: &Key| !self.ws.is_file(*k) && !self.reads(*k, me);
            out.extend(search::find(&self.ws, &typed, 12).into_iter().filter(fits).take(5).map(Offer::Node));
        }
        Some((from, out))
    }

    /// Whether a node's value is worked out from another's, near or far.
    fn reads(&self, key: Key, from: Key) -> bool {
        let mut open = vec![key];
        let mut seen = HashSet::new();
        while let Some(k) = open.pop() {
            if k == from {
                return true;
            }
            if seen.insert(k) && self.is_formula(k) {
                open.extend(inline::node_ids(&self.ws.block(k).content).filter_map(|id| self.ws.find(&id)));
            }
        }
        false
    }

    pub fn take(&mut self, from: usize, offer: Offer, ctx: &egui::Context) {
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
            Offer::Run(id, ..) => {
                if let Some(e) = &mut self.edit {
                    e.line.replace_back_to(from, "");
                    e.shut = true;
                }
                self.typed();
                return self.run(id, ctx);
            }
            Offer::Tag(tag) => {
                // The text loses the name typed before the tag files the node.
                if let Some(e) = &mut self.edit {
                    e.line.replace_back_to(from, "");
                    e.pick = None;
                    let raw = e.line.raw();
                    self.ws.set_text(node, &raw);
                }
                self.ws.add_tag(node, &tag);
                self.last = Some(crate::actions::Last::Tag(tag, true));
                self.done(None);
                return self.refresh();
            }
        };
        if let Some(e) = &mut self.edit {
            e.line.replace_back_to(from, &raw);
            e.pick = None;
        }
        self.typed();
        self.ws.end_typing();
    }

    pub fn beside(&self, uid: u64, step: isize) -> Option<Row> {
        let i = self.rows.iter().position(|r| r.uid == uid)?;
        self.rows.get(i.checked_add_signed(step)?).cloned()
    }

    pub(crate) fn step_row(&mut self, step: isize, goal: Option<f32>) -> bool {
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

    pub fn tick_task(&mut self, node: Key, make: bool) {
        let task = match self.ws.block(node).task {
            None if make => Some(Task::Todo),
            None => return,
            Some(Task::Todo) => Some(Task::Done),
            Some(Task::Done) => Some(Task::Todo),
        };
        self.ws.end_typing();
        let moves = task == Some(Task::Done) && self.ws.repeats(node);
        self.ws.set_box(node, task);
        self.done(None);
        if moves {
            self.say("It repeats, so its dates moved on.");
        }
    }

    /// Copies files into the workspace's `assets` and names each in a row.
    /// A place for a new file in the folder's assets: its path as a link has it, and where it is.
    /// One already there keeps its name, and this one gets a number.
    pub(crate) fn free_asset(&self, name: &str) -> std::io::Result<(String, PathBuf)> {
        let dir = self.ws.dir.join("assets");
        std::fs::create_dir_all(&dir)?;
        let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(a, b)| (a, format!(".{b}")));
        let free = (1..).map(|n| if n == 1 { name.to_string() } else { format!("{stem}-{n}{ext}") }).find(|n| !dir.join(n).exists()).unwrap_or_default();
        Ok((format!("assets/{free}"), dir.join(free)))
    }

    pub fn attach(&mut self, at: Option<&Row>, paths: &[PathBuf]) {
        let mut links = vec![];
        for from in paths {
            let Some(name) = from.file_name().map(|n| n.to_string_lossy().replace(['[', ']'], "_")) else { continue };
            match self.free_asset(&name).and_then(|(path, at)| std::fs::copy(from, at).map(|_| path)) {
                Ok(path) => links.push(format!("[[file:{path}][{name}]]")),
                Err(e) => self.say(&format!("{name} couldn't be copied: {e}")),
            }
        }
        if self.capturing {
            // The draft is one row, so a file goes into its words.
            return self.put_words(&links.join(" "), true);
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

    pub fn undo(&mut self, forward: bool) {
        if self.capturing && !self.edit.as_ref().is_some_and(|e| self.ws.steps_on(e.row.node, forward)) {
            return;
        }
        let kept = self.edit.as_ref().map(|e| (e.row.uid, e.part));
        let row = if forward { self.ws.redo() } else { self.ws.undo() };
        self.changed_at = Some(self.now);
        self.edit = None;
        self.graph = None;
        self.map_stale();
        self.selected.clear();
        self.leave_gone();
        self.rows = self.rows_of_page();
        let to = row.and_then(|k| Some((k, self.rows.iter().find(|r| r.node == k || r.key == k).cloned()?)));
        if let Some((k, r)) = to {
            // The caret goes to where the text changed.
            let was = self.ws.said_before(k, forward).cloned();
            let noted = was.as_ref().is_some_and(|w| w.note != self.ws.block(k).note && w.content == self.ws.block(k).content && !self.ws.block(k).note.is_empty());
            let part = if noted { Part::Note } else { Part::Text };
            let now = self.line_of(r.node, part);
            let caret = was.map_or(usize::MAX, |w| {
                let then = Line::of(if noted { &w.note } else { &w.content }, now.kind());
                let same = now.atoms().iter().rev().zip(then.atoms().iter().rev()).take_while(|(a, b)| a == b).count();
                now.len() - same.min(now.len())
            });
            self.edit_row(&r, part, caret);
            self.changed = Some((r.uid, self.now));
        } else if let Some((r, part)) = kept.and_then(|(u, p)| Some((self.row(u)?, p))) {
            self.edit_row(&r, part, usize::MAX);
        }
    }

    pub fn toggle(&mut self, uid: u64) {
        if !self.open.remove(&uid) {
            self.open.insert(uid);
        }
    }

    /// Puts the dragged row before, after or inside another.
    pub fn drop_row(&mut self, on: &Row, place: crate::outline::Drop, copy: bool) {
        let Some(row) = self.drag.take() else { return };
        // One of several chosen brings the others.
        let rows = if self.selected.contains(&row.uid) { self.targets() } else { vec![row] };
        if rows.iter().any(|r| r.uid == on.uid || r.found) {
            return;
        }
        let (parent, mut at) = match place {
            // Into a shut row as its last, and it stays shut.
            crate::outline::Drop::Inside => (on.node, if self.open.contains(&on.uid) { 0 } else { usize::MAX }),
            _ => match self.ws.place(on.key) {
                Some((p, i)) => (p, if place == crate::outline::Drop::After { i + 1 } else { i }),
                None => return,
            },
        };
        self.edit = None;
        self.ws.end_typing();
        let mut any = false;
        for r in &rows {
            if copy {
                if let Some(new) = self.ws.place_also(r.node, parent, at) {
                    any = true;
                    at = self.ws.place(new).map_or(at, |p| p.1 + 1);
                }
            } else if self.ws.move_to(r.key, parent, at) {
                any = true;
                at = self.ws.place(r.key).map_or(at, |p| p.1 + 1);
            }
        }
        if any {
            self.done(None);
            self.selected.clear();
        } else {
            self.ring(on.uid);
            self.say("A node can't go inside itself.");
        }
    }
}

impl eframe::App for Aleph {
    /// Runs with the window hidden too, where the capture still has to open and draw.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().visible()) == Some(false) {
            self.tick(ctx);
            self.capture_window(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.show(ui);
        // A caret that went away with its page: a screen reader is told of the focus, and has to find it.
        let ctx = ui.ctx();
        if let Some(id) = ctx.memory(|m| m.focused()).filter(|id| !ctx.viewport(|v| v.this_pass.widgets.contains(*id))) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.end_capture(crate::capture::End::Away);
        if self.ws.is_dirty() {
            self.save();
        }
        self.keep_version("aleph");
        self.end_phone();
    }
}
