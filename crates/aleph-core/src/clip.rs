//! Rows lifted out of the outline, for the clipboard, and put back as copies,
//! and text from elsewhere read for the rows it holds
//! (`packages/shared/src/paste-outline.ts`).

use crate::doc::{Key, Workspace};
use crate::org::{self, Task};
use crate::{dates, inline};

/// A row on its own: its lines, and the rows under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lifted {
    head: String,
    body: String,
    id: Option<String>,
    pub under: Vec<Lifted>,
}

impl Lifted {
    fn plain(text: &str, task: Option<Task>, under: Vec<Lifted>) -> Self {
        Self { head: org::write_heading(&inline::from_text(text), task, &[]), body: String::new(), id: None, under }
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim().is_empty())
}

/// The length of a list item's marker, its spaces included.
fn item(body: &str) -> usize {
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match body[digits..].chars().next() {
        Some('.' | ')') if (1..=9).contains(&digits) => digits + 1,
        Some(c @ ('-' | '*' | '+' | '•')) if digits == 0 => c.len_utf8(),
        _ => return 0,
    };
    let rest = &body[mark..];
    let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if spaces == 0 { 0 } else { mark + spaces }
}

/// The level of a Markdown heading, and its text.
fn heading(body: &str) -> Option<(usize, &str)> {
    let n = body.bytes().take_while(|b| *b == b'#').count();
    let rest = &body[n..];
    ((1..=6).contains(&n) && rest.starts_with([' ', '\t'])).then(|| (n, rest.trim()))
}

/// Whether a text is Org's headings: a drawer, a heading two stars deep, or nothing else.
pub fn is_org(text: &str) -> bool {
    let deep = |l: &str| org::heading_level(l) > 1 && l.trim_start_matches('*').starts_with(' ');
    let drawer = |l: &str| l.trim().eq_ignore_ascii_case(":PROPERTIES:");
    let mut any = false;
    lines(text).any(|l| deep(l) || drawer(l))
        || lines(text).all(|l| {
            any = true;
            org::heading_level(l) > 0 && l.starts_with("* ")
        }) && any
}

/// Whether a text of several lines holds rows with depth or marks.
pub fn has_structure(text: &str) -> bool {
    let mut all = lines(text);
    let Some(first) = all.next().map(indent_of) else { return false };
    if lines(text).nth(1).is_none() {
        return false;
    }
    is_org(text) || all.any(|l| indent_of(l) > first) || lines(text).any(|l| item(l.trim_start()) > 0 || heading(l).is_some())
}

/// Indented text and Markdown as rows: a line's parent is the nearest one above
/// it with less indent, and a Markdown heading holds what follows it.
fn outline(text: &str) -> Vec<Lifted> {
    struct Open {
        text: String,
        task: Option<Task>,
        level: usize,
        indent: usize,
        under: Vec<Lifted>,
    }
    fn shut(stack: &mut Vec<Open>, roots: &mut Vec<Lifted>) {
        let Some(o) = stack.pop() else { return };
        let row = Lifted::plain(&o.text, o.task, o.under);
        stack.last_mut().map_or(roots, |p| &mut p.under).push(row);
    }
    let (mut roots, mut stack): (Vec<Lifted>, Vec<Open>) = (vec![], vec![]);
    for raw in lines(text) {
        let (indent, mut body) = (indent_of(raw), raw.trim());
        let (mut level, mut task) = (0, None);
        if let Some((n, t)) = heading(body) {
            (level, body) = (n, t);
        } else if let n @ 1.. = item(body) {
            body = &body[n..];
            for (mark, state) in [("[ ] ", Task::Todo), ("[x] ", Task::Done), ("[X] ", Task::Done)] {
                if let Some(rest) = body.strip_prefix(mark) {
                    (body, task) = (rest, Some(state));
                }
            }
        }
        while stack.last().is_some_and(|o| if level > 0 { o.level == 0 || o.level >= level } else { o.level == 0 && o.indent >= indent }) {
            shut(&mut stack, &mut roots);
        }
        stack.push(Open { text: body.trim().to_string(), task, level, indent, under: vec![] });
    }
    while !stack.is_empty() {
        shut(&mut stack, &mut roots);
    }
    roots
}

