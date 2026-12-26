//! Reading one heading's own lines, after `packages/org/src/parse.ts`.
//!
//! The reader never rebuilds a file: `doc.rs` keeps each heading's lines as
//! they were read, and an edit changes only the lines it is about. What is
//! here is what those lines *say*.

/// A task's keyword. Org's two defaults and no others, as Aleph reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Todo,
    Done,
}

/// What a heading's lines say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// The text: the heading's, or a code or quote block's body.
    pub content: String,
    pub task: Option<Task>,
    pub tags: Vec<String>,
    pub id: Option<String>,
    pub kind: Option<String>,
    pub query: Option<String>,
    pub color: Option<String>,
    pub created: Option<String>,
    pub note: String,
    /// The header arguments of a code block (`python :results output`).
    pub code_header: Option<String>,
    /// The drawer's keys that are the user's own, in order.
    pub properties: Vec<(String, String)>,
    /// The node a placement line stands for: a bare heading holding one link.
    pub placement: Option<String>,
    pub has_drawer: bool,
}

impl Block {
    pub fn is_code(&self) -> bool {
        self.kind.as_deref() == Some("code")
    }
    pub fn is_quote(&self) -> bool {
        self.kind.as_deref() == Some("quote")
    }
    pub fn is_search(&self) -> bool {
        self.kind.as_deref() == Some("search")
    }
}

/// Keys that are Aleph's own, so never a field of the user's
/// (`RESERVED_KEYS` in `packages/org/src/types.ts`).
const RESERVED: &[&str] = &[
    "ID", "CREATED", "UPDATED", "ALIASES", "ORIGIN", "CHANGED_BY", "MADE_AT", "GEO", "RADIUS", "QUIET",
    "ALEPH_ROLE", "PROPERTY", "TYPE", "MULTI", "REQUIRED", "HIDDEN", "TEMPLATE_DELETED", "VALUES", "SUGGEST",
    "DEFAULT", "SET_BY", "INVERSE", "PART_OF", "FROM_PARENT", "DATE_SHOW", "INVERSE_FOR", "PART_OF_FOR", "KIND",
    "QUERY", "FROM", "TO", "SORT", "GROUP", "FILTER", "FILTER_QUERY", "SHOW", "LAYOUT", "CARD_PICTURE", "NUMBERED", "ICON",
    "COVER", "TEMPLATE_TAG", "TEMPLATE_SOURCE", "COLOR", "EXTENDS", "CHILDREN", "TASK", "TASK_FIELD", "TASK_DONE",
    "TASK_TODO", "CLIPPINGS", "TEXT_BY", "TEXT", "BUILT", "LAST_REPEAT", "NOTER_PAGE", "NOTER_DOCUMENT", "TRASHED",
    "TRASHED_FROM", "TRASHED_MENTION", "TRASHED_VALUE", "TRASHED_FIELD", "VALUE_LABEL",
];

pub fn is_reserved(key: &str) -> bool {
    const ORG: [&str; 28] = [
        "ALLTAGS", "BLOCKED", "CLOCKSUM", "CLOCKSUM_T", "CLOSED", "DEADLINE", "FILE", "ITEM", "PRIORITY", "SCHEDULED", "TAGS",
        "TIMESTAMP", "TIMESTAMP_IA", "TODO", "ARCHIVE", "CATEGORY", "SUMMARY", "DESCRIPTION", "CUSTOM_ID", "LOCATION",
        "LOGGING", "COLUMNS", "VISIBILITY", "UNNUMBERED", "ORDERED", "NOBLOCKING", "STYLE", "EFFORT",
    ];
    RESERVED.contains(&key) || ORG.contains(&key)
}

/// How many stars open `line`; 0 for a line that is no heading.
pub fn heading_level(line: &str) -> usize {
    let t = line.trim_end();
    let stars = t.bytes().take_while(|b| *b == b'*').count();
    if stars > 0 && (stars == t.len() || t.as_bytes()[stars] == b' ') { stars } else { 0 }
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%' | '-')
}

