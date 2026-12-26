//! The workspace: its files as a tree of headings, the edits a person makes
//! on it, their undo, and the save.
//!
//! Every heading keeps the exact lines it was read from. A save joins them
//! again, so a file nobody edited is written back byte for byte, and an edit
//! shows in a diff as the lines it changed and no others.

use crate::dates;
use crate::inline;
use crate::line::Line;
use crate::org::{self, Block, Task};
use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

pub const HOME_ID: &str = "00000000-0000-0000-0000-000000000008";
/// The files that hold one of Root's own nodes, with the node's id and name
/// (`packages/org/src/folder.ts`).
const ANCHORS: [(&str, &str, &str); 6] = [
    ("home.org", HOME_ID, "Home"),
    ("library.org", "00000000-0000-0000-0000-000000000002", "Library"),
    ("calendar.org", "00000000-0000-0000-0000-000000000003", "Calendar"),
    ("tags.org", "00000000-0000-0000-0000-000000000004", "Tags"),
    ("properties.org", "00000000-0000-0000-0000-000000000005", "Properties"),
    ("favorites.org", "00000000-0000-0000-0000-000000000006", "Favorites"),
];
/// What the Trash holds, as Org (`workspace-trash.ts`).
pub const TRASH: &str = ".aleph/trash.org";
const MARK: &str = "# Written by Aleph: ";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u32);

#[derive(Clone, Debug)]
pub struct Node {
    /// What follows the stars, newline included. Empty for a file's own node.
    head: String,
    /// The lines under the heading; for a file's own node, those before its first heading.
    pub(crate) body: String,
    /// Stars beyond the one more than its parent's that a child needs.
    gap: usize,
    pub parent: Option<Key>,
    pub children: Vec<Key>,
    pub block: Rc<Block>,
    /// Whether it is in the Trash, as every row under one that is.
    trashed: bool,
}

struct File {
    path: String,
    root: Key,
    /// The line Aleph ends a file with, naming the version it wrote. Kept as it
    /// was read: Aleph then takes this program's edit as it takes one from Emacs.
    mark: String,
    /// What the disk held when last read or written; `None` for a file not there yet.
    disk: Option<(u64, Option<SystemTime>)>,
    /// The text the disk held, once something in it was edited: what a
    /// change made outside meanwhile is measured against.
    base: Option<String>,
}

/// A group of edits undone together.
#[derive(Default)]
struct Step {
    before: HashMap<Key, Option<Node>>,
    /// Typing in one row joins the step before it when both name the same row.
    typing: Option<Key>,
}

pub struct Workspace {
    pub dir: PathBuf,
    nodes: Vec<Option<Node>>,
    files: Vec<File>,
    by_id: HashMap<String, Key>,
    by_tag: BTreeMap<String, BTreeSet<Key>>,
    /// The headings that link to an id.
    refs: HashMap<String, BTreeSet<Key>>,
    /// The placement lines that stand for an id.
    placed: HashMap<String, BTreeSet<Key>>,
    dirty: BTreeSet<Key>,
    step: Step,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Files in the folder the layout doesn't name. Never written.
    pub left_out: Vec<String>,
    pub answers: std::cell::RefCell<crate::meaning::Answers>,
    pub(crate) computed: crate::formula::Computed,
    /// The headings made here since they were last asked for.
    pub(crate) made: Vec<Key>,
    pub settings: crate::settings::Settings,
    /// The app that writes, when it isn't the person: what it makes and changes says so.
    pub actor: Option<String>,
    /// Whether a tag builds its rows' text.
    pub(crate) builds: std::cell::Cell<bool>,
}

/// What a save did.
#[derive(Debug, Default)]
pub struct Saved {
    pub written: Vec<String>,
    /// Files that changed on disk since they were read. They are left as they
    /// are, and what was edited here is beside them under the second name.
    pub conflicts: Vec<(String, String)>,
    /// Files changed on disk whose changes and yours are now both in them.
    /// The workspace has to be read again.
    pub merged: Vec<String>,
    /// Rows changed on both sides, whose other text is in a row after them.
    pub twice: usize,
}

fn fingerprint(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// The Calendar's levels, as Settings names them.
pub const LEVELS: [&str; 3] = ["year", "month", "day"];

fn is_year(stem: &str) -> bool {
    stem.len() == 4 && stem.bytes().all(|b| b.is_ascii_digit())
}

fn year_top(year: i32) -> String {
    format!(":PROPERTIES:\n:ID: {}\n:END:\n#+title: {year}\n", dates::year_id(year))
}

fn is_month(stem: &str) -> bool {
    stem.split_once('-').is_some_and(|(y, m)| {
        y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()) && m.len() == 2 && m.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
    })
}

/// Whether a path is one Aleph's layout names (`namedByLayout`).
pub fn named_by_layout(path: &str) -> bool {
    if path == TRASH || ANCHORS.iter().any(|(p, ..)| *p == path) {
        return true;
    }
    let Some(stem) = path.strip_suffix(".org") else { return false };
    match stem.split_once('/') {
        Some(("calendar", s)) => is_month(s) || (is_year(s)),
        Some(("library", s)) => is_month(s),
        _ => false,
    }
}

/// The file a sync service made this one a second copy of, when both computers
/// had written it: `home (conflicted copy 2026-12-26).org`,
/// `home.sync-conflict-20261226-031500-ABCDEFG.org`, `home 2.org`. This
/// program's own copies are named so too.
pub fn copied_from(path: &str) -> Option<String> {
    let stem = path.strip_suffix(".org")?;
    let end = stem.strip_suffix(')').and_then(|s| s.rfind(" (")).or_else(|| stem.find(".sync-conflict-")).or_else(|| stem.rfind(' ').filter(|i| stem[i + 1..].bytes().all(|b| b.is_ascii_digit())))?;
    let of = format!("{}.org", &stem[..end]);
    named_by_layout(&of).then_some(of)
}

fn split_mark(text: &str) -> (&str, &str) {
    let len = MARK.len() + 41;
    if text.len() >= len && text.is_char_boundary(text.len() - len) {
        let (body, mark) = text.split_at(text.len() - len);
        let hex = mark.strip_prefix(MARK).and_then(|m| m.strip_suffix('\n'));
        if (body.is_empty() || body.ends_with('\n')) && hex.is_some_and(|h| h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
            return (body, mark);
        }
    }
    (text, "")
}

