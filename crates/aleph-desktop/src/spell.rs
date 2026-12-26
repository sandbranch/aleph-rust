//! Spellcheck in what you write, off until you turn it on in Settings,
//! Appearance, as in Aleph. It reads the dictionaries LibreOffice and Firefox
//! read (Hunspell's): the system's own, or one fetched when you ask for it. A
//! word is right when any of the languages you write in has it.

use crate::app::{Aleph, Row};
use crate::chrome;
use crate::web;
use aleph_core::line::{Atom, Kind, Line};
use eframe::egui::{self, Align2, Id, Key as K, Pos2, Ui, vec2};
use spellbook::Dictionary;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// A language's id, its name, the system's files for it, and its name where it is fetched.
pub const LANGUAGES: [(&str, &str, &[&str], &str); 13] = [
    ("en", "English (US)", &["en_US"], "en"),
    ("en-GB", "English (UK)", &["en_GB"], "en-GB"),
    ("sv", "Swedish", &["sv_SE", "sv"], "sv"),
    ("da", "Danish", &["da_DK", "da"], "da"),
    ("nb", "Norwegian", &["nb_NO", "nb"], "nb"),
    ("de", "German", &["de_DE", "de_DE_frami", "de"], "de"),
    ("nl", "Dutch", &["nl_NL", "nl"], "nl"),
    ("fr", "French", &["fr", "fr_FR"], "fr"),
    ("es", "Spanish", &["es_ES", "es"], "es"),
    ("pt", "Portuguese (Portugal)", &["pt_PT"], "pt-PT"),
    ("pt-BR", "Portuguese (Brazil)", &["pt_BR"], "pt"),
    ("it", "Italian", &["it_IT", "it"], "it"),
    ("pl", "Polish", &["pl_PL", "pl"], "pl"),
];

enum Said {
    Ready(String, Box<Dictionary>),
    Failed(String, String),
}

/// A word found wrong, and what is offered for it.
struct Offer {
    at: Pos2,
    row: Row,
    range: Range<usize>,
    word: String,
    list: Vec<String>,
    fresh: bool,
}

pub struct Spell {
    /// The languages you write in; the system's while you chose none.
    pub chosen: Option<Vec<String>>,
    dir: Option<PathBuf>,
    open: HashMap<String, Dictionary>,
    opening: HashSet<String>,
    failed: HashSet<String>,
    /// Your own words, kept on this computer.
    own: HashSet<String>,
    known: RefCell<HashMap<String, bool>>,
    offer: Option<Offer>,
    to: Sender<Said>,
    from: Receiver<Said>,
}

impl Default for Spell {
    fn default() -> Self {
        let (to, from) = channel();
        Self { chosen: None, dir: None, open: HashMap::new(), opening: HashSet::new(), failed: HashSet::new(), own: HashSet::new(), known: RefCell::default(), offer: None, to, from }
    }
}

fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["/usr/share/hunspell", "/usr/share/myspell", "/usr/share/myspell/dicts", "/Library/Spelling"].map(PathBuf::from).to_vec();
    out.extend(std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Spelling")));
    out
}

/// A dictionary's two files, in the letters the first one names.
fn text_of(aff: &[u8], dic: &[u8]) -> (String, String) {
    let head = String::from_utf8_lossy(&aff[..aff.len().min(64_000)]);
    let set = head.lines().find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix("SET ")).unwrap_or("ISO8859-1").trim().to_uppercase();
    let name = if set.starts_with("ISO8859") { set.replacen("ISO8859", "ISO-8859", 1) } else if let Some(n) = set.strip_prefix("MICROSOFT-CP") { format!("windows-{n}") } else { set };
    let letters = encoding_rs::Encoding::for_label(name.as_bytes()).unwrap_or(encoding_rs::UTF_8);
    (letters.decode(aff).0.into_owned(), letters.decode(dic).0.into_owned())
}

fn read(aff: &[u8], dic: &[u8]) -> Result<Box<Dictionary>, String> {
    let (a, d) = text_of(aff, dic);
    Dictionary::new(&a, &d).map(Box::new).map_err(|e| e.to_string())
}