/// A heading's text cut from the tags at its end.
pub fn split_tags(text: &str) -> (&str, Vec<String>) {
    let t = text.trim_end();
    let Some(at) = t.rfind([' ', '\t']) else { return (text, vec![]) };
    let run = &t[at + 1..];
    if run.len() < 3 || !run.starts_with(':') || !run.ends_with(':') {
        return (text, vec![]);
    }
    let tokens: Vec<&str> = run[1..run.len() - 1].split(':').filter(|s| !s.is_empty()).collect();
    let good = |s: &&str| s.chars().all(is_tag_char);
    if t[..=at].ends_with("  ") {
        // The writer's own two spaces: what is no tag is dropped, the rest kept.
        let tags: Vec<String> = tokens.iter().filter(|s| good(s)).map(|s| s.to_string()).collect();
        if !tags.is_empty() {
            return (&t[..at - 1], tags);
        }
    } else if !tokens.is_empty() && tokens.iter().all(good) {
        return (&t[..at], tokens.iter().map(|s| s.to_string()).collect());
    }
    (text, vec![])
}

fn split_task(text: &str) -> (Option<Task>, &str) {
    for (word, task) in [("TODO", Task::Todo), ("DONE", Task::Done)] {
        if text == word {
            return (Some(task), "");
        }
        if let Some(rest) = text.strip_prefix(word).and_then(|r| r.strip_prefix(' ')) {
            return (Some(task), rest);
        }
    }
    (None, text)
}

/// A heading's text after its stars: the text, its keyword and its tags.
pub fn read_heading(after_stars: &str) -> (String, Option<Task>, Vec<String>) {
    let (tagless, tags) = split_tags(after_stars);
    let (task, content) = split_task(tagless.trim_start());
    (content.trim_end().to_string(), task, tags)
}

/// The other way: what goes after the stars, its newline included.
pub fn write_heading(content: &str, task: Option<Task>, tags: &[String]) -> String {
    let word = match task {
        Some(Task::Todo) => "TODO ",
        Some(Task::Done) => "DONE ",
        None => "",
    };
    let content = content.replace('\n', " ");
    let content = if task.is_none() { content.trim() } else { content.trim_end() };
    let tags = if tags.is_empty() { String::new() } else { format!("  :{}:", tags.join(":")) };
    format!(" {word}{content}{tags}\n")
}

/// The id of a heading that is one link and nothing else.
pub(crate) fn sole_link(s: &str) -> Option<&str> {
    let rest = s.trim().strip_prefix("[[")?;
    let rest = rest.strip_prefix("id:").or_else(|| rest.strip_prefix("ref:"))?;
    let end = rest.find(']')?;
    let id = &rest[..end];
    if id.is_empty() || id.contains('[') {
        return None;
    }
    if &rest[end..] == "]]" {
        return Some(id);
    }
    let label = rest[end..].strip_prefix("][")?;
    // The first `]]` at the label's own depth has to be the end of the text.
    let (mut depth, mut i) = (1, 0);
    while i < label.len() {
        let here = &label[i..];
        if here.starts_with("[[id:") || here.starts_with("[[ref:") {
            depth += 1;
            i += 5;
        } else if here.starts_with("]]") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return (i == label.len()).then_some(id);
            }
        } else {
            i += here.chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}

/// What a body line is part of; an edit of one part leaves the others' lines alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Planning,
    Drawer,
    /// A code or quote block's lines, its begin and end included.
    Body,
    Note,
}

fn is_planning(line: &str) -> bool {
    let mut rest = line.trim();
    let mut found = false;
    while !rest.is_empty() {
        let Some(after) = ["CLOSED:", "SCHEDULED:", "DEADLINE:"].iter().find_map(|k| rest.strip_prefix(k)) else {
            return false;
        };
        let after = after.trim_start();
        let close = if after.starts_with('[') { ']' } else if after.starts_with('<') { '>' } else { return false };
        let Some(end) = after.find(close) else { return false };
        rest = after[end + 1..].trim_start();
        found = true;
    }
    found
}

