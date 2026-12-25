//! Emphasis, code and highlight in a heading's text, held to what Aleph's own
//! reader and writer make of the same texts (`tools/inline.mts`).

use aleph_core::inline::{Style, Unit, closed_at, from_text, pieces, write};
use serde_json::Value;

const LINK: &str = "[[id:a][Ana]]";

fn oracle() -> Value {
    serde_json::from_str(include_str!("fixtures/inline.json")).unwrap()
}

fn names(s: Style) -> String {
    let all = [(s.bold, "bold"), (s.italic, "italic"), (s.underline, "underline"), (s.strike, "strike"), (s.highlight, "highlight")];
    all.iter().filter(|a| a.0).map(|a| a.1).collect::<Vec<_>>().join(" ")
}

fn style(mark: &str, em: &str) -> Style {
    let has = |n: &str| em.split(' ').any(|e| e == n);
    Style { bold: has("bold"), italic: has("italic"), underline: has("underline"), strike: has("strike"), highlight: has("highlight"), code: !mark.is_empty(), verbatim: mark == "=" }
}

/// Neighbors of one style as one, as a line of characters holds them.
fn joined(list: impl IntoIterator<Item = (String, String, String)>) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = vec![];
    for p in list {
        match out.last_mut() {
            Some(l) if p.0 != "@" && l.0 != "@" && l.1 == p.1 && l.2 == p.2 => l.0 += &p.0,
            _ => out.push(p),
        }
    }
    out
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_string()
}

fn check(wrong: Vec<String>, all: usize) {
    assert!(wrong.is_empty(), "{} of {all} differ:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn markup_reads_as_it_does_in_aleph() {
    let o = oracle();
    let all = o["read"].as_array().unwrap();
    let mut wrong = vec![];
    for r in all {
        let ours = joined(pieces(r[0].as_str().unwrap()).into_iter().map(|p| {
            let mark = if p.style.verbatim { "=" } else if p.style.code { "~" } else { "" };
            (if p.link.is_some() { "@".into() } else { p.text }, mark.to_string(), names(p.style))
        }));
        let theirs = joined(r[1].as_array().unwrap().iter().map(|p| (text(&p[0]), text(&p[1]), text(&p[2]))));
        if ours != theirs {
            wrong.push(format!("{:?}\n   ours {ours:?}\n theirs {theirs:?}", r[0]));
        }
    }
    check(wrong, all.len());
}

#[test]
fn markup_is_written_as_aleph_writes_it() {
    let o = oracle();
    let all = o["write"].as_array().unwrap();
    let mut wrong = vec![];
    for r in all {
        let mut units = vec![];
        for p in r[0].as_array().unwrap() {
            let s = style(p[1].as_str().unwrap(), p[2].as_str().unwrap());
            match p[0].as_str().unwrap() {
                "@" => units.push(Unit::Link(LINK.into(), s)),
                t => units.extend(t.chars().map(|c| Unit::Char(c, s))),
            }
        }
        let ours = write(&units);
        if ours != r[1].as_str().unwrap() {
            wrong.push(format!("{}\n   ours {ours:?}\n theirs {:?}", r[0], r[1].as_str().unwrap()));
        }
    }
    check(wrong, all.len());
}

#[test]
fn typed_marks_close_where_aleph_closes_them() {
    let o = oracle();
    let all = o["typed"].as_array().unwrap();
    let mut wrong = vec![];
    for r in all {
        let t = r[0].as_str().unwrap();
        // Aleph counts in UTF-16 units; every character here is one.
        let ours = closed_at(t, t.len()).map(|(at, _, s)| (t[..at].chars().count() as u64, names(s)));
        let theirs = r[1].as_array().map(|h| (h[0].as_u64().unwrap(), text(&h[1])));
        if ours != theirs || from_text(t) != r[2].as_str().unwrap() {
            wrong.push(format!("{t:?}: {ours:?} {:?}, not {theirs:?} {:?}", from_text(t), r[2]));
        }
    }
    check(wrong, all.len());
}