/// A file's own lines read as its node's: the drawer, `#+title:`, the rest its note.
fn read_top(path: &str, top: &str) -> Block {
    let anchor = ANCHORS.iter().find(|(p, ..)| *p == path);
    let lines: Vec<&str> = org::lines(top).collect();
    let open = lines.iter().position(|l| l.trim() == ":PROPERTIES:").unwrap_or(0);
    let is_title = |l: &&str| l.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("#+title:"));
    let own = &lines[open..];
    let title = own.iter().find(|l| is_title(l)).map(|l| l[8..].trim());
    let body: String = own.iter().filter(|l| !is_title(l)).copied().collect();
    let mut b = org::read_block("", &body);
    b.content = title.unwrap_or(anchor.map_or(path, |a| a.2)).to_string();
    b.id = b.id.or_else(|| anchor.map(|a| a.1.to_string()));
    b.placement = None;
    b
}

impl Workspace {
    fn empty(dir: PathBuf) -> Self {
        Self {
            dir,
            nodes: vec![],
            files: vec![],
            by_id: HashMap::new(),
            by_tag: BTreeMap::new(),
            refs: HashMap::new(),
            placed: HashMap::new(),
            dirty: BTreeSet::new(),
            step: Step::default(),
            undo: vec![],
            redo: vec![],
            left_out: vec![],
            answers: Default::default(),
            computed: Default::default(),
            made: vec![],
            builds: Default::default(),
            settings: Default::default(),
            actor: None,
        }
    }

    /// A workspace as a version held it, to look at: `dir` is where its images are.
    pub fn of_texts(dir: &Path, texts: &BTreeMap<String, String>) -> Self {
        let mut ws = Self::empty(dir.to_path_buf());
        for (path, text) in texts.iter().filter(|(p, _)| named_by_layout(p)) {
            ws.read_file(path.clone(), text, Some((fingerprint(text), None)));
        }
        ws.ensure_file("home.org", &format!(":PROPERTIES:\n:ID: {HOME_ID}\n:END:\n#+title: Home\n"));
        ws
    }

