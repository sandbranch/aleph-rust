//! What a node is turned into, copied to or read out as, and the schema a tag
//! or a field has.

use crate::doc::{Key, Workspace};
use crate::fields::FieldDef;
use crate::{dates, inline, org};
use serde_json::{Value, json};

/// The languages Aleph names, by the word Org's header holds.
pub const LANGUAGES: [(&str, &str); 16] = [
    ("sh", "Shell"),
    ("C", "C"),
    ("C++", "C++"),
    ("css", "CSS"),
    ("emacs-lisp", "Emacs Lisp"),
    ("go", "Go"),
    ("html", "HTML"),
    ("java", "Java"),
    ("js", "JavaScript"),
    ("json", "JSON"),
    ("markdown", "Markdown"),
    ("python", "Python"),
    ("rust", "Rust"),
    ("sql", "SQL"),
    ("typescript", "TypeScript"),
    ("yaml", "YAML"),
];

pub const COLORS: [&str; 12] = ["purple", "cyan", "teal", "magenta", "red", "maroon", "green", "blue", "pink", "yellow", "aqua", "neutral"];

/// The color Aleph gives a tag that names none, by the tag's name.
pub fn color_of_name(name: &str) -> &'static str {
    let sum = name.bytes().fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    COLORS[sum % 11]
}

impl Workspace {
    // --- kinds ----------------------------------------------------------------------

    /// Turns a node to a code block, a search node (`Some`) or plain text (`None`).
    pub fn turn_into(&mut self, key: Key, kind: Option<&str>) {
        let b = self.block(key).clone();
        if self.is_file(key) || b.placement.is_some() || b.kind.as_deref() == kind {
            return;
        }
        // What it says, whatever it was.
        let said = if b.note.is_empty() { b.content.clone() } else { format!("{}\n{}", b.content, b.note) };
        self.set_note(key, "");
        if b.is_code() || b.is_quote() {
            let body = org::without_block(&self.node(key).body, b.kind.as_deref());
            self.rewrite(key, None, body);
        }
        self.set_setting(key, "KIND", kind);
        self.set_setting(key, "QUERY", None);
        if kind == Some("code") {
            let body = org::with_code(&self.node(key).body, &said);
            self.rewrite(key, Some(org::write_heading("", None, &b.tags)), body);
            return;
        }
        let (first, rest) = said.split_once('\n').unwrap_or((&said, ""));
        self.rewrite(key, Some(org::write_heading(first, b.task, &b.tags)), self.node(key).body.clone());
        self.set_note(key, rest);
        if kind == Some("formula") && crate::formula::parse::split(first).is_none() {
            self.set_text(key, &format!("={first}"));
        }
        if kind == Some("search") {
            let text = inline::plain(first);
            let filter = if text.trim().is_empty() { Value::Null } else { json!({ "kind": "text", "text": text, "exact": false }) };
            self.set_filter(key, &filter);
        }
    }

