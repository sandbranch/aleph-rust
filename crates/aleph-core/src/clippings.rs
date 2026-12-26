//! Passages clipped from a PDF: quotes under the row whose PDF it is, in the
//! order of its pages. Each keeps its place as org-noter writes one, and the
//! PDF it is from (`shared/noter-page.ts`, `services/clippings.ts`).

use crate::doc::{Key, Workspace};
use crate::inline;
use fancy_regex::Regex;
use std::sync::LazyLock;

/// A place in a PDF: the page from 1, and how far down and across it, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub page: usize,
    pub top: Option<f64>,
    pub left: Option<f64>,
}

impl Place {
    /// `3`, `(3 . 0.42)` or `(3 0.42 . 0.11)`.
    pub fn read(text: &str) -> Option<Self> {
        let page = |s: &str| s.parse::<usize>().ok().filter(|p| *p >= 1);
        let part = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite());
        let text = text.trim();
        let Some(inside) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) else {
            return Some(Self { page: page(text)?, top: None, left: None });
        };
        match inside.split_whitespace().collect::<Vec<_>>()[..] {
            [p, ".", top] => Some(Self { page: page(p)?, top: Some(part(top)?), left: None }),
            [p, top, ".", left] => Some(Self { page: page(p)?, top: Some(part(top)?), left: Some(part(left)?) }),
            _ => None,
        }
    }

    pub fn write(&self) -> String {
        let n = |v: f64| format!("{:.4}", v.clamp(0.0, 1.0));
        match (self.top, self.left) {
            (None, _) => self.page.to_string(),
            (Some(t), None) => format!("({} . {})", self.page, n(t)),
            (Some(t), Some(l)) => format!("({} {} . {})", self.page, n(t), n(l)),
        }
    }

    fn order(&self) -> (usize, f64, f64) {
        (self.page, self.top.unwrap_or(0.0), self.left.unwrap_or(0.0))
    }
}

/// A selection's lines as one paragraph, a word broken by a hyphen made whole.
pub fn passage_text(raw: &str) -> String {
    static BROKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\p{L})-\s*\n\s*(\p{Ll})").expect("a pattern"));
    BROKEN.replace_all(&raw.replace("\r\n", "\n").replace('\r', "\n"), "$1$2").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a passage is in a page's letters, spaces and hyphens counting for
/// nothing: all of it, or else its first 48 or 24 letters.
pub fn find_passage(page: &[char], passage: &str) -> Option<(usize, usize)> {
    let counts = |c: &char| !c.is_whitespace() && !matches!(c, '-' | '\u{ad}');
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let text: Vec<(usize, char)> = page.iter().enumerate().filter(|(_, c)| counts(c)).map(|(i, c)| (i, low(*c))).collect();
    let wanted: Vec<char> = passage.chars().filter(counts).map(low).collect();
    [wanted.len(), 48, 24].into_iter().filter(|n| *n > 0 && *n <= wanted.len()).find_map(|n| {
        let at = text.windows(n).position(|w| w.iter().map(|x| x.1).eq(wanted[..n].iter().copied()))?;
        Some((text[at].0, text[at + n - 1].0 + 1))
    })
}

impl Workspace {
    /// A quote's place in its PDF, for one that was clipped.
    pub fn clip_place(&self, key: Key) -> Option<Place> {
        Place::read(&self.setting(key, "NOTER_PAGE").filter(|_| self.block(key).is_quote())?)
    }

    /// The PDF a clipping is from: the one it names, or the nearest one linked
    /// above its line. With the row that more clippings of it go under.
    pub fn clip_source(&self, key: Key) -> Option<(Key, String)> {
        let above: Vec<Key> = self.path_to(key).into_iter().rev().filter(|k| *k != key && !self.is_file(*k)).collect();
        if let Some(path) = self.setting(self.shown(key), "NOTER_DOCUMENT") {
            let holder = above.iter().copied().find(|k| files_in(&self.block(*k).content).any(|f| f == path));
            return Some((holder.or(above.first().copied()).unwrap_or(key), path));
        }
        above.into_iter().find_map(|k| Some((k, files_in(&self.block(k).content).find(|f| is_pdf(f))?.to_string())))
    }

    /// The tag every new clipping takes.
    pub fn clip_tag(&self) -> Option<Key> {
        let root = self.root("tags.org")?;
        self.node(root).children.iter().copied().find(|k| self.setting(*k, "CLIPPINGS").as_deref() == Some("on"))
    }

    pub fn set_clip_tag(&mut self, tag: Option<&str>) {
        if let Some(old) = self.clip_tag() {
            self.set_setting(old, "CLIPPINGS", None);
        }
        if let Some(t) = tag {
            let key = self.ensure_tag(t);
            self.set_setting(key, "CLIPPINGS", Some("on"));
        }
    }

    /// Makes a quote of a passage under `host`: after the last clipping at or
    /// before its place, before the first of those after it, or last.
    pub fn clip_passage(&mut self, host: Key, passage: &str, place: Place, path: &str) -> Option<Key> {
        let text = passage.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return None;
        }
        let there: Vec<(usize, Place)> = self.node(host).children.iter().enumerate().filter_map(|(i, k)| Some((i, self.clip_place(self.shown(*k))?))).collect();
        let before = there.iter().rev().find(|(_, p)| p.order() <= place.order());
        let at = before.map(|b| b.0 + 1).or(there.first().map(|f| f.0)).unwrap_or(usize::MAX);
        let key = self.insert(host, at, "");
        self.set_setting(key, "KIND", Some("quote"));
        self.set_setting(key, "NOTER_PAGE", Some(&place.write()));
        self.set_setting(key, "NOTER_DOCUMENT", Some(path));
        self.set_text(key, &inline::from_text(&text));
        // The host names the PDF too, once: a document's root, as org-noter reads it.
        if self.setting(host, "NOTER_DOCUMENT").is_none() && files_in(&self.block(host).content).any(|f| f == path) {
            self.set_setting(host, "NOTER_DOCUMENT", Some(path));
        }
        if let Some(tag) = self.clip_tag().map(|k| self.block(k).content.clone()) {
            self.add_tag(key, &tag);
        }
        Some(key)
    }

    /// The clippings of a PDF, wherever they are, and those under `host` that name none.
    pub fn clippings(&self, path: &str, host: Option<Key>) -> Vec<(Key, String, Place)> {
        let is = |k: Key| match self.setting(k, "NOTER_DOCUMENT") {
            Some(d) => d == path,
            None => host.is_some() && self.node(k).parent == host,
        };
        let all = self.keys().filter(|k| self.block(*k).is_quote() && !self.is_trashed(*k));
        all.filter_map(|k| Some((k, self.clip_place(k)?))).filter(|(k, _)| is(*k)).map(|(k, p)| (k, inline::plain(&self.block(k).content), p)).collect()
    }
}

pub fn is_pdf(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("pdf"))
}

/// The files of the folder a text links to.
pub fn files_in(text: &str) -> impl Iterator<Item = &str> {
    text.split("[[file:").skip(1).filter_map(|rest| rest.split(']').next())
}
