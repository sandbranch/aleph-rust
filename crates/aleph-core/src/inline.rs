//! A heading's text read into pieces: links, code and Org's emphasis, after
//! `packages/shared/src/org-inline.ts`.

const ZWSP: char = '\u{200B}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A node, by its id.
    Node(String),
    Web(String),
    File(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub highlight: bool,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub style: Style,
    pub link: Option<Target>,
}

/// A link found in a text: where it ends, what it opens, and how it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub end: usize,
    pub target: Target,
    pub label: String,
}

/// The bracket link that starts at byte `at`, if one does.
pub fn link_at(s: &str, at: usize) -> Option<Link> {
    let inner = s[at..].strip_prefix("[[")?;
    let close = inner.find(']')?;
    let address = &inner[..close];
    let target = if let Some(id) = address.strip_prefix("id:").or_else(|| address.strip_prefix("ref:")) {
        Target::Node(id.to_string())
    } else if let Some(path) = address.strip_prefix("file:") {
        Target::File(path.to_string())
    } else if address.starts_with("https://") || address.starts_with("http://") {
        Target::Web(address.to_string())
    } else {
        return None;
    };
    let after = at + 2 + close;
    if s[after..].starts_with("]]") {
        let label = match &target {
            Target::Node(_) => String::new(),
            Target::Web(a) | Target::File(a) => a.clone(),
        };
        return Some(Link { end: after + 2, target, label });
    }
    let from = after + s[after..].strip_prefix("][").map(|_| 2)?;
    let (mut depth, mut i) = (1, from);
    while i < s.len() {
        let here = &s[i..];
        if here.starts_with("[[id:") || here.starts_with("[[ref:") || here.starts_with("[[file:") {
            depth += 1;
            i += 2;
        } else if here.starts_with("]]") {
            depth -= 1;
            if depth == 0 {
                return Some(Link { end: i + 2, target, label: plain(&s[from..i]) });
            }
            i += 2;
        } else {
            i += here.chars().next()?.len_utf8();
        }
    }
    None
}

/// A link to a node, its label written so that no reader takes part of it for markup.
pub fn node_link(id: &str, label: &str) -> String {
    format!("[[id:{id}][{}]]", escape_label(label))
}

pub fn escape_label(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        out.push(c);
        let next = chars.get(i + 1);
        let opens = matches!(c, '*' | '/' | '_' | '+' | '=' | '~' | '`')
            && (c == '`' || i == 0 || is_pre(chars[i - 1]))
            && next.is_some_and(|n| !n.is_whitespace())
            && chars[i + 1..].contains(&c);
        if c == ZWSP || opens || (c == '[' && next == Some(&'[')) || (c == ']' && next.is_none_or(|n| *n == ']')) {
            out.push(ZWSP);
        }
    }
    out
}

fn is_pre(c: char) -> bool {
    c.is_whitespace() || c == ZWSP || "-('\"{".contains(c)
}

fn is_post(c: char) -> bool {
    c.is_whitespace() || c == ZWSP || "-.,:!?;'\")}[".contains(c)
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == ZWSP
}

/// A web address typed as it is, from `at` to its end.
fn bare_address(s: &str, at: usize) -> Option<usize> {
    let rest = &s[at..];
    if !(rest.starts_with("https://") || rest.starts_with("http://")) {
        return None;
    }
    let end = rest.find(|c: char| c.is_whitespace() || "<>[]\"".contains(c)).unwrap_or(rest.len());
    let shown = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\'']);
    (shown.len() > "https://".len()).then_some(at + shown.len())
}

struct Reader<'a> {
    s: &'a str,
    /// Where each bracket link starts and ends: markup never opens or closes inside one.
    links: Vec<(usize, Link)>,
    out: Vec<Piece>,
}