/// The words of a line as they are typed: letters, and the marks inside a word.
/// Code, links and addresses have none.
fn words(line: &Line) -> Vec<(Range<usize>, String)> {
    if line.kind() != Kind::Rich {
        return vec![];
    }
    let addresses = line.addresses();
    let atoms = line.atoms();
    let letter = |i: usize| match atoms.get(i) {
        Some(Atom::Char(c, s)) if !s.code && !addresses.iter().any(|a| a.contains(&i)) => Some(*c),
        _ => None,
    };
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\u{300}'..='\u{36f}');
    let mut out = vec![];
    let mut i = 0;
    while i < atoms.len() {
        if !letter(i).is_some_and(part) {
            i += 1;
            continue;
        }
        let from = i;
        let mut word = String::new();
        while let Some(c) = letter(i) {
            let inside = matches!(c, '\'' | '\u{2019}' | '-') && letter(i + 1).is_some_and(char::is_alphabetic);
            if !part(c) && !inside {
                break;
            }
            word.push(c);
            i += 1;
        }
        // A tag, a mention, a name with a number or an underscore in it is none.
        let led = from.checked_sub(1).and_then(letter).is_some_and(|c| matches!(c, '#' | '@' | '/' | '\\' | '$'));
        if !led && !word.contains(|c: char| c.is_numeric() || c == '_') && word.chars().count() > 1 {
            out.push((from..i, word));
        }
    }
    out
}

impl Spell {
    pub fn languages(&self) -> Vec<String> {
        self.chosen.clone().unwrap_or_else(|| {
            let two = crate::streets::language();
            LANGUAGES.iter().find(|l| l.0 == two).map(|l| l.0.to_string()).into_iter().collect()
        })
    }

    fn own_file(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("words.txt"))
    }

    /// Where a language's files are: the system's, or those fetched before.
    fn files(&self, id: &str) -> Option<(PathBuf, PathBuf)> {
        let l = LANGUAGES.iter().find(|l| l.0 == id)?;
        let both = |dir: &Path, name: &str| Some((dir.join(format!("{name}.aff")), dir.join(format!("{name}.dic")))).filter(|(a, d)| a.is_file() && d.is_file());
        folders().iter().find_map(|f| l.2.iter().find_map(|n| both(f, n))).or_else(|| both(self.dir.as_ref()?, id))
    }

    pub fn has(&self, id: &str) -> bool {
        self.files(id).is_some()
    }

    pub fn is_opening(&self, id: &str) -> bool {
        self.opening.contains(id)
    }

    fn start(&mut self, id: &str, ctx: &egui::Context, work: impl FnOnce() -> Result<Box<Dictionary>, String> + Send + 'static) {
        self.opening.insert(id.to_string());
        let (id, to, ctx) = (id.to_string(), self.to.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = to.send(match work() {
                Ok(d) => Said::Ready(id, d),
                Err(e) => Said::Failed(id, e),
            });
            ctx.request_repaint();
        });
    }

    /// Fetches a language the system has no dictionary of, and keeps it.
    pub fn fetch(&mut self, id: &str, ctx: &egui::Context) {
        let (Some(dir), Some(l)) = (self.dir.clone(), LANGUAGES.iter().find(|l| l.0 == id)) else { return };
        self.failed.remove(id);
        let (from, name) = (l.3, id.to_string());
        self.start(id, ctx, move || {
            let agent = web::agent(Duration::from_secs(60));
            let get = |end: &str| {
                let url = url::Url::parse(&format!("https://raw.githubusercontent.com/wooorm/dictionaries/main/dictionaries/{from}/index.{end}")).map_err(|e| e.to_string())?;
                web::fetch(&agent, &url, 12_000_000, "*/*").map(|g| g.bytes)
            };
            let (aff, dic) = (get("aff")?, get("dic")?);
            let d = read(&aff, &dic)?;
            let keep = |end: &str, b: &[u8]| std::fs::write(dir.join(format!("{name}.{end}")), b).map_err(|e| e.to_string());
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            keep("aff", &aff)?;
            keep("dic", &dic)?;
            Ok(d)
        });
    }

    /// Whether a wrong word's list is open.
    pub fn is_offering(&self) -> bool {
        self.offer.is_some()
    }

    fn is_right(&self, word: &str) -> bool {
        if let Some(r) = self.known.borrow().get(word) {
            return *r;
        }
        let has = |w: &str| self.own.contains(w) || self.own.contains(&w.to_lowercase()) || self.open.values().any(|d| d.check(w));
        let plain = word.replace('\u{2019}', "'");
        let right = has(word) || has(&plain) || (word.contains('-') && word.split('-').all(|w| w.is_empty() || has(w)));
        let mut known = self.known.borrow_mut();
        if known.len() > 20_000 {
            known.clear();
        }
        known.insert(word.to_string(), right);
        right
    }

    /// The words of a line no dictionary has, but the one still being typed.
    pub fn wrong(&self, line: &Line) -> Vec<Range<usize>> {
        if self.open.is_empty() || !self.opening.is_empty() {
            return vec![];
        }
        words(line).into_iter().filter(|(r, w)| r.end != line.caret && !self.is_right(w)).map(|(r, _)| r).collect()
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let mut lists: Vec<std::vec::IntoIter<String>> = self
            .languages()
            .iter()
            .filter_map(|l| self.open.get(l))
            .map(|d| {
                let mut out = vec![];
                d.suggest(word, &mut out);
                out.into_iter()
            })
            .collect();
        // The best of each language before the second best of any.
        let mut out: Vec<String> = vec![];
        while out.len() < 6 {
            let next: Vec<String> = lists.iter_mut().filter_map(Iterator::next).collect();
            if next.is_empty() {
                break;
            }
            next.into_iter().for_each(|w| if !out.contains(&w) { out.push(w) });
        }
        out.truncate(6);
        out
    }
}

