//! A web page kept as a page of its own: in the Library, tagged, its address
//! and its copy in fields, its article as rows. The tag and the fields are
//! found by the role in their drawer, whatever they are called
//! (`services/keep-page.ts`, `services/own-roles.ts`).

use crate::doc::{Key, Workspace};
use crate::when::When;
use crate::{dates, inline};

/// A page's article: its headings by level, 1 to 6, and its paragraphs at 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub blocks: Vec<(u8, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Keep {
    pub url: String,
    pub article: Article,
    /// The copy's path in the folder.
    pub copy: Option<String>,
    /// Where web archives saved it.
    pub archived: Vec<String>,
}

const ROLE: &str = "ALEPH_ROLE";
const TAG: (&str, &str) = ("kept-pages", "page");
const ADDRESS: (&str, &str, &str, bool) = ("kept-page-address", "Address", "free", true);
/// Role, first name, type, and whether it takes several values.
const FIELDS: [(&str, &str, &str, bool); 5] = [
    ADDRESS,
    ("kept-page-date", "Kept", "date", true),
    ("kept-page-archived-at", "Archived at", "free", true),
    ("kept-page-copy", "Local copy", "free", false),
    ("kept-page-picture", "Picture", "free", false),
];

impl Workspace {
    fn role_of(&self, key: Key) -> Option<String> {
        self.setting(key, ROLE)
    }

    /// The tag with a role, or the one with its first name, which takes it.
    fn own_tag(&mut self, (role, name): (&str, &str)) -> String {
        let root = self.ensure_anchor("tags.org");
        if let Some(k) = self.node(root).children.iter().copied().find(|k| self.role_of(*k).as_deref() == Some(role)) {
            return self.block(k).content.clone();
        }
        let key = self.ensure_tag(name);
        self.set_setting(key, ROLE, Some(role));
        name.into()
    }

    fn own_field(&mut self, (role, name, kind, multi): (&str, &str, &str, bool)) -> String {
        let defs = self.definitions();
        if let Some(d) = defs.iter().find(|d| self.role_of(d.key).as_deref() == Some(role)) {
            return d.id.clone();
        }
        let known = defs.iter().find(|d| d.name == name).map(|d| d.id.clone());
        let id = known.unwrap_or_else(|| {
            let id = self.ensure_field(name, kind);
            if multi && let Some(k) = self.find(&id) {
                self.set_setting(k, "MULTI", None);
            }
            id
        });
        if let Some(k) = self.find(&id) {
            self.set_setting(k, ROLE, Some(role));
        }
        id
    }

    /// The pages kept of an address, the newest first.
    pub fn kept_pages(&self, url: &str) -> Vec<Key> {
        let defs = self.definitions();
        let Some(field) = defs.iter().find(|d| self.role_of(d.key).as_deref() == Some(ADDRESS.0)) else { return vec![] };
        let Some(tag) = self.root("tags.org").and_then(|r| self.node(r).children.iter().copied().find(|k| self.role_of(*k).as_deref() == Some(TAG.0))) else { return vec![] };
        // A kept page may have lost its tag, and is then a page like any other.
        let mut out = self.tagged(&self.block(tag).content);
        out.retain(|k| self.own_fields_in(*k, &defs).iter().any(|f| f.def.as_ref() == Some(&field.id) && f.values.iter().any(|v| inline::plain(v) == url || v == url)));
        out
    }

    pub fn make_kept_page(&mut self, k: &Keep) -> Key {
        let plain = |s: &str| s.replace("[[", "").replace("]]", "").trim().to_string();
        let mut title = Some(plain(&k.article.title)).filter(|t| !t.is_empty()).unwrap_or_else(|| k.url.clone());
        // Beside one kept before, today's says when it was.
        if !self.kept_pages(&k.url).is_empty() {
            title += &format!(" ({})", dates::today().format("%-d %B %Y"));
        }
        let page = self.new_page(&inline::from_text(&title));
        let tag = self.own_tag(TAG);
        let fields = FIELDS.map(|f| self.own_field(f));
        let bound = self.tag_fields(&tag);
        for f in fields.iter().filter(|f| !bound.contains(f)) {
            self.toggle_tag_field(&tag, f);
        }
        self.add_tag(page, &tag);
        let copy = k.copy.iter().map(|c| format!("[[file:{c}][{}]]", inline::escape_label(&title))).collect();
        let values = [vec![k.url.clone()], vec![When::day(dates::today()).org("")], k.archived.clone(), copy, vec![]];
        for (f, v) in fields.iter().zip(values).filter(|(_, v)| !v.is_empty()) {
            self.set_field(page, f, &v);
        }
        // A heading holds what follows it, up to one of its level or higher.
        let mut open: Vec<(u8, Key)> = vec![];
        for (level, text) in &k.article.blocks {
            if *level > 0 {
                while open.last().is_some_and(|o| o.0 >= *level) {
                    open.pop();
                }
            }
            let parent = open.last().map_or(page, |o| o.1);
            let row = self.insert(parent, usize::MAX, &inline::from_text(&plain(text)));
            if *level > 0 {
                open.push((*level, row));
            }
        }
        page
    }
}