/// The rows a text holds.
pub fn rows_of(text: &str) -> Vec<Lifted> {
    let text = text.replace("\r\n", "\n");
    if !is_org(&text) {
        return outline(&text);
    }
    // What stands before the first heading is a file's own, and no row.
    let at = text.lines().take_while(|l| org::heading_level(l) == 0).map(|l| l.len() + 1).sum::<usize>().min(text.len());
    let ws = Workspace::of_texts(std::path::Path::new(""), &[("home.org".to_string(), text[at..].to_string())].into());
    let mut out = outline(&text[..at]);
    out.extend(ws.rows(ws.home()).map(|k| ws.lift(k)));
    out
}

/// The lines a paste with no structure becomes: the first goes on where the
/// caret is, and no row is blank or starts with a space.
pub fn plain_lines(text: &str, at_start: bool) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let mut rows: Vec<String> = lines(rest).map(|l| l.trim_start().to_string()).collect();
    let mut head = if at_start { first.trim_start() } else { first }.to_string();
    if at_start && head.is_empty() && !rows.is_empty() {
        head = rows.remove(0);
    }
    rows.insert(0, head);
    rows
}

/// The one web address a text is, `https://` put before a name such as `example.org`.
pub fn web_address(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return (inline::addresses_in(t) == [(0, t.len())]).then(|| t.to_string());
    }
    let host = t.split(['/', '?', '#']).next()?;
    let parts: Vec<&str> = host.split('.').collect();
    let named = |p: &&str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-');
    // The ends of names people type; `main.rs` and `notes.md` are files.
    const ENDS: &str = " com org net edu gov info io app dev ai blog cloud design me co se no dk fi de fr es pt it nl be ch at uk ie us ca br jp cn kr in au nz eu tv xyz site online shop tech wiki news page art museum ";
    let known = parts.len() > 1 && parts.iter().all(named) && ENDS.contains(&format!(" {} ", parts[parts.len() - 1].to_lowercase()));
    known.then(|| format!("https://{t}"))
}