/// `body` with the time its task was done, or without one. Org keeps it first
/// on the planning line, before when the task is scheduled and due.
pub fn with_closed(body: &str, at: Option<&str>) -> String {
    let first = body.split_inclusive('\n').next().filter(|l| is_planning(l));
    let mut line = first.unwrap_or("").trim().to_string();
    if let Some(i) = line.find("CLOSED:") {
        let end = line[i..].find(']').map_or(line.len(), |n| i + n + 1);
        line = format!("{}{}", &line[..i], line[end..].trim_start()).trim().to_string();
    }
    if let Some(at) = at {
        line = format!("CLOSED: {at} {line}").trim().to_string();
    }
    let rest = &body[first.map_or(0, str::len)..];
    if line.is_empty() { rest.to_string() } else { format!("{line}\n{rest}") }
}

/// `body` with its planning line, drawer and note each passed through `f`, a line at a time; a code block stays as it is.
pub fn map_lines(body: &str, kind: Option<&str>, f: impl Fn(&str) -> Option<String>) -> String {
    let kinds = parts(body, kind);
    lines(body).zip(kinds).map(|(l, part)| if part == Part::Body { l.to_string() } else { f(l).unwrap_or_else(|| l.to_string()) }).collect()
}

/// A leading comma Org's writers put before a line that would read as structure.
fn is_escaped_structure(line: &str) -> bool {
    let bare = line.trim_start_matches(',');
    if bare.len() == line.len() {
        return false;
    }
    is_structure(bare)
}

fn is_structure(bare: &str) -> bool {
    let t = bare.trim_start();
    heading_level(bare) > 0
        || t == ":PROPERTIES:"
        || ["CLOSED: ", "SCHEDULED: ", "DEADLINE: "].iter().any(|k| t.starts_with(k))
}

pub fn escape_note_line(line: &str) -> String {
    if is_structure(line.trim_start_matches(',')) { format!(",{line}") } else { line.to_string() }
}

fn unescape_note_line(line: &str) -> &str {
    if is_escaped_structure(line) { &line[1..] } else { line }
}

/// `*` and `#+` at the start of a code line, behind one comma.
fn unescape_code_line(line: &str) -> String {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let bare = rest.trim_start_matches(',');
    if rest.starts_with(',') && (bare.starts_with('*') || bare.starts_with("#+")) {
        return format!("{}{}", &line[..indent], &rest[1..]);
    }
    line.to_string()
}

fn escape_code_line(line: &str) -> String {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let bare = line[indent..].trim_start_matches(',');
    if bare.starts_with('*') || bare.starts_with("#+") {
        return format!("{},{}", &line[..indent], &line[indent..]);
    }
    line.to_string()
}

fn keyword_is(line: &str, word: &str) -> bool {
    line.trim().eq_ignore_ascii_case(word)
}

/// The lines of `text`, each with its newline.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
}

/// Which part each of a body's lines is.
pub(crate) fn parts(body: &str, kind: Option<&str>) -> Vec<Part> {
    let mut out = Vec::new();
    let (mut drawer, mut inside, mut read_block, mut planned) = (false, false, false, false);
    let (begin, end) = if kind == Some("quote") { ("#+begin_quote", "#+end_quote") } else { ("#+begin_src", "#+end_src") };
    for (i, line) in lines(body).enumerate() {
        let t = line.trim_end();
        let d = t.trim_start();
        let part = if inside {
            inside = !keyword_is(t, end);
            Part::Body
        } else if i == 0 && is_planning(t) {
            planned = true;
            Part::Planning
        } else if t == ":PROPERTIES:" || (i == usize::from(planned) && d == ":PROPERTIES:") {
            drawer = true;
            Part::Drawer
        } else if drawer {
            drawer = d != ":END:";
            Part::Drawer
        } else if matches!(kind, Some("code" | "quote")) && !read_block && {
            let first = d.split_whitespace().next().unwrap_or("");
            first.eq_ignore_ascii_case(begin) && (kind == Some("code") || first.len() == d.len())
        } {
            inside = true;
            read_block = true;
            Part::Body
        } else {
            Part::Note
        };
        out.push(part);
    }
    out
}

/// A drawer line's key and value, the key without its `+`.
pub(crate) fn drawer_entry(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix(':')?;
    let colon = rest.find(':')?;
    let key = &rest[..colon];
    Some((key.strip_suffix('+').unwrap_or(key), rest[colon + 1..].trim()))
}