    pub fn set_filter(&mut self, key: Key, filter: &Value) {
        let mut q: Value = self.block(key).query.as_deref().and_then(|q| serde_json::from_str(q).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        q["filter"] = filter.clone();
        self.set_setting(key, "QUERY", Some(&q.to_string()));
    }

    pub fn set_language(&mut self, key: Key, language: &str) {
        if self.block(key).is_code() {
            let body = org::with_language(&self.node(key).body, language);
            self.rewrite(key, None, body);
        }
    }

    // --- copies ----------------------------------------------------------------------

    /// A copy of a row's node, and of all under it, right after the row.
    pub fn duplicate(&mut self, row: Key) -> Option<Key> {
        let (parent, at) = self.place(row)?;
        let node = self.shown(row);
        let new = self.copy_under(node, parent, at + 1);
        self.settle_filing(new);
        // A tagged copy went to the Library and left a line here.
        self.node(parent).children.get(at + 1).copied()
    }

    fn copy_under(&mut self, source: Key, parent: Key, at: usize) -> Key {
        let b = self.block(source).clone();
        if b.placement.is_some() {
            return self.insert_bare(parent, at, &b.content, "");
        }
        let copy = self.insert_bare(parent, at, "", "");
        self.copy_lines(source, copy);
        if b.id.is_some() {
            self.set_setting(copy, "ID", Some(&dates::new_block_id()));
        }
        for k in ["CREATED", "UPDATED"] {
            self.set_setting(copy, k, None);
        }
        for child in self.node(source).children.clone() {
            self.copy_under(child, copy, usize::MAX);
        }
        copy
    }

    /// Rows as a list anyone can read, a tab a level.
    pub fn as_list(&self, rows: &[Key]) -> String {
        fn write(ws: &Workspace, out: &mut String, row: Key, depth: usize, above: &mut Vec<Key>) {
            let node = ws.shown(row);
            let b = ws.block(node);
            let tabs = "\t".repeat(depth);
            let mark = match b.task {
                Some(org::Task::Done) => "[x] ",
                Some(org::Task::Todo) => "[ ] ",
                None => "",
            };
            let tags: String = b.tags.iter().map(|t| format!(" #{t}")).collect();
            out.push_str(&format!("{tabs}- {mark}{}{tags}\n", b.content.replace('\n', &format!("\n{tabs}  "))));
            for line in b.note.lines() {
                out.push_str(&format!("{tabs}  {line}\n"));
            }
            if above.contains(&node) {
                return;
            }
            above.push(node);
            for r in ws.rows(node) {
                write(ws, out, r, depth + 1, above);
            }
            above.pop();
        }
        let mut out = String::new();
        rows.iter().for_each(|r| write(self, &mut out, *r, 0, &mut vec![]));
        out
    }

    /// A page as Markdown: what it says, its links as the names they show.
    pub fn as_markdown(&self, key: Key) -> String {
        fn text(raw: &str) -> String {
            let mut out = String::new();
            for p in inline::pieces(raw) {
                let (open, close) = match (&p.link, p.style) {
                    (Some(inline::Target::Web(url)), _) => ("[".to_string(), format!("]({url})")),
                    (Some(inline::Target::File(path)), _) => ("[".to_string(), format!("](<{path}>)")),
                    (_, s) if s.code => ("`".into(), "`".into()),
                    (_, s) if s.bold => ("**".into(), "**".into()),
                    (_, s) if s.italic => ("*".into(), "*".into()),
                    (_, s) if s.strike => ("~~".into(), "~~".into()),
                    _ => (String::new(), String::new()),
                };
                out += &format!("{open}{}{close}", p.text);
            }
            out
        }
        fn write(ws: &Workspace, out: &mut String, row: Key, depth: usize, above: &mut Vec<Key>) {
            let node = ws.shown(row);
            let b = ws.block(node);
            let pad = "  ".repeat(depth);
            let mark = match b.task {
                Some(org::Task::Done) => "[x] ",
                Some(org::Task::Todo) => "[ ] ",
                None => "",
            };
            if b.is_code() {
                let lang = b.code_header.as_deref().and_then(|h| h.split_whitespace().next()).unwrap_or("");
                out.push_str(&format!("{pad}- ```{lang}\n"));
                b.content.lines().for_each(|l| out.push_str(&format!("{pad}  {l}\n")));
                out.push_str(&format!("{pad}  ```\n"));
            } else {
                let quote = if b.is_quote() { "> " } else { "" };
                out.push_str(&format!("{pad}- {quote}{mark}{}\n", text(&b.content).replace('\n', " ")));
            }
            for line in b.note.lines() {
                out.push_str(&format!("{pad}  {}\n", text(line)));
            }
            if !above.contains(&node) {
                above.push(node);
                ws.rows(node).for_each(|r| write(ws, out, r, depth + 1, above));
                above.pop();
            }
        }
        let key = self.shown(key);
        let mut out = format!("# {}\n\n", self.title(key));
        if !self.block(key).note.is_empty() {
            out += &format!("{}\n\n", self.block(key).note);
        }
        for r in self.rows(key).collect::<Vec<_>>() {
            write(self, &mut out, r, 0, &mut vec![key]);
        }
        out
    }

    // --- schemas ---------------------------------------------------------------------

    /// The container of a kind a tag or a field keeps, made when it has none.
    fn container(&mut self, key: Key, kind: &str, name: &str) -> Key {
        if let Some(k) = self.held(key, kind) {
            return k;
        }
        let new = self.insert(key, 0, name);
        self.set_setting(new, "KIND", Some(kind));
        new
    }

    /// Gives a tag a field, or takes it away.
    pub fn toggle_tag_field(&mut self, tag: &str, field: &str) {
        let key = self.ensure_tag(tag);
        let list = self.container(key, "fields", "Fields");
        match self.node(list).children.iter().copied().find(|k| self.block(*k).placement.as_deref() == Some(field)) {
            Some(line) => self.remove(line),
            None => {
                let Some(def) = self.find(field) else { return };
                let line = format!("[[ref:{field}][{}]]", inline::escape_label(&self.title(def)));
                self.insert_bare(list, usize::MAX, &line, "");
            }
        }
    }

    /// The fields a tag lists itself, without those of a tag it extends.
    pub fn own_tag_fields(&self, tag: &str) -> Vec<String> {
        let list = self.tag_node(tag).and_then(|k| self.held(k, "fields"));
        list.map(|l| self.node(l).children.iter().filter_map(|k| self.block(*k).placement.clone()).collect()).unwrap_or_default()
    }

    /// The node whose rows a tag gives to what is tagged with it.
    pub fn tag_template(&mut self, tag: &str) -> Key {
        let key = self.ensure_tag(tag);
        self.container(key, "template", "Template")
    }

    /// Makes a tag make tasks, or stop to.
    pub fn toggle_tag_task(&mut self, tag: &str) {
        let key = self.ensure_tag(tag);
        let on = self.setting(key, "TASK").as_deref() == Some("on");
        self.set_setting(key, "TASK", (!on).then_some("on"));
    }

    /// Gives a tag another name, on every node that has it.
    pub fn rename_tag(&mut self, tag: &str, name: &str) -> bool {
        let name = Self::tag_name(name);
        if name.is_empty() || name == tag || self.tag_node(&name).is_some() {
            return false;
        }
        let key = self.ensure_tag(tag);
        self.set_text(key, &name);
        for k in self.tagged(tag) {
            let tags: Vec<String> = self.block(k).tags.iter().map(|t| if t == tag { name.clone() } else { t.clone() }).collect();
            self.set_tags(k, &tags);
        }
        if let Some(root) = self.root("tags.org") {
            for t in self.node(root).children.clone() {
                let extends = self.repeated(t, "EXTENDS");
                if extends.iter().any(|e| e.split_whitespace().any(|w| w == tag)) {
                    let all: Vec<String> = extends.iter().map(|e| e.split_whitespace().map(|w| if w == tag { name.as_str() } else { w }).collect::<Vec<_>>().join(" ")).collect();
                    self.set_repeated(t, "EXTENDS", &all);
                }
                if self.setting(t, "CHILDREN").as_deref() == Some(tag) {
                    self.set_setting(t, "CHILDREN", Some(&name));
                }
            }
        }
        self.follow_tag(tag, &name);
        true
    }

    /// An option of a field, made when it's new, as the value that names it.
    pub fn option_value(&mut self, def: &FieldDef, name: &str) -> String {
        let known = self.options(def).into_iter().find(|k| self.title(*k).to_lowercase() == name.trim().to_lowercase());
        let key = known.unwrap_or_else(|| {
            let list = self.container(def.key, "options", "Options");
            self.insert(list, usize::MAX, name.trim())
        });
        self.link_to(key)
    }
}

impl Workspace {
    /// The other names a node goes by, one with a space in it in quotes in the file.
    pub fn other_names(&self, key: Key) -> Vec<String> {
        let line = self.setting(key, "ALIASES").unwrap_or_default();
        let (mut out, mut now, mut quoted) = (vec![], String::new(), false);
        for c in line.chars() {
            match c {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => out.push(std::mem::take(&mut now)),
                c => now.push(c),
            }
        }
        out.push(now);
        out.retain(|n| !n.trim().is_empty());
        out
    }

    pub fn set_other_names(&mut self, key: Key, names: &[String]) {
        let line: Vec<String> = names.iter().map(|n| n.replace('"', "")).map(|n| if n.contains(char::is_whitespace) { format!("\"{n}\"") } else { n }).collect();
        self.set_setting(key, "ALIASES", (!line.is_empty()).then(|| line.join(" ")).as_deref());
    }
}