/// The node an address of Aleph's own names, `aleph://id/…`.
pub fn node_address(text: &str) -> Option<&str> {
    let id = text.trim().strip_prefix("aleph://id/")?.trim_end_matches('/');
    (!id.is_empty() && !id.contains(['/', ' ', '\n'])).then_some(id)
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A line's text as HTML.
pub fn html(raw: &str) -> String {
    let mut out = String::new();
    for p in inline::pieces(raw) {
        let s = p.style;
        let mut text = safe(&p.text);
        for (on, tag) in [(s.code, "code"), (s.highlight, "mark"), (s.strike, "s"), (s.underline, "u"), (s.italic, "em"), (s.bold, "strong")] {
            if on {
                text = format!("<{tag}>{text}</{tag}>");
            }
        }
        if let Some(inline::Target::Web(url)) = &p.link {
            text = format!("<a href=\"{}\">{text}</a>", safe(url));
        }
        out.push_str(&text);
    }
    out
}

impl Workspace {
    pub fn lift(&self, key: Key) -> Lifted {
        let (head, body) = self.lines(key);
        let end = |s: &str| if s.is_empty() || s.ends_with('\n') { s.to_string() } else { format!("{s}\n") };
        Lifted { head: end(head), body: end(body), id: self.id(key).map(str::to_string), under: self.node(key).children.iter().map(|k| self.lift(*k)).collect() }
    }

    /// Makes a lifted row, and those under it, at `at` in `parent`'s list. Its
    /// nodes are new ones; `keep` leaves an id no node here has.
    pub fn put(&mut self, row: &Lifted, parent: Key, at: usize, keep: bool) -> Key {
        let taken = |ws: &Self, id: &str| ws.find(id).is_some() || ws.trash().iter().any(|t| ws.subtree(*t).iter().any(|k| ws.id(*k) == Some(id)));
        let kept = keep && row.id().is_some_and(|id| !taken(self, id));
        let new = self.insert_bare(parent, at, "", "");
        self.rewrite(new, Some(row.head.clone()), row.body.clone());
        let bare = self.block(new).placement.is_some() && row.under.is_empty();
        if !bare && !kept {
            for k in ["CREATED", "UPDATED"] {
                self.set_setting(new, k, None);
            }
            self.set_setting(new, "ID", Some(&dates::new_block_id()));
        }
        for r in &row.under {
            self.put(r, new, usize::MAX, keep);
        }
        self.settle_filing(new);
        // A tagged row went to the Library, and a line stands here for it.
        if self.node(new).parent == Some(parent) { new } else { self.node(parent).children.get(at).or(self.node(parent).children.last()).copied().unwrap_or(new) }
    }

    /// Rows as Org's headings and nothing Aleph keeps for itself, for another program.
    pub fn as_org(&self, rows: &[Key]) -> String {
        fn write(ws: &Workspace, out: &mut String, row: Key, depth: usize, above: &mut Vec<Key>) {
            let node = ws.shown(row);
            let b = ws.block(node);
            let text = if b.is_code() || b.is_quote() { "" } else { &b.content };
            out.push_str(&"*".repeat(depth));
            out.push_str(&org::write_heading(text, b.task, &b.tags));
            if b.is_code() {
                out.push_str(&org::with_code("", &b.content));
            } else if b.is_quote() {
                out.push_str(&format!("#+begin_quote\n{}\n#+end_quote\n", b.content));
            }
            b.note.lines().for_each(|l| out.push_str(&format!("{}\n", org::escape_note_line(l))));
            if !above.contains(&node) {
                above.push(node);
                ws.rows(node).for_each(|r| write(ws, out, r, depth + 1, above));
                above.pop();
            }
        }
        let mut out = String::new();
        rows.iter().for_each(|r| write(self, &mut out, *r, 1, &mut vec![]));
        out
    }

    /// Rows as a list for a program that takes formatted text.
    pub fn as_html(&self, rows: &[Key]) -> String {
        fn write(ws: &Workspace, out: &mut String, rows: &[Key], above: &mut Vec<Key>) {
            out.push_str("<ul>");
            for row in rows {
                let node = ws.shown(*row);
                let b = ws.block(node);
                out.push_str("<li>");
                if b.is_code() {
                    out.push_str(&format!("<pre>{}</pre>", safe(&b.content)));
                } else {
                    out.push_str(match b.task {
                        Some(Task::Done) => "[x] ",
                        Some(Task::Todo) => "[ ] ",
                        None => "",
                    });
                    out.push_str(&html(&b.content));
                }
                b.note.lines().for_each(|l| out.push_str(&format!("<br>{}", safe(l))));
                let under: Vec<Key> = ws.rows(node).collect();
                if !under.is_empty() && !above.contains(&node) {
                    above.push(node);
                    write(ws, out, &under, above);
                    above.pop();
                }
                out.push_str("</li>");
            }
            out.push_str("</ul>");
        }
        let mut out = String::new();
        write(self, &mut out, rows, &mut vec![]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(rows: &[Lifted]) -> String {
        rows.iter().map(|r| format!("{}({})", r.head.trim(), shape(&r.under))).collect()
    }

    #[test]
    fn text_is_read_for_its_rows() {
        assert_eq!(shape(&rows_of("- Hull\n  - [x] Keel\n    - Bolts\n  1. Ribs\n- Sail")), "Hull(DONE Keel(Bolts())Ribs())Sail()");
        assert_eq!(shape(&rows_of("# Boat\nfirst\n## Hull\n- keel\n# Car")), "Boat(first()Hull(keel()))Car()");
        assert_eq!(shape(&rows_of("* TODO Meeting :work:\n** Child\n* Other")), "TODO Meeting  :work:(Child())Other()".replace("  :work:", " :work:").as_str());
        assert!(has_structure("a\n  b") && !has_structure("a\nb") && !has_structure("  one line"));
        assert!(is_org("* a\n* b") && !is_org("* a\n- b"));
    }

    #[test]
    fn plain_lines_have_no_blank_rows() {
        assert_eq!(plain_lines(" a\n\n  b\r\nc", false), [" a", "b", "c"]);
        assert_eq!(plain_lines("\n  b\nc", true), ["b", "c"]);
    }

    #[test]
    fn addresses_are_told_from_words() {
        assert_eq!(web_address(" example.org/a ").as_deref(), Some("https://example.org/a"));
        assert_eq!(web_address("https://example.org").as_deref(), Some("https://example.org"));
        assert_eq!(web_address("main.rs"), None);
        assert_eq!(web_address("see example.org"), None);
        assert_eq!(node_address("aleph://id/ab-c"), Some("ab-c"));
    }
}