/// Reads a heading from what follows its stars and the lines under it.
pub fn read_block(head: &str, body: &str) -> Block {
    let (content, task, tags) = read_heading(head.trim_end_matches(['\n', '\r']));
    let mut b = Block { content, task, tags, ..Block::default() };
    let kind = lines(body)
        .zip(parts(body, None))
        .filter(|(_, p)| *p == Part::Drawer)
        .filter_map(|(l, _)| drawer_entry(l))
        .filter(|(k, v)| *k == "KIND" && !v.is_empty())
        .last()
        .map(|(_, v)| v.to_string());
    let parts = parts(body, kind.as_deref());
    let (mut note, mut block): (Vec<&str>, Vec<&str>) = (vec![], vec![]);
    for (line, part) in lines(body).zip(&parts) {
        let line = line.trim_end_matches(['\n', '\r']);
        match part {
            Part::Planning => {}
            Part::Note => note.push(unescape_note_line(line.trim_end())),
            Part::Body => block.push(line),
            Part::Drawer => {
                b.has_drawer = true;
                let Some((key, value)) = drawer_entry(line) else { continue };
                let some = || (!value.is_empty()).then(|| value.to_string());
                match key {
                    "PROPERTIES" | "END" => {}
                    "ID" => b.id = some(),
                    "KIND" => b.kind = some(),
                    "QUERY" => b.query = some(),
                    "COLOR" => b.color = some(),
                    "CREATED" => b.created = some(),
                    _ if key.is_empty() || RESERVED.contains(&key) => {}
                    _ => b.properties.push((key.to_string(), value.to_string())),
                }
            }
        }
    }
    let heading_text = b.content.clone();
    let mut opening = None;
    if let Some((first, rest)) = block.split_first() {
        let inner = match rest.split_last() {
            Some((last, inner)) if keyword_is(last, "#+end_src") || keyword_is(last, "#+end_quote") => inner,
            _ => rest,
        };
        if b.is_code() {
            let indent = first.len() - first.trim_start_matches([' ', '\t']).len();
            let header = first.trim()["#+begin_src".len()..].trim();
            b.code_header = (!header.is_empty()).then(|| header.to_string());
            let cut = |l: &str| {
                let n = l.bytes().take(indent).take_while(|c| matches!(c, b' ' | b'\t')).count();
                unescape_code_line(&l[n..])
            };
            b.content = inner.iter().map(|l| cut(l)).collect::<Vec<_>>().join("\n");
        } else {
            let said: Vec<&str> = inner.iter().map(|l| unescape_note_line(l.trim())).filter(|l| !l.is_empty()).collect();
            b.content = said.join(" ");
        }
        if !heading_text.is_empty() {
            opening = Some(heading_text.as_str());
        }
    }
    let note: Vec<&str> = opening.into_iter().chain(note).collect();
    b.note = normalize_note(&note.join("\n"));
    if !b.has_drawer && b.task.is_none() && b.tags.is_empty() && b.note.is_empty() {
        b.placement = sole_link(&b.content).map(str::to_string);
    }
    b
}

/// A note as the file holds it: no spaces at a line's end, no blank lines around it.
pub fn normalize_note(note: &str) -> String {
    let lines: Vec<&str> = note.lines().map(str::trim_end).collect();
    let from = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
    let to = lines.iter().rposition(|l| !l.is_empty()).map_or(from, |i| i + 1);
    lines[from..to].join("\n")
}