impl Aleph {
    pub fn start_spell(&mut self, data: &Path) {
        self.spell.dir = Some(data.join("dictionaries"));
        let own = self.spell.own_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        self.spell.own = own.lines().map(str::to_string).filter(|w| !w.is_empty()).collect();
    }

    pub fn spells(&self) -> bool {
        self.ws.settings.get("spellcheck") == true
    }

    pub fn tick_spell(&mut self, ctx: &egui::Context) {
        let all: Vec<Said> = self.spell.from.try_iter().collect();
        for s in all {
            self.spell.known.borrow_mut().clear();
            match s {
                Said::Ready(id, d) => {
                    self.spell.opening.remove(&id);
                    self.spell.open.insert(id, *d);
                }
                Said::Failed(id, why) => {
                    self.spell.opening.remove(&id);
                    let name = LANGUAGES.iter().find(|l| l.0 == id).map_or("", |l| l.1);
                    self.say(&format!("The dictionary for {name} can't be read: {why}"));
                    self.spell.failed.insert(id);
                }
            }
        }
        let wanted = if self.spells() { self.spell.languages() } else { vec![] };
        let had = self.spell.open.len();
        self.spell.open.retain(|id, _| wanted.contains(id));
        if had != self.spell.open.len() {
            self.spell.known.borrow_mut().clear();
        }
        for id in wanted {
            if self.spell.open.contains_key(&id) || self.spell.opening.contains(&id) || self.spell.failed.contains(&id) {
                continue;
            }
            match self.spell.files(&id) {
                Some((a, d)) => self.spell.start(&id, ctx, move || {
                    let get = |p: PathBuf| std::fs::read(p).map_err(|e| e.to_string());
                    read(&get(a)?, &get(d)?)
                }),
                None => drop(self.spell.failed.insert(id)),
            }
        }
    }

    /// Whether the word under a press is wrong: then what it may have meant is offered.
    pub(crate) fn offer_words(&mut self, atom: usize, at: Pos2) -> bool {
        let Some(e) = &self.edit else { return false };
        let Some(range) = self.spell.wrong(&e.line).into_iter().find(|r| r.contains(&atom)) else { return false };
        let word: String = e.line.atoms()[range.clone()].iter().map(|a| if let Atom::Char(c, _) = a { *c } else { ' ' }).collect();
        let list = self.spell.suggest(&word);
        self.spell.offer = Some(Offer { at, row: e.row.clone(), range, word, list, fresh: true });
        true
    }

