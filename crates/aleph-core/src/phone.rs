//! What Aleph's iPhone app leaves for the desktop: each capture a file of its
//! own, `captures/<id>.json`, filed at the end of its day and deleted once the
//! Org file on the disk holds it. Aleph's `phone-captures.ts` is the original.

use crate::capture::Draft;
use crate::doc::{Key, Workspace};
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const FOLDER: &str = "captures";

/// One capture, as its file was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    pub path: PathBuf,
    pub day: NaiveDate,
    pub id: String,
    pub at: NaiveDateTime,
    pub draft: Draft,
    order: i64,
}

type Stamp = (u64, Option<SystemTime>);

/// What was seen of the folder: the files that didn't read, how they were then, and whether that was said.
#[derive(Default)]
pub struct Intake {
    unread: HashMap<String, (Stamp, bool)>,
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36 && id.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// The capture a file holds, when it is a whole one this program knows.
fn parse(text: &str, path: &Path) -> Option<Capture> {
    let v: Value = serde_json::from_str(text).ok()?;
    let day = v["day"].as_str()?;
    let date = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok().filter(|d| d.format("%Y-%m-%d").to_string() == day)?;
    let d = &v["draft"];
    let id = d["id"].as_str().filter(|id| is_uuid(id))?;
    let whole = v["version"] == 1
        && d["content"].is_string()
        && d["note"].is_string()
        && d["tags"].as_array().is_some_and(|t| t.iter().all(Value::is_string))
        && d.get("task").is_some_and(|t| t.is_null() || t == "todo" || t == "done");
    let order = d["createdAt"].as_f64()?.round() as i64;
    let at = Local.timestamp_millis_opt(order).single()?.naive_local();
    whole.then(|| Capture { path: path.into(), day: date, id: id.into(), at, draft: Draft::read(d), order })
}

impl Intake {
    /// The captures waiting in a workspace's folder, the oldest first, and the
    /// names of files found twice alike that are no captures, each said once.
    /// A file that doesn't read may still be on its way: it is left, and read again.
    pub fn read(&mut self, dir: &Path) -> (Vec<Capture>, Vec<String>) {
        let (mut found, mut broken, mut there) = (vec![], vec![], HashSet::new());
        for e in std::fs::read_dir(dir.join(FOLDER)).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            // A hidden file is one a sync service or the phone is still writing.
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            let Ok(m) = std::fs::metadata(e.path()).map(|m| (m.is_file(), (m.len(), m.modified().ok()))) else { continue };
            if !m.0 {
                continue;
            }
            match std::fs::read_to_string(e.path()).ok().and_then(|t| parse(&t, &e.path())) {
                Some(c) => {
                    self.unread.remove(&name);
                    found.push(c);
                }
                None => match self.unread.get_mut(&name) {
                    Some((was, said)) if *was == m.1 => {
                        if !std::mem::replace(said, true) {
                            broken.push(name.clone());
                        }
                    }
                    _ => drop(self.unread.insert(name.clone(), (m.1, false))),
                },
            }
            there.insert(name);
        }
        self.unread.retain(|n, _| there.contains(n));
        found.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        (found, broken)
    }
}

/// A tag as Aleph writes one: in small letters, its words joined by `_`.
fn tag_as_kept(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().to_lowercase().chars() {
        let c = if c.is_alphanumeric() || "_@#%".contains(c) { c } else { '_' };
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    out.trim_matches('_').to_string()
}

impl Workspace {
    /// The node an id is of, in the Trash or out of it.
    fn with_id(&self, id: &str) -> Option<Key> {
        self.find(id).or_else(|| self.trash().into_iter().flat_map(|k| self.subtree(k)).find(|k| self.id(*k) == Some(id)))
    }

    /// Files a capture at the end of its day, with its own id and time. `None`
    /// when it says nothing, or when a node has its id, in the Trash or out of
    /// it: it was filed before. What it changed is no step of undo; the
    /// caller ends it with [`Workspace::commit_apart`].
    pub fn file_from_phone(&mut self, c: &Capture) -> Option<Key> {
        if c.draft.is_blank() || self.with_id(&c.id).is_some() {
            return None;
        }
        let tags = c.draft.tags.iter().map(|t| if self.tag_node(t).is_some() { t.clone() } else { tag_as_kept(t) }).filter(|t| !t.is_empty()).collect();
        // One line is one heading, however the text was made.
        let content = c.draft.content.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        let draft = Draft { tags, content, ..c.draft.clone() };
        let body = format!(":PROPERTIES:\n:ID: {}\n:CREATED: [{}]\n:END:\n", c.id, c.at.format("%Y-%m-%d %a %H:%M"));
        let day = self.ensure_day(c.day);
        let row = self.insert_bare(day, usize::MAX, "", &body);
        self.fill_captured(day, row, &draft);
        self.set_setting(row, "ORIGIN", Some("phone"));
        Some(row)
    }

    /// Whether the disk holds a capture, so that its file may go.
    pub fn holds_on_disk(&self, c: &Capture) -> bool {
        if c.draft.is_blank() {
            return true;
        }
        let Some(path) = self.with_id(&c.id).and_then(|k| self.path_of(self.root_of(k))) else { return false };
        std::fs::read_to_string(self.dir.join(path)).is_ok_and(|t| t.lines().any(|l| l.strip_prefix(":ID:").is_some_and(|id| id.trim() == c.id)))
    }
}