    pub fn open(dir: &Path) -> io::Result<Self> {
        let mut ws = Self::empty(plain_path(dir.canonicalize()?));
        ws.settings = crate::settings::Settings::open(&ws.dir);
        crate::formula::use_marks(ws.settings.marks());
        if !ws.dir.join("home.org").is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "This folder has no home.org, so it isn't an Aleph workspace."));
        }
        let mut paths = vec![];
        for sub in ["", "calendar", "library", ".aleph"] {
            let Ok(entries) = std::fs::read_dir(ws.dir.join(sub)) else { continue };
            for e in entries {
                let name = e?.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || !name.ends_with(".org") {
                    continue;
                }
                let path = if sub.is_empty() { name } else { format!("{sub}/{name}") };
                if named_by_layout(&path) {
                    paths.push(path);
                } else if sub != ".aleph" {
                    ws.left_out.push(path);
                }
            }
        }
        paths.sort();
        ws.left_out.sort();
        for path in paths {
            let at = ws.dir.join(&path);
            let text = std::fs::read_to_string(&at).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
            let modified = std::fs::metadata(&at)?.modified().ok();
            ws.read_file(path, &text, Some((fingerprint(&text), modified)));
        }
        Ok(ws)
    }

    fn read_file(&mut self, path: String, text: &str, disk: Option<(u64, Option<SystemTime>)>) -> Key {
        let (body, mark) = split_mark(text);
        let root = self.add(Node {
            head: String::new(),
            body: String::new(),
            gap: 0,
            parent: None,
            children: vec![],
            block: Rc::default(),
            trashed: path == TRASH,
        });
        let mut open: Vec<(usize, Key)> = vec![(0, root)];
        for line in org::lines(body) {
            let level = org::heading_level(line);
            if level == 0 {
                let cur = open[open.len() - 1].1;
                self.node_mut(cur).body.push_str(line);
                continue;
            }
            while open[open.len() - 1].0 >= level {
                open.pop();
            }
            let (above, parent) = open[open.len() - 1];
            let key = self.add(Node {
                head: line[level..].to_string(),
                body: String::new(),
                gap: level - above - 1,
                parent: Some(parent),
                children: vec![],
                block: Rc::default(),
                trashed: path == TRASH,
            });
            self.node_mut(parent).children.push(key);
            open.push((level, key));
        }
        self.files.push(File { path, root, mark: mark.to_string(), disk, base: None });
        for key in self.subtree(root) {
            self.read_node(key);
            self.index(key, true);
        }
        root
    }

    fn add(&mut self, node: Node) -> Key {
        self.nodes.push(Some(node));
        Key(self.nodes.len() as u32 - 1)
    }

    fn node_mut(&mut self, key: Key) -> &mut Node {
        self.nodes[key.0 as usize].as_mut().expect("a key in use names a node")
    }

    pub fn get(&self, key: Key) -> Option<&Node> {
        self.nodes.get(key.0 as usize)?.as_ref()
    }

    pub fn node(&self, key: Key) -> &Node {
        self.get(key).expect("a key in use names a node")
    }

    pub fn block(&self, key: Key) -> &Rc<Block> {
        &self.node(key).block
    }

    pub fn len(&self) -> usize {
        self.nodes.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn read_node(&mut self, key: Key) {
        let file = self.files.iter().find(|f| f.root == key).map(|f| f.path.clone());
        let n = self.node_mut(key);
        n.block = Rc::new(match file {
            Some(path) => read_top(&path, &n.body),
            None => org::read_block(&n.head, &n.body),
        });
    }

    fn index(&mut self, key: Key, add: bool) {
        // What the Trash holds is found nowhere. A step touches every row it
        // moves in or out, so each is asked where it was and where it is.
        if self.is_trashed(key) {
            return;
        }
        let Some(b) = self.get(key).map(|n| n.block.clone()) else { return };
        if let Some(id) = &b.id {
            if add {
                self.by_id.entry(id.clone()).or_insert(key);
            } else if self.by_id.get(id) == Some(&key) {
                self.by_id.remove(id);
            }
        }
        for tag in &b.tags {
            let set = self.by_tag.entry(tag.clone()).or_default();
            if add { set.insert(key) } else { set.remove(&key) };
            if set.is_empty() {
                self.by_tag.remove(tag);
            }
        }
        if let Some(id) = &b.placement {
            let set = self.placed.entry(id.clone()).or_default();
            if add { set.insert(key) } else { set.remove(&key) };
        }
        // A placement line is where a node stands, not a mention of it, and a
        // code block's text links nothing.
        if b.placement.is_none() && !b.is_code() {
            let values = b.properties.iter().flat_map(|(_, v)| inline::node_ids(v));
            for id in inline::node_ids(&b.content).chain(inline::node_ids(&b.note)).chain(values) {
                let set = self.refs.entry(id).or_default();
                if add { set.insert(key) } else { set.remove(&key) };
            }
        }
    }

    pub fn subtree(&self, key: Key) -> Vec<Key> {
        let mut out = vec![];
        let mut stack = vec![key];
        while let Some(k) = stack.pop() {
            out.push(k);
            stack.extend(self.node(k).children.iter().rev());
        }
        out
    }

    pub fn root_of(&self, key: Key) -> Key {
        let mut k = key;
        while let Some(p) = self.node(k).parent {
            k = p;
        }
        k
    }

    fn file(&self, path: &str) -> Option<&File> {
        self.files.iter().find(|f| f.path == path)
    }

    // --- what the interface asks -------------------------------------------------

    pub fn home(&self) -> Key {
        self.file("home.org").expect("an open workspace has its home").root
    }

    pub fn find(&self, id: &str) -> Option<Key> {
        // A node made in the step still open isn't in the index yet.
        let new = || self.step.before.keys().copied().find(|k| self.get(*k).is_some_and(|n| !n.trashed && n.block.id.as_deref() == Some(id)));
        self.by_id.get(id).copied().or_else(new)
    }

    pub fn id(&self, key: Key) -> Option<&str> {
        self.node(key).block.id.as_deref()
    }

    /// The node a row shows: a placement line's own node, or the row itself.
    pub fn shown(&self, key: Key) -> Key {
        self.node(key).block.placement.as_deref().filter(|_| self.node(key).children.is_empty()).and_then(|id| self.find(id)).unwrap_or(key)
    }

    /// The rows under a node: its headings, without the drawers-as-headings
    /// Aleph keeps for itself (a Properties outline, a tag's Fields).
    pub fn rows(&self, key: Key) -> impl DoubleEndedIterator<Item = Key> + '_ {
        self.node(key).children.iter().copied().filter(|k| !matches!(self.block(*k).kind.as_deref(), Some("properties" | "fields" | "template" | "options")))
    }

    /// A node's name on one line, days as a person reads them.
    pub fn title(&self, key: Key) -> String {
        let b = self.block(self.shown(key));
        if self.home() == key {
            return "Notebook".into();
        }
        if let Some(d) = dates::read_day(&b.content) {
            return dates::day_label(d);
        }
        if b.is_code() { b.content.lines().next().unwrap_or("").to_string() } else { inline::plain(&self.shown_text(self.shown(key))) }
    }

    pub fn path_to(&self, key: Key) -> Vec<Key> {
        let mut out = vec![];
        let mut k = key;
        while let Some(p) = self.node(k).parent {
            out.push(p);
            k = p;
        }
        out.reverse();
        out
    }

    pub fn mentions(&self, key: Key) -> Vec<Key> {
        let Some(id) = self.id(key) else { return vec![] };
        let mut out: Vec<Key> = self.refs.get(id).into_iter().flatten().copied().filter(|k| self.get(*k).is_some()).collect();
        // A value written in a Properties outline is a line that is one link: its holder is what mentions the node.
        for line in self.placed.get(id).into_iter().flatten().filter(|k| self.get(**k).is_some()) {
            let path = self.path_to(*line);
            if let [.., holder, outline, _] = path[..]
                && self.block(outline).kind.as_deref() == Some("properties")
                && self.block(outline).id.is_none()
            {
                out.push(holder);
            }
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn tags(&self) -> impl Iterator<Item = (&str, usize)> {
        self.by_tag.iter().map(|(t, k)| (t.as_str(), k.len()))
    }

    pub fn tagged(&self, tag: &str) -> Vec<Key> {
        let mut keys: Vec<Key> = self.by_tag.get(tag).into_iter().flatten().copied().collect();
        let given: Vec<Key> = LEVELS.iter().filter(|l| self.calendar_tag(l) == Some(tag)).flat_map(|l| self.level_nodes(l)).collect();
        if !given.is_empty() {
            keys.extend(given);
            keys.sort();
            keys.dedup();
        }
        self.newest_first(&mut keys);
        keys
    }

    /// The nodes of a level of the Calendar that a file holds.
    fn level_nodes(&self, level: &str) -> Vec<Key> {
        if level == "day" {
            return self.days().into_iter().map(|d| d.1).collect();
        }
        self.files.iter().map(|f| f.root).filter(|k| self.level_of_calendar(*k) == Some(level)).collect()
    }

    /// Whether a node is a `year`, a `month` or a `day` of the Calendar.
    pub fn level_of_calendar(&self, key: Key) -> Option<&'static str> {
        let n = self.node(key);
        let stem = |k| self.path_of(k).and_then(|p| p.strip_prefix("calendar/")).and_then(|p| p.strip_suffix(".org"));
        match n.parent {
            None => stem(key).and_then(|s| if is_month(s) { Some("month") } else { is_year(s).then_some("year") }),
            Some(p) => (stem(p).is_some() && dates::read_day(&self.block(key).content).is_some()).then_some("day"),
        }
    }

    /// The tag Settings gives every node of a level, while it is a live tag. No file has it on the node.
    pub fn calendar_tag(&self, level: &str) -> Option<&str> {
        let key = self.find(self.settings.calendar_tag(level)?)?;
        (self.node(key).parent == Some(self.file("tags.org")?.root)).then(|| self.block(key).content.as_str())
    }

    /// A node's tags, the one its place in the Calendar gives it too.
    pub fn carried(&self, key: Key) -> impl Iterator<Item = &str> {
        let own = &self.block(key).tags;
        let given = self.level_of_calendar(key).and_then(|l| self.calendar_tag(l)).filter(|t| !own.iter().any(|o| o == t));
        own.iter().map(String::as_str).chain(given)
    }

    pub fn tag_color(&self, tag: &str) -> Option<String> {
        let root = self.file("tags.org")?.root;
        self.node(root).children.iter().map(|k| self.block(*k)).find(|b| b.content == tag)?.color.clone()
    }

    pub fn newest_first(&self, keys: &mut [Key]) {
        keys.sort_by_cached_key(|k| {
            let b = self.block(*k);
            std::cmp::Reverse(dates::created_order(b.created.as_deref(), b.id.as_deref()))
        });
    }

    /// The Library's pages, the newest first.
    pub fn library(&self) -> Vec<Key> {
        let mut keys: Vec<Key> = self
            .files
            .iter()
            .filter(|f| f.path.starts_with("library"))
            .flat_map(|f| self.rows(f.root))
            .filter(|k| self.block(*k).placement.is_none())
            .collect();
        self.newest_first(&mut keys);
        keys
    }

    /// The Calendar's days that have a page, the latest first.
    pub fn days(&self) -> Vec<(NaiveDate, Key)> {
        let mut out: Vec<(NaiveDate, Key)> = self
            .files
            .iter()
            .filter(|f| f.path.starts_with("calendar/"))
            .flat_map(|f| self.node(f.root).children.iter())
            .filter_map(|k| Some((dates::read_day(&self.block(*k).content)?, *k)))
            .collect();
        out.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
        out
    }

    pub fn day(&self, date: NaiveDate) -> Option<Key> {
        self.days().into_iter().find(|(d, _)| *d == date).map(|(_, k)| k)
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.nodes.iter().enumerate().filter(|(_, n)| n.as_ref().is_some_and(|n| !n.trashed)).map(|(i, _)| Key(i as u32))
    }

    pub fn is_file(&self, key: Key) -> bool {
        self.node(key).parent.is_none()
    }

    /// How many stars a heading has in its file.
    pub fn level_of(&self, key: Key) -> usize {
        let n = self.node(key);
        n.parent.map_or(0, |p| self.level_of(p) + 1 + n.gap)
    }

    /// Every file's path and its own node.
    pub fn roots(&self) -> Vec<(String, Key)> {
        self.files.iter().map(|f| (f.path.clone(), f.root)).collect()
    }

    // --- edits -------------------------------------------------------------------

    /// Takes a copy of a node before its first change in this step.
    fn touch(&mut self, key: Key) {
        self.keep_base(key);
        let now = self.nodes[key.0 as usize].clone();
        self.step.before.entry(key).or_insert(now);
        self.computed.clear();
    }

    /// Keeps a file's text as the disk has it, before the first edit since.
    fn keep_base(&mut self, key: Key) {
        let mut root = key;
        loop {
            // A row not in a file yet, or no more, is none of one.
            let Some(n) = self.get(root) else { return };
            let Some(up) = n.parent else { break };
            root = up;
        }
        if let Some(i) = self.files.iter().position(|f| f.root == root && f.base.is_none() && f.disk.is_some())
            && !self.dirty.contains(&root)
        {
            self.files[i].base = Some(self.text_of(&self.files[i]));
        }
    }

    /// Ends a step: what changed since the last one is undone together.
    /// `typing` names the row when the step is text typed in it, so a run of
    /// typing is one step.
    pub fn commit(&mut self, typing: Option<Key>) {
        let mut step = std::mem::take(&mut self.step);
        if step.before.is_empty() {
            return;
        }
        self.reindex(&step);
        self.redo.clear();
        step.typing = typing;
        match self.undo.last_mut() {
            Some(last) if typing.is_some() && last.typing == typing => {
                for (k, n) in step.before {
                    last.before.entry(k).or_insert(n);
                }
            }
            _ => self.undo.push(step),
        }
    }

    /// What changed since the last step joins it, so that one undo takes both.
    pub fn commit_with_last(&mut self) {
        let step = std::mem::take(&mut self.step);
        if step.before.is_empty() {
            return;
        }
        self.reindex(&step);
        match self.undo.last_mut() {
            Some(last) => {
                for (k, n) in step.before {
                    last.before.entry(k).or_insert(n);
                }
            }
            None => self.undo.push(step),
        }
    }

    /// Ends what changed as no step: nothing takes it back. Steps that would
    /// write a node it touched as it was before go with it.
    pub fn commit_apart(&mut self) {
        let step = std::mem::take(&mut self.step);
        self.reindex(&step);
        if self.undo.iter().chain(&self.redo).any(|s| s.before.keys().any(|k| step.before.contains_key(k))) {
            self.undo.clear();
            self.redo.clear();
        }
    }

    /// Makes the next typing a step of its own.
    pub fn end_typing(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.typing = None;
        }
    }

    /// Takes what the index held of a step's nodes out, and what they say now in.
    fn reindex(&mut self, step: &Step) {
        let keys: Vec<Key> = step.before.keys().copied().collect();
        for key in &keys {
            let now = self.nodes[key.0 as usize].take();
            self.nodes[key.0 as usize] = step.before[key].clone();
            self.index(*key, false);
            self.nodes[key.0 as usize] = now;
        }
        for key in &keys {
            if self.get(*key).is_some() {
                self.read_node(*key);
                self.index(*key, true);
                let root = self.root_of(*key);
                if !self.is_loose(root) {
                    self.dirty.insert(root);
                }
            }
        }
    }

    fn swap(&mut self, step: Step) -> Step {
        self.computed.clear();
        for key in step.before.keys() {
            self.keep_base(*key);
        }
        let mut back = Step::default();
        for (key, node) in step.before {
            back.before.insert(key, std::mem::replace(&mut self.nodes[key.0 as usize], node));
        }
        self.reindex(&back);
        back
    }

    /// Undoes the last step; one of the rows it was about, if any is left.
    pub fn undo(&mut self) -> Option<Key> {
        self.commit(None);
        let step = self.undo.pop()?;
        let back = self.swap(step);
        let row = self.changed_row(&back);
        self.redo.push(back);
        row
    }

    /// Whether the last step made a row, which nothing was done to since. The
    /// step is taken back, as if the key had not been pressed.
    pub fn take_back(&mut self, key: Key) -> bool {
        self.commit(None);
        if !self.undo.last().is_some_and(|s| matches!(s.before.get(&key), Some(None))) {
            return false;
        }
        if let Some(step) = self.undo.pop() {
            self.swap(step);
        }
        true
    }

    /// What a row said before the last undo, or the last redo.
    pub fn said_before(&self, key: Key, redone: bool) -> Option<&Block> {
        let step = if redone { self.undo.last() } else { self.redo.last() }?;
        step.before.get(&key)?.as_ref().map(|n| &*n.block)
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn redo(&mut self) -> Option<Key> {
        let step = self.redo.pop()?;
        let back = self.swap(step);
        let row = self.changed_row(&back);
        self.undo.push(back);
        row
    }

    /// A node of its own that no file holds.
    pub(crate) fn add_loose(&mut self) -> Key {
        self.add(Node { head: String::new(), body: String::new(), gap: 0, parent: None, children: vec![], block: Rc::default(), trashed: true })
    }

    /// Whether a node is in no file.
    pub fn is_loose(&self, key: Key) -> bool {
        self.path_of(self.root_of(key)).is_none()
    }

    /// Whether the next undo, or redo, is about a row.
    pub fn steps_on(&self, key: Key, forward: bool) -> bool {
        (!forward && self.step.before.contains_key(&key)) || (if forward { &self.redo } else { &self.undo }).last().is_some_and(|s| s.before.contains_key(&key))
    }

    /// Takes a loose node's rows out of every step.
    pub(crate) fn forget_steps(&mut self, holder: Key) {
        let gone = self.subtree(holder);
        for steps in [&mut self.undo, &mut self.redo] {
            for s in steps.iter_mut() {
                gone.iter().for_each(|k| drop(s.before.remove(k)));
            }
            steps.retain(|s| !s.before.is_empty());
        }
    }

    pub fn drop_loose(&mut self, holder: Key) {
        self.commit(None);
        self.forget_steps(holder);
        for k in self.subtree(holder) {
            self.nodes[k.0 as usize] = None;
        }
    }

    fn changed_row(&self, step: &Step) -> Option<Key> {
        let differs = |k: &&Key| {
            let now = self.get(**k);
            now.is_some_and(|n| step.before[*k].as_ref().is_none_or(|b| b.head != n.head || b.body != n.body))
        };
        step.before.keys().filter(differs).min().copied().or_else(|| step.before.keys().filter(|k| self.get(**k).is_some_and(|n| n.parent.is_some())).min().copied())
    }

    /// Reads a node again after its lines changed, so the next edit in the
    /// same step sees them.
    fn changed(&mut self, key: Key) {
        self.read_node(key);
        let b = self.block(key).clone();
        if b.has_drawer && org::lines(&self.node(key).body).any(|l| l.trim_start().starts_with(":UPDATED:")) {
            let body = org::with_key(&self.node(key).body, b.kind.as_deref(), "UPDATED", &dates::timestamp(chrono::Local::now()));
            self.node_mut(key).body = body;
        }
    }

    pub(crate) fn write_text(&mut self, key: Key, raw: &str) {
        let b = self.block(key).clone();
        if self.is_file(key) || b.content == raw {
            return;
        }
        self.touch(key);
        if b.is_code() {
            let body = org::with_code(&self.node(key).body, raw);
            self.node_mut(key).body = body;
        } else if b.is_quote() {
            let body = org::with_quote(&self.node(key).body, raw);
            self.node_mut(key).body = body;
        } else {
            self.node_mut(key).head = org::write_heading(raw, b.task, &b.tags);
        }
        self.changed(key);
        self.mark_writer(key);
    }

    pub fn set_note(&mut self, key: Key, note: &str) {
        let b = self.block(key).clone();
        if self.is_file(key) || b.note == org::normalize_note(note) {
            return;
        }
        self.touch(key);
        let body = org::with_note(&self.node(key).body, b.kind.as_deref(), note);
        self.node_mut(key).body = body;
        self.changed(key);
    }

    pub fn set_task(&mut self, key: Key, task: Option<Task>) {
        let b = self.block(key).clone();
        if self.is_file(key) || b.is_code() || b.is_quote() {
            return;
        }
        self.touch(key);
        self.node_mut(key).head = org::write_heading(&b.content, task, &b.tags);
        if (task == Some(Task::Done)) != (b.task == Some(Task::Done)) {
            self.end_line(key);
            let at = (task == Some(Task::Done)).then(|| dates::timestamp(chrono::Local::now()));
            let body = org::with_closed(&self.node(key).body, at.as_deref());
            self.node_mut(key).body = body;
        }
        self.changed(key);
    }

    pub fn set_tags(&mut self, key: Key, tags: &[String]) {
        let b = self.block(key).clone();
        if self.is_file(key) {
            return;
        }
        self.touch(key);
        let text = if b.is_code() || b.is_quote() { "" } else { b.content.as_str() };
        self.node_mut(key).head = org::write_heading(text, b.task, tags);
        self.changed(key);
    }

    /// A node's id, one given to it when it has none.
    pub fn ensure_id(&mut self, key: Key) -> String {
        if let Some(id) = self.id(key) {
            return id.to_string();
        }
        let id = dates::new_block_id();
        self.give_id(key, &id);
        id
    }

    pub(crate) fn give_id(&mut self, key: Key, id: &str) {
        self.touch(key);
        let b = self.block(key).clone();
        self.end_line(key);
        let body = org::with_key(&self.node(key).body, b.kind.as_deref(), "ID", id);
        self.node_mut(key).body = body;
        self.changed(key);
    }

    /// Who wrote a node, once its text changed: a person's first edit of one
    /// from elsewhere says so and takes away an app's mark; an app's edit of
    /// one it didn't make leaves its name.
    fn mark_writer(&mut self, key: Key) {
        let origin = self.setting(key, "ORIGIN");
        if let Some(app) = self.actor.clone() {
            if origin.as_deref().map(|o| o.trim_end_matches(", edited")) != Some(&format!("mcp {app}")) {
                self.set_setting(key, "CHANGED_BY", Some(&app));
            }
            return;
        }
        if let Some(o) = origin.filter(|o| !o.ends_with(", edited")) {
            self.set_setting(key, "ORIGIN", Some(&format!("{o}, edited")));
        }
        self.set_setting(key, "CHANGED_BY", None);
    }

    pub fn link_to(&mut self, key: Key) -> String {
        let label = self.block(key).content.clone();
        let label = if dates::read_day(&label).is_some() { label } else { self.title(key) };
        inline::node_link(&self.ensure_id(key), &label)
    }

    /// A file may end without a newline; the line before a new one can't.
    fn end_line(&mut self, key: Key) {
        let is_file = self.is_file(key);
        let n = self.node_mut(key);
        let last = if n.body.is_empty() { &mut n.head } else { &mut n.body };
        if !(last.ends_with('\n') || is_file && last.is_empty()) {
            last.push('\n');
        }
    }

    fn end_file(&mut self, any: Key) {
        let root = self.root_of(any);
        if let Some(last) = self.subtree(root).pop() {
            let n = self.node(last);
            if !(if n.body.is_empty() { &n.head } else { &n.body }).ends_with('\n') {
                self.touch(last);
                self.end_line(last);
            }
        }
    }

    /// Every child of a node one star deeper than it, as a list has to be
    /// before a row is put in it: a row after a deeper one would read as its child.
    fn level(&mut self, parent: Key) {
        for k in self.node(parent).children.clone() {
            if self.node(k).gap != 0 {
                self.touch(k);
                self.node_mut(k).gap = 0;
            }
        }
    }

    /// A new row under `parent`, at `at` in its list, with an id of its own.
    pub fn insert(&mut self, parent: Key, at: usize, raw: &str) -> Key {
        self.insert_bare(parent, at, raw, &format!(":PROPERTIES:\n:ID: {}\n:END:\n", dates::new_block_id()))
    }

    /// A new heading with these lines under it: a placement line has none.
    pub(crate) fn insert_bare(&mut self, parent: Key, at: usize, raw: &str, body: &str) -> Key {
        self.end_file(parent);
        self.level(parent);
        let trashed = self.node(parent).trashed;
        let key = self.add(Node {
            head: org::write_heading(raw, None, &[]),
            body: body.to_string(),
            gap: 0,
            parent: Some(parent),
            children: vec![],
            block: Rc::default(),
            trashed,
        });
        self.step.before.insert(key, None);
        self.made.push(key);
        self.touch(parent);
        let list = &mut self.node_mut(parent).children;
        list.insert(at.min(list.len()), key);
        self.read_node(key);
        key
    }

    /// A row's place in its parent's list.
    pub fn place(&self, key: Key) -> Option<(Key, usize)> {
        let parent = self.node(key).parent?;
        Some((parent, self.node(parent).children.iter().position(|k| *k == key)?))
    }

    /// Puts a row, and all under it, at `at` in `parent`'s list as the list is
    /// before the move. False when that would put it inside itself.
    pub fn move_to(&mut self, key: Key, parent: Key, at: usize) -> bool {
        let Some((from, index)) = self.place(key) else { return false };
        if key == parent || self.path_to(parent).contains(&key) {
            return false;
        }
        // A placement of a node inside that same node would show it in itself.
        let shown = self.shown(key);
        if shown != key && (shown == parent || self.path_to(parent).contains(&shown)) {
            return false;
        }
        self.end_file(key);
        self.end_file(parent);
        self.level(from);
        self.level(parent);
        for k in [key, from, parent] {
            self.touch(k);
        }
        // The file a row leaves is written too, though the row is no longer in it.
        let left = self.root_of(from);
        self.dirty.insert(left);
        self.node_mut(from).children.remove(index);
        let at = if from == parent && at > index { at - 1 } else { at };
        let list = &mut self.node_mut(parent).children;
        list.insert(at.min(list.len()), key);
        self.node_mut(key).parent = Some(parent);
        let trashed = self.node(parent).trashed;
        if self.node(key).trashed != trashed {
            for k in self.subtree(key) {
                self.touch(k);
                self.node_mut(k).trashed = trashed;
            }
        }
        true
    }

    pub fn remove(&mut self, key: Key) {
        let Some((parent, index)) = self.place(key) else { return };
        self.touch(parent);
        self.node_mut(parent).children.remove(index);
        for k in self.subtree(key) {
            self.touch(k);
            self.nodes[k.0 as usize] = None;
        }
    }

    /// Cuts a row in two at the caret: a new row under it when `inside`, else after it.
    pub fn split(&mut self, row: Key, node: Key, left: &str, right: &str, inside: bool) -> Key {
        self.set_text(node, left);
        if inside {
            return self.new_row(node, 0, right);
        }
        let (parent, index) = self.place(row).unwrap_or((node, 0));
        self.new_row(parent, index + 1, right)
    }

    /// Whether `key` can join the end of `into`: both plain rows, and nothing
    /// links to the one that would go.
    pub fn can_join(&self, into: Key, key: Key) -> bool {
        let plain = |k: Key| {
            let b = self.block(k);
            !self.is_file(k) && b.kind.is_none() && b.placement.is_none() && dates::read_day(&b.content).is_none()
        };
        let b = self.block(key);
        plain(into) && plain(key) && self.mentions(key).is_empty() && b.properties.is_empty() && b.tags.is_empty() && !self.is_placed(key)
    }

    fn is_placed(&self, key: Key) -> bool {
        !self.places(key).is_empty()
    }

    /// Whether a node stands in more than one place. A page of the Library is
    /// only kept there; its places are the lines that name it.
    pub fn in_many_places(&self, key: Key) -> bool {
        self.places(key).len() + usize::from(!self.in_library(key)) > 1
    }

    /// Joins a row to the end of another: its text, its note and its rows.
    pub fn join(&mut self, into: Key, key: Key) {
        let (a, b) = (self.block(into).clone(), self.block(key).clone());
        self.set_text(into, &Line::joined(&a.content, &b.content));
        if !b.note.is_empty() {
            self.set_note(into, &format!("{}\n{}", a.note, b.note));
        }
        for (i, child) in self.node(key).children.clone().into_iter().enumerate() {
            let end = self.node(into).children.len();
            self.move_to(child, into, end.max(i));
        }
        self.remove(key);
    }

    /// A node's own lines: its heading after the stars, and what is under it.
    pub(crate) fn lines(&self, key: Key) -> (&str, &str) {
        (&self.node(key).head, &self.node(key).body)
    }

    /// A file's own node, by its path.
    pub fn root(&self, path: &str) -> Option<Key> {
        self.file(path).map(|f| f.root)
    }

    pub fn path_of(&self, root: Key) -> Option<&str> {
        self.files.iter().find(|f| f.root == root).map(|f| f.path.as_str())
    }

    pub fn is_trashed(&self, key: Key) -> bool {
        self.get(key).is_some_and(|n| n.trashed)
    }

    /// Whether some field holds a node by its line.
    pub(crate) fn is_value(&self, id: &str) -> bool {
        self.placed.get(id).into_iter().flatten().any(|k| self.in_properties(*k))
    }

    /// The lines that stand for a node, those of fields and favorites left out.
    pub fn places(&self, key: Key) -> Vec<Key> {
        let Some(id) = self.id(key) else { return vec![] };
        // Asked of the rows and not of the index alone: an edit in progress is indexed when it ends.
        let fresh = self.step.before.keys().copied().filter(|k| self.get(*k).is_some_and(|n| !n.trashed && n.block.placement.as_deref() == Some(id)));
        let mut out: Vec<Key> = self.placed.get(id).into_iter().flatten().copied().chain(fresh).collect();
        out.sort();
        out.dedup();
        out.retain(|k| {
            let Some(n) = self.get(*k) else { return false };
            let root = self.path_of(self.root_of(*k)).unwrap_or("");
            !n.trashed && n.block.placement.as_deref() == Some(id) && !matches!(root, "favorites.org" | "tags.org" | "properties.org") && !self.in_properties(*k)
        });
        out
    }

    /// Whether a heading is part of a node's Properties outline.
    pub fn in_properties(&self, key: Key) -> bool {
        self.path_to(key).iter().rev().take(2).any(|k| self.block(*k).kind.as_deref() == Some("properties") && self.block(*k).id.is_none())
    }

    /// Reads a line just put in, so that this step's next edit counts it.
    pub(crate) fn read_placed(&mut self, key: Key) {
        self.read_node(key);
    }

    /// Sets one of Aleph's own keys in a node's drawer, or takes it away.
    pub fn set_setting(&mut self, key: Key, name: &str, value: Option<&str>) {
        if self.setting(key, name).as_deref() == value && self.repeated(key, name).len() < 2 {
            return;
        }
        self.touch(key);
        self.end_line(key);
        let kind = self.block(key).kind.clone();
        let body = match value {
            Some(v) => org::with_key(&self.node(key).body, kind.as_deref(), name, v),
            None => org::without_key(&self.node(key).body, kind.as_deref(), name),
        };
        self.node_mut(key).body = body;
        self.changed(key);
    }

    pub(crate) fn set_repeated(&mut self, key: Key, name: &str, values: &[String]) {
        self.touch(key);
        self.end_line(key);
        let kind = self.block(key).kind.clone();
        self.node_mut(key).body = org::with_repeated(&self.node(key).body, kind.as_deref(), name, values);
        self.changed(key);
    }

    /// Gives a row another's text, keyword and lines, whole.
    /// Puts other lines in place of a node's own.
    pub(crate) fn rewrite(&mut self, key: Key, head: Option<String>, body: String) {
        self.touch(key);
        let n = self.node_mut(key);
        if let Some(head) = head {
            n.head = head;
        }
        n.body = body;
        self.changed(key);
    }

    pub(crate) fn copy_lines(&mut self, from: Key, to: Key) {
        self.touch(to);
        let (head, body) = (self.node(from).head.clone(), self.node(from).body.clone());
        let n = self.node_mut(to);
        (n.head, n.body) = (head, body);
        self.end_line(to);
        self.read_node(to);
    }

    /// The file of one of Aleph's own nodes, made when the folder has none.
    pub(crate) fn ensure_anchor(&mut self, path: &str) -> Key {
        let top = ANCHORS.iter().find(|(p, ..)| *p == path).map(|(_, id, name)| format!(":PROPERTIES:\n:ID: {id}\n:END:\n#+title: {name}\n"));
        self.ensure_file(path, &top.unwrap_or_default())
    }

    pub(crate) fn ensure_file(&mut self, path: &str, top: &str) -> Key {
        if let Some(f) = self.file(path) {
            return f.root;
        }
        self.read_file(path.to_string(), top, None)
    }

    /// A year's own node. Its file is written once it says something.
    pub fn ensure_year(&mut self, year: i32) -> Key {
        self.ensure_file(&format!("calendar/{year:04}.org"), &year_top(year))
    }

    /// A month's own node, as `ensure_year`.
    pub fn ensure_month(&mut self, date: NaiveDate) -> Key {
        let top = format!(":PROPERTIES:\n:ID: {}\n:END:\n#+title: {}\n", dates::month_id(date), dates::month_heading(date));
        self.ensure_file(&format!("calendar/{}.org", date.format("%Y-%m")), &top)
    }

    /// The page of a day, made in its month's file when it has none.
    pub fn ensure_day(&mut self, date: NaiveDate) -> Key {
        if let Some(k) = self.day(date) {
            return k;
        }
        let month = self.ensure_month(date);
        let at = self.node(month).children.iter().position(|k| dates::read_day(&self.block(*k).content).is_some_and(|d| d > date));
        let key = self.insert(month, at.unwrap_or(usize::MAX), &dates::day_heading(date));
        self.node_mut(key).body = format!(":PROPERTIES:\n:ID: {}\n:END:\n", dates::day_id(date));
        self.read_node(key);
        key
    }

    /// A page of its own, in this month of the Library: what `@` and a name no node has makes.
    pub fn new_page(&mut self, raw: &str) -> Key {
        let month = self.ensure_file(&format!("library/{}.org", dates::today().format("%Y-%m")), "");
        self.insert(month, usize::MAX, raw)
    }

    // --- the files ----------------------------------------------------------------

    fn text_of(&self, file: &File) -> String {
        fn write(ws: &Workspace, key: Key, level: usize, out: &mut String) {
            let n = ws.node(key);
            out.extend(std::iter::repeat_n('*', level));
            out.push_str(&n.head);
            out.push_str(&n.body);
            for c in &n.children {
                write(ws, *c, level + 1 + ws.node(*c).gap, out);
            }
        }
        let mut out = String::new();
        write(self, file.root, 0, &mut out);
        out + &file.mark
    }

    /// Every file's path and text as a save would write it.
    pub fn texts(&self) -> BTreeMap<String, String> {
        self.files.iter().filter(|f| f.disk.is_some() || !self.node(f.root).children.is_empty()).map(|f| (f.path.clone(), self.text_of(f))).collect()
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty() || !self.step.before.is_empty()
    }

    /// What the disk holds of a file: a fingerprint, or none for no file.
    fn on_disk(&self, path: &str) -> io::Result<Option<u64>> {
        match std::fs::read(self.dir.join(path)) {
            Ok(bytes) => Ok(Some(String::from_utf8(bytes).map_or(0, |t| fingerprint(&t)))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Writes your changes and those made outside into the files, when a file
    /// edited here was changed there. `None` when there is no such file, or
    /// when what it was before both isn't known.
    fn merge_outside(&self) -> io::Result<Option<Saved>> {
        let mut clash = false;
        for f in self.files.iter().filter(|f| self.dirty.contains(&f.root)) {
            let now = self.on_disk(&f.path)?;
            clash |= now != f.disk.map(|d| d.0) && now != Some(fingerprint(&self.text_of(f)));
        }
        if !clash {
            return Ok(None);
        }
        let (mut base, mut ours) = (BTreeMap::new(), BTreeMap::new());
        let plain = |t: &str| split_mark(t).0.to_string();
        for f in &self.files {
            let text = self.text_of(f);
            if let Some((was, _)) = f.disk {
                let old = f.base.as_deref().unwrap_or(&text);
                if fingerprint(old) != was {
                    return Ok(None);
                }
                base.insert(f.path.clone(), plain(old));
            }
            if f.disk.is_some() || !self.node(f.root).children.is_empty() {
                ours.insert(f.path.clone(), plain(&text));
            }
        }
        let there = match Self::open(&self.dir) {
            Ok(ws) => ws.texts(),
            // A file there that can't be read is no side of a merge.
            Err(_) => return Ok(None),
        };
        let theirs = there.iter().map(|(p, t)| (p.clone(), plain(t))).collect();
        let m = crate::merge::merge(&base, &ours, &theirs);
        let mut out = Saved { twice: m.twice, ..Saved::default() };
        let changed: Vec<(&String, &String)> = m.texts.iter().filter(|(p, t)| theirs.get(*p) != Some(t)).collect();
        // Nothing is written unless all of it is still as it was read.
        for (path, _) in &changed {
            if self.on_disk(path)? != there.get(*path).map(|t| fingerprint(t)) {
                return Ok(None);
            }
        }
        for (path, text) in changed {
            let mark = there.get(path).map_or("", |t| split_mark(t).1);
            write_whole(&self.dir.join(path), &format!("{text}{mark}"))?;
            out.written.push(path.clone());
        }
        out.merged = self.files.iter().filter(|f| self.dirty.contains(&f.root) && there.get(&f.path).map(|t| fingerprint(t)) != f.disk.map(|d| d.0)).map(|f| f.path.clone()).collect();
        Ok(Some(out))
    }

    /// The copies a sync service left of this workspace's files, each with the file it is of.
    pub fn copies(&self) -> Vec<(String, String)> {
        self.left_out.iter().filter_map(|p| Some((p.clone(), copied_from(p)?))).collect()
    }

    /// Puts what those copies hold into the files. What they had in common is
    /// not known, so nothing is taken away: a row gone from one comes back.
    /// The copies are left for the caller to put away, and the workspace has
    /// to be read again.
    pub fn merge_copies(&mut self) -> io::Result<Saved> {
        let mut out = Saved::default();
        if self.is_dirty() || self.changed_outside() {
            return Err(io::Error::other("the files just changed; try again in a moment"));
        }
        let was: BTreeMap<String, String> = self.texts();
        let mut texts: BTreeMap<String, String> = was.iter().map(|(p, t)| (p.clone(), split_mark(t).0.to_string())).collect();
        for (copy, of) in self.copies() {
            let text = std::fs::read_to_string(self.dir.join(&copy))?;
            let m = crate::merge::merge(&BTreeMap::new(), &texts, &BTreeMap::from([(of, split_mark(&text).0.to_string())]));
            texts = m.texts;
            out.twice += m.twice;
            out.merged.push(copy);
        }
        for (path, text) in texts {
            let old = was.get(&path);
            if old.map(|t| split_mark(t).0) != Some(text.as_str()) {
                write_whole(&self.dir.join(&path), &format!("{text}{}", old.map_or("", |t| split_mark(t).1)))?;
                out.written.push(path);
            }
        }
        Ok(out)
    }

    /// Writes the files edited since the last save, each only when the disk
    /// still holds what was read from it.
    pub fn save(&mut self) -> io::Result<Saved> {
        self.commit(None);
        if let Some(out) = self.merge_outside()? {
            self.dirty.clear();
            return Ok(out);
        }
        let mut out = Saved::default();
        for i in 0..self.files.len() {
            let root = self.files[i].root;
            if !self.dirty.contains(&root) {
                continue;
            }
            let text = self.text_of(&self.files[i]);
            let path = self.files[i].path.clone();
            let at = self.dir.join(&path);
            let now = self.on_disk(&path)?;
            if now == Some(fingerprint(&text)) || (now.is_none() && self.files[i].disk.is_none() && self.says_nothing(root)) {
                self.files[i].base = None;
                self.dirty.remove(&root);
                continue;
            }
            if now != self.files[i].disk.map(|d| d.0) {
                let aside = format!("{} (aleph-rust {}).org", path.trim_end_matches(".org"), chrono::Local::now().format("%Y-%m-%d %H%M%S"));
                write_whole(&self.dir.join(&aside), &text)?;
                out.conflicts.push((path, aside));
                self.dirty.remove(&root);
                continue;
            }
            write_whole(&at, &text)?;
            self.files[i].disk = Some((fingerprint(&text), std::fs::metadata(&at)?.modified().ok()));
            self.files[i].base = None;
            self.dirty.remove(&root);
            out.written.push(path);
        }
        Ok(out)
    }

    /// Whether a file made here and never written holds nothing but its own name and id.
    fn says_nothing(&self, root: Key) -> bool {
        let n = self.node(root);
        n.children.is_empty() && (self.level_of_calendar(root).is_none() || (self.block(root).note.is_empty() && self.own_fields(root).is_empty()))
    }

    /// Whether a file changed, came or went since it was last read or written here.
    pub fn changed_outside(&self) -> bool {
        self.watch().changed()
    }

    /// What to look at to notice a change made outside, for another thread to hold.
    pub fn watch(&self) -> Watch {
        let known = self.files.iter().filter_map(|f| Some((f.path.clone(), f.disk?.1))).collect();
        Watch { dir: self.dir.clone(), known, settings: self.settings.seen }
    }

    /// Makes a new workspace in an empty folder.
    pub fn create(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let home = dir.join("home.org");
        if !home.exists() {
            write_whole(&home, &format!(":PROPERTIES:\n:ID: {HOME_ID}\n:END:\n#+title: Home\n"))?;
        }
        Self::open(dir)
    }
}

/// The files of a workspace and when each was last changed.
pub struct Watch {
    dir: PathBuf,
    known: BTreeMap<String, Option<SystemTime>>,
    settings: Option<SystemTime>,
}

impl Watch {
    pub fn changed(&self) -> bool {
        let mut seen = 0;
        for sub in ["", "calendar", "library", ".aleph"] {
            let Ok(entries) = std::fs::read_dir(self.dir.join(sub)) else { continue };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let path = if sub.is_empty() { name } else { format!("{sub}/{name}") };
                if !named_by_layout(&path) {
                    continue;
                }
                seen += 1;
                let modified = std::fs::metadata(e.path()).and_then(|m| m.modified()).ok();
                if self.known.get(&path) != Some(&modified) {
                    return true;
                }
            }
        }
        seen != self.known.len() || crate::settings::modified(&self.dir) != self.settings
    }
}

/// Windows gives a whole path as `\\?\C:\…`, which git and other programs
/// don't take. One on a drive reads the same without its start.
fn plain_path(path: PathBuf) -> PathBuf {
    let short = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.as_bytes().get(1) == Some(&b':') && p.len() < 248);
    short.map(PathBuf::from).unwrap_or(path)
}

/// Writes a file so that a reader finds the old text or the new one, never a part.
pub(crate) fn write_whole(at: &Path, text: &str) -> io::Result<()> {
    let at = at.canonicalize().map_or_else(|_| at.to_path_buf(), plain_path);
    let dir = at.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = at.file_name().unwrap_or_default().to_string_lossy();
    let part = dir.join(format!(".{name}.{}.part", std::process::id()));
    let written = (|| {
        let mut f = std::fs::File::create(&part)?;
        if let Ok(meta) = std::fs::metadata(&at) {
            f.set_permissions(meta.permissions())?;
        }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&part, &at)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}