/// `body` with its note changed and every other line as it was.
pub fn with_note(body: &str, kind: Option<&str>, note: &str) -> String {
    let mut out: String =
        lines(body).zip(parts(body, kind)).filter(|(_, p)| *p != Part::Note).map(|(l, _)| l).collect();
    let note = normalize_note(note);
    if note.is_empty() {
        return out;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for line in note.split('\n') {
        out.push_str(&escape_note_line(line));
        out.push('\n');
    }
    out
}

/// `body` with a code block's code changed, its header line kept.
pub fn with_code(body: &str, code: &str) -> String {
    let parts = parts(body, Some("code"));
    let mut out = String::new();
    let mut written = false;
    let ends = parts.iter().rposition(|p| *p == Part::Body);
    let write = |out: &mut String| {
        for line in code.split('\n') {
            out.push_str(&escape_code_line(line));
            out.push('\n');
        }
    };
    for (i, (line, part)) in lines(body).zip(&parts).enumerate() {
        if *part != Part::Body {
            out.push_str(line);
        } else if !written {
            out.push_str(line);
            write(&mut out);
            written = true;
        } else if Some(i) == ends {
            out.push_str(line);
        }
    }
    if !written {
        out.push_str("#+begin_src\n");
        write(&mut out);
        out.push_str("#+end_src\n");
    }
    out
}

/// `body` with a quote's passage changed: one line in its block, which stands
/// where it stood, or after the drawer.
pub fn with_quote(body: &str, passage: &str) -> String {
    let parts = parts(body, Some("quote"));
    let at = parts.iter().position(|p| *p == Part::Body).unwrap_or_else(|| parts.iter().rposition(|p| *p != Part::Note).map_or(0, |i| i + 1));
    let said = passage.replace('\n', " ").trim().to_string();
    let block = match said.as_str() {
        "" => "#+begin_quote\n#+end_quote\n".to_string(),
        s => format!("#+begin_quote\n{}\n#+end_quote\n", escape_note_line(s)),
    };
    let around = |part: &[Part], from: usize| -> String { lines(body).skip(from).zip(part).filter(|(_, p)| **p != Part::Body).map(|(l, _)| l).collect() };
    let mut out = around(&parts[..at], 0);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out + &block + &around(&parts[at..], at)
}

/// A body with its code or quote block taken out.
pub fn without_block(body: &str, kind: Option<&str>) -> String {
    lines(body).zip(parts(body, kind)).filter(|(_, p)| *p != Part::Body).map(|(l, _)| l).collect()
}

/// A code block's language, the rest of its header kept.
pub fn with_language(body: &str, language: &str) -> String {
    let mut first = true;
    lines(body)
        .zip(parts(body, Some("code")))
        .map(|(line, part)| {
            if part != Part::Body || !std::mem::take(&mut first) {
                return line.to_string();
            }
            let mut words = line.split_whitespace();
            let begin = words.next().unwrap_or("#+begin_src");
            let rest: Vec<&str> = words.skip_while(|w| !w.starts_with([':', '-', '+'])).collect();
            let all: Vec<&str> = [begin, language].into_iter().filter(|w| !w.is_empty()).chain(rest).collect();
            all.join(" ") + "\n"
        })
        .collect()
}

/// `body` with one drawer key set, the drawer made when there is none.
pub fn with_key(body: &str, kind: Option<&str>, key: &str, value: &str) -> String {
    let parts = parts(body, kind);
    let entry = if value.is_empty() { format!(":{key}:\n") } else { format!(":{key}: {value}\n") };
    if !parts.contains(&Part::Drawer) {
        let planning: usize = lines(body).zip(&parts).filter(|(_, p)| **p == Part::Planning).map(|(l, _)| l.len()).sum();
        let newline = if planning > 0 && !body[..planning].ends_with('\n') { "\n" } else { "" };
        return format!("{}{newline}:PROPERTIES:\n{entry}:END:\n{}", &body[..planning], &body[planning..]);
    }
    let is_key = |l: &str| drawer_entry(l).is_some_and(|(k, _)| k == key);
    let has = lines(body).zip(&parts).any(|(l, p)| *p == Part::Drawer && is_key(l));
    let mut out = String::new();
    let mut done = false;
    for (line, part) in lines(body).zip(&parts) {
        let here = *part == Part::Drawer && !done && if has { is_key(line) } else { line.trim() == ":END:" };
        if here {
            out.push_str(&entry);
            done = true;
            if has {
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

/// The value of a key's first line, an empty one too.
pub fn drawer_value(body: &str, key: &str) -> Option<String> {
    if !body.contains(key) {
        return None;
    }
    lines(body).zip(parts(body, None)).filter(|(_, p)| *p == Part::Drawer).filter_map(|(l, _)| drawer_entry(l)).find(|(k, _)| *k == key).map(|(_, v)| v.to_string())
}

/// Every value a key has in the drawer, in order.
pub fn drawer_values(body: &str, key: &str) -> Vec<String> {
    lines(body)
        .zip(parts(body, None))
        .filter(|(_, p)| *p == Part::Drawer)
        .filter_map(|(l, _)| drawer_entry(l))
        .filter(|(k, v)| *k == key && !v.is_empty())
        .map(|(_, v)| v.to_string())
        .collect()
}

/// `body` with every line of one drawer key gone.
pub fn without_key(body: &str, kind: Option<&str>, key: &str) -> String {
    let parts = parts(body, kind);
    lines(body).zip(&parts).filter(|(l, p)| **p != Part::Drawer || drawer_entry(l).is_none_or(|(k, _)| k != key)).map(|(l, _)| l).collect()
}

/// `body` with a key that may have several lines, the second and later marked `+`.
pub fn with_repeated(body: &str, kind: Option<&str>, key: &str, values: &[String]) -> String {
    let mut out = without_key(body, kind, key);
    let Some((first, rest)) = values.split_first() else { return out };
    out = with_key(&out, kind, key, first);
    for v in rest {
        let parts = parts(&out, kind);
        let end: usize = lines(&out).zip(&parts).take_while(|(l, p)| **p != Part::Drawer || l.trim() != ":END:").map(|(l, _)| l.len()).sum();
        out.insert_str(end, &format!(":{key}+: {v}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_with_everything() {
        let b = read_block(
            " TODO Call the printer  :work:urgent:\n",
            "SCHEDULED: <2026-10-01 Thu>\n:PROPERTIES:\n:ID: a-1\n:rating: 5\n:END:\nBefore noon.\n",
        );
        assert_eq!((b.content.as_str(), b.task), ("Call the printer", Some(Task::Todo)));
        assert_eq!(b.tags, ["work", "urgent"]);
        assert_eq!(b.id.as_deref(), Some("a-1"));
        assert_eq!(b.properties, [("rating".into(), "5".into())]);
        assert_eq!(b.note, "Before noon.");
    }

    #[test]
    fn a_ratio_is_no_tag() {
        assert_eq!(read_heading(" ratio :1.5:").0, "ratio :1.5:");
        assert_eq!(read_heading(" long one :a:b:"), ("long one".into(), None, vec!["a".into(), "b".into()]));
    }

    #[test]
    fn placement_is_bare_and_whole() {
        assert_eq!(read_block(" [[id:x][A [[id:y][b]] c]]\n", "").placement.as_deref(), Some("x"));
        assert_eq!(read_block(" [[id:x]]\n", "").placement.as_deref(), Some("x"));
        assert_eq!(read_block(" [[id:x][A]] and more\n", "").placement, None);
        assert_eq!(read_block(" [[id:x][A]]\n", ":PROPERTIES:\n:ID: q\n:END:\n").placement, None);
    }

    #[test]
    fn a_note_changes_alone() {
        let body = ":PROPERTIES:\n:ID: a\n:odd   : kept\n:END:\nold\n";
        let new = with_note(body, None, "* not a heading\nfine\n\n");
        assert_eq!(new, ":PROPERTIES:\n:ID: a\n:odd   : kept\n:END:\n,* not a heading\nfine\n");
        assert_eq!(read_block(" x\n", &new).note, "* not a heading\nfine");
    }

    #[test]
    fn code_survives_an_edit() {
        let body = ":PROPERTIES:\n:KIND: code\n:END:\n#+begin_src org :x y\n,* a\n#+end_src\nafter\n";
        let b = read_block(" \n", body);
        assert_eq!((b.content.as_str(), b.code_header.as_deref(), b.note.as_str()), ("* a", Some("org :x y"), "after"));
        assert_eq!(with_code(body, "* a"), body);
        assert_eq!(read_block(" \n", &with_code(body, "#+x\n\n  *y")).content, "#+x\n\n  *y");
    }

    #[test]
    fn a_key_is_set_in_place() {
        assert_eq!(with_key("note\n", None, "ID", "z"), ":PROPERTIES:\n:ID: z\n:END:\nnote\n");
        let body = ":PROPERTIES:\n:ID: a\n:UPDATED: old\n:END:\n";
        assert_eq!(with_key(body, None, "UPDATED", "new"), body.replace("old", "new"));
    }
}
