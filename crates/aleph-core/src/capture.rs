//! Quick capture's draft: one row that stands in no file until it lands at
//! the end of a day (`packages/desktop/electron/main/services/quick-capture.ts`).

use crate::doc::{Key, Workspace};
use crate::org::Task;
use chrono::NaiveDate;
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub content: String,
    pub note: String,
    pub tags: Vec<String>,
    pub task: Option<Task>,
}

impl Draft {
    pub fn is_blank(&self) -> bool {
        self.content.trim().is_empty() && self.note.trim().is_empty() && self.tags.is_empty() && self.task.is_none()
    }

    pub fn to_json(&self) -> Value {
        let task = self.task.map(|t| if t == Task::Done { "done" } else { "todo" });
        json!({ "content": self.content, "note": self.note, "tags": self.tags, "task": task })
    }

    pub fn read(v: &Value) -> Self {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let tags = v["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect();
        let task = match v["task"].as_str() {
            Some("done") => Some(Task::Done),
            Some("todo") => Some(Task::Todo),
            _ => None,
        };
        Self { content: text("content"), note: text("note"), tags, task }
    }
}

impl Workspace {
    /// The draft as a row that is in no file: found nowhere, never saved. The
    /// node over it is what [`Workspace::drop_loose`] takes away.
    pub fn loose(&mut self, draft: &Draft) -> (Key, Key) {
        let holder = self.add_loose();
        let row = self.insert(holder, 0, &draft.content);
        self.set_note(row, &draft.note);
        self.set_tags(row, &draft.tags);
        self.set_task(row, draft.task);
        self.commit(None);
        self.forget_steps(holder);
        (holder, row)
    }

    /// What a loose row says now.
    pub fn draft_of(&self, row: Key) -> Draft {
        let b = self.block(row);
        Draft { content: b.content.clone(), note: b.note.clone(), tags: b.tags.clone(), task: b.task }
    }

    /// Puts a draft at the end of a day, which is made if needed. Its tags
    /// come as any tag does, with their templates and fields, and so do the
    /// ones the day's own tags give its rows.
    pub fn file_capture(&mut self, draft: &Draft, day: NaiveDate) -> Option<Key> {
        if draft.is_blank() {
            return None;
        }
        let day = self.ensure_day(day);
        let row = self.insert(day, usize::MAX, "");
        self.fill_captured(day, row, draft);
        Some(row)
    }

    /// Gives a row new at the end of a day what a draft says.
    pub(crate) fn fill_captured(&mut self, day: Key, row: Key, draft: &Draft) {
        self.set_text(row, &draft.content);
        for tag in &draft.tags {
            self.add_tag(row, tag);
        }
        self.take_child_tags(day, row);
        if !draft.note.trim().is_empty() {
            self.set_note(row, &draft.note);
        }
        if draft.task.is_some() {
            self.set_box(row, draft.task);
        }
    }

    /// The tags a row made under a node takes: each of the node's tags' own
    /// `:CHILDREN:` (`tag-children.ts`).
    pub fn child_tags(&self, parent: Key) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for tag in &self.block(self.shown(parent)).tags {
            let child = self.tag_node(tag).and_then(|k| self.setting(k, "CHILDREN"));
            if let Some(c) = child.filter(|c| !c.is_empty() && !out.contains(c)) {
                out.push(c);
            }
        }
        out
    }

    fn take_child_tags(&mut self, parent: Key, row: Key) {
        for tag in self.child_tags(parent) {
            self.add_tag(row, &tag);
        }
    }

    /// A row a person makes: a new one, with the tags its place gives it.
    pub fn new_row(&mut self, parent: Key, at: usize, raw: &str) -> Key {
        let row = self.insert(parent, at, raw);
        self.take_child_tags(parent, row);
        row
    }
}