impl Reader<'_> {
    fn before(&self, i: usize, from: usize, nested: bool) -> bool {
        if i == from && nested {
            return true;
        }
        self.s[..i].chars().next_back().is_none_or(is_pre)
    }

    fn after(&self, i: usize, to: usize, nested: bool) -> bool {
        if i == to && nested {
            return true;
        }
        self.s[i..].chars().next().is_none_or(is_post)
    }

    fn close(&self, mark: &str, i: usize, from: usize, to: usize, nested: bool, over_links: bool) -> Option<usize> {
        let open = i + mark.len();
        if open >= to || self.s[open..].chars().next().is_none_or(is_space) {
            return None;
        }
        let anywhere = mark == "`";
        if !anywhere && !self.before(i, from, nested) {
            return None;
        }
        let mut j = open + self.s[open..].chars().next()?.len_utf8();
        while j + mark.len() <= to {
            if over_links && let Some((_, l)) = self.links.iter().find(|(a, l)| j >= *a && j < l.end) {
                j = l.end;
                continue;
            }
            if self.s[j..].starts_with(mark)
                && !self.s[..j].chars().next_back().is_some_and(is_space)
                && (anywhere || self.after(j + mark.len(), to, nested))
            {
                return Some(j);
            }
            j += self.s[j..].chars().next()?.len_utf8();
        }
        None
    }

    fn push(&mut self, text: &str, style: Style, link: Option<Target>) {
        let text: String = text.chars().filter(|c| *c != ZWSP).collect();
        if text.is_empty() && link.is_none() {
            return;
        }
        self.out.push(Piece { text, style, link });
    }

    fn read(&mut self, from: usize, to: usize, style: Style, nested: bool) {
        let (mut i, mut text) = (from, from);
        while i < to {
            if let Some((_, link)) = self.links.iter().find(|(a, _)| *a == i).cloned() {
                self.push(&self.s[text..i], style, None);
                self.push(&link.label, style, Some(link.target));
                i = link.end;
                text = i;
                continue;
            }
            let c = self.s[i..].chars().next().unwrap_or(' ');
            if c == 'h' && self.before(i, from, nested) && let Some(end) = bare_address(&self.s[..to], i) {
                self.push(&self.s[text..i], style, None);
                let address = self.s[i..end].to_string();
                self.push(&address.clone(), style, Some(Target::Web(address)));
                i = end;
                text = i;
                continue;
            }
            let mark = match c {
                '=' if self.s[i..].starts_with("==") => "==",
                '=' => "=",
                '~' => "~",
                '`' => "`",
                '*' => "*",
                '/' => "/",
                '_' => "_",
                '+' => "+",
                _ => "",
            };
            let code = matches!(mark, "=" | "~" | "`");
            if !mark.is_empty() && let Some(end) = self.close(mark, i, from, to, nested, !code) {
                self.push(&self.s[text..i], style, None);
                let mut inner = style;
                match mark {
                    "*" => inner.bold = true,
                    "/" => inner.italic = true,
                    "_" => inner.underline = true,
                    "+" => inner.strike = true,
                    "==" => inner.highlight = true,
                    _ => inner.code = true,
                }
                if code {
                    self.push(&self.s[i + mark.len()..end], inner, None);
                } else {
                    self.read(i + mark.len(), end, inner, true);
                }
                i = end + mark.len();
                text = i;
                continue;
            }
            i += c.len_utf8();
        }
        self.push(&self.s[text..to], style, None);
    }
}

/// `s` as it reads: its markers gone, each piece with its style and its link.
pub fn pieces(s: &str) -> Vec<Piece> {
    let mut links = vec![];
    let mut i = 0;
    while let Some(at) = s[i..].find("[[").map(|n| n + i) {
        match link_at(s, at) {
            Some(link) => {
                i = link.end;
                links.push((at, link));
            }
            None => i = at + 1,
        }
    }
    let mut r = Reader { s, links, out: vec![] };
    r.read(0, s.len(), Style::default(), false);
    r.out
}

/// The text alone, as a label or a search reads it.
pub fn plain(s: &str) -> String {
    pieces(s).into_iter().map(|p| p.text).collect()
}

/// The ids of the nodes `s` links to.
pub fn node_ids(s: &str) -> impl Iterator<Item = String> + '_ {
    s.match_indices("[[").filter_map(|(at, _)| match link_at(s, at)?.target {
        Target::Node(id) => Some(id),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(s: &str) -> Vec<(String, String)> {
        pieces(s)
            .into_iter()
            .map(|p| {
                let st = p.style;
                let flags = [(st.bold, 'b'), (st.italic, 'i'), (st.strike, 's'), (st.highlight, 'h'), (st.code, 'c')];
                (p.text, flags.iter().filter(|f| f.0).map(|f| f.1).collect())
            })
            .collect()
    }

    #[test]
    fn emphasis_nests_and_words_stay_words() {
        assert_eq!(styled("a *b /c/* d"), [
            ("a ".into(), "".into()),
            ("b ".into(), "b".into()),
            ("c".into(), "bi".into()),
            (" d".into(), "".into())
        ]);
        assert_eq!(plain("snake_case_name and 2*3*4"), "snake_case_name and 2*3*4");
        assert_eq!(styled("~x *y*~"), [("x *y*".into(), "c".into())]);
        assert_eq!(styled("==hot=="), [("hot".into(), "h".into())]);
    }

    #[test]
    fn links_read_as_their_labels() {
        let p = pieces("see [[id:q][Lena [draft]\u{200B}]] or [[https://example.org][the site]].");
        assert_eq!(p[1].link, Some(Target::Node("q".into())));
        assert_eq!(p[1].text, "Lena [draft]");
        assert_eq!(p[3].text, "the site");
        assert_eq!(plain("at https://example.org/a."), "at https://example.org/a.");
    }

    #[test]
    fn a_label_comes_back_whatever_it_holds() {
        for label in ["Q1 [draft]", "a]]b", "*bold* and /more/", "[[id:x]]", "`tick`", "plain", "a\u{200B}b"] {
            let link = node_link("n", label);
            let read = link_at(&link, 0).unwrap();
            assert_eq!(read.end, link.len(), "{link}");
            assert_eq!(read.label.replace('\u{200B}', ""), label.replace('\u{200B}', ""), "{link}");
        }
    }
}