    pub fn word_list(&mut self, ui: &Ui) {
        let Some(o) = &mut self.spell.offer else { return };
        let fresh = std::mem::take(&mut o.fresh);
        let (at, list, word, row, range) = (o.at, o.list.clone(), o.word.clone(), o.row.clone(), o.range.clone());
        // It is about the line as it was.
        let same = self.edit.as_ref().is_some_and(|e| e.row.uid == row.uid && e.line.atoms().get(range.clone()).is_some_and(|a| a.iter().map(|a| if let Atom::Char(c, _) = a { *c } else { ' ' }).eq(word.chars())));
        if !same || self.asking.is_some() || ui.input(|i| i.key_pressed(K::Escape)) {
            self.spell.offer = None;
            return;
        }
        let t = self.theme.clone();
        let (mut take, mut keep, mut more) = (None, false, false);
        let area = egui::Area::new(Id::new("wrong word")).fixed_pos(at + vec2(0.0, 12.0)).pivot(Align2::LEFT_TOP).order(egui::Order::Foreground).constrain(true).show(ui.ctx(), |ui| {
            chrome::card(&t).show(ui, |ui| {
                ui.set_width(240.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for w in &list {
                    if chrome::choice(ui, &t, w, "", false).clicked() {
                        take = Some(w.clone());
                    }
                }
                if list.is_empty() {
                    ui.label(egui::RichText::new("Nothing close to it").size(13.0).color(t.muted));
                }
                ui.separator();
                keep = chrome::choice(ui, &t, "Add to your words", "", false).clicked();
                more = chrome::choice(ui, &t, "The node's menu\u{2026}", "", false).clicked();
            });
        });
        let away = !fresh && ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
        if let Some(w) = take
            && let Some(e) = &mut self.edit
        {
            self.ws.end_typing();
            e.line.place(range.start, false);
            e.line.place(range.end, true);
            e.line.type_text(&w);
            self.typed();
            self.ws.end_typing();
        } else if keep {
            self.keep_word(&word);
        } else if more {
            self.menu = Some(row);
            self.asking_at = Some(at);
            self.asked_now = true;
            self.on_link = None;
            self.ask(crate::ask::Ask::Menu);
        } else if !away {
            return;
        }
        self.spell.offer = None;
    }

    pub fn keep_word(&mut self, word: &str) {
        self.spell.own.insert(word.replace('\u{2019}', "'"));
        self.spell.known.borrow_mut().clear();
        let mut all: Vec<&str> = self.spell.own.iter().map(String::as_str).collect();
        all.sort_unstable();
        let text = all.join("\n") + "\n";
        if let Some(f) = self.spell.own_file() {
            let wrote = f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(f, text));
            if let Err(e) = wrote {
                self.say(&format!("Your word couldn't be kept: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(raw: &str) -> Vec<String> {
        words(&Line::new(raw)).into_iter().map(|w| w.1).collect()
    }

    #[test]
    fn the_words_of_a_line_are_its_prose() {
        assert_eq!(found("Don\u{2019}t *fold* the co-op's map, ~let x~ v2 a_b #tag 'so'"), ["Don\u{2019}t", "fold", "the", "co-op's", "map", "so"]);
        assert_eq!(found("see https://example.org/pagge and [[id:x][a linkk]]"), ["see", "and"]);
    }

    #[test]
    fn a_word_is_right_in_any_language_or_in_your_own_list() {
        let mut s = Spell::default();
        s.open.insert("a".into(), *read(b"SET UTF-8\n", "2\nboat\nhouse\n".as_bytes()).unwrap());
        s.open.insert("b".into(), *read(b"SET ISO8859-1\n", b"1\nb\xe5t\n").unwrap());
        s.own.insert("Alef".into());
        let mut line = Line::new("Boat b\u{e5}t Alef hosue boat-house wrng");
        line.place(0, false);
        let said: Vec<_> = s.wrong(&line).into_iter().map(|r| r.start).collect();
        assert_eq!(said, [14, 31]);
        // The word the caret is at the end of is still being typed.
        line.place(line.len(), false);
        assert_eq!(s.wrong(&line).len(), 1);
    }
}
