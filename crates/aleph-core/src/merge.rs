//! Two sets of changes to one folder made into one: yours, and those another
//! program or computer wrote to the files meanwhile. Rows are matched by
//! their ids, so a row moved here and edited there is moved and edited. What
//! can't be both keeps the later one in place and the other in a row after
//! it. The same three texts come to the same files on every computer,
//! whichever side each calls its own.

use crate::org::{self, Part};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub type Texts = BTreeMap<String, String>;

#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    pub texts: Texts,
    /// Rows whose text was changed on both sides, whose other text is in a row after them.
    pub twice: usize,
}

#[derive(Clone, PartialEq, Debug)]
struct Row {
    /// What follows the stars.
    head: String,
    body: String,
    gap: usize,
    up: String,
    kids: Vec<String>,
}

type Side = HashMap<String, Row>;

const FILE: &str = "file:";

/// Whether a name is a file's own; a row's without an id only begins with it.
fn is_file(key: &str) -> bool {
    key.starts_with(FILE) && !key.contains('\u{1}')
}

fn read(texts: &Texts) -> Side {
    let mut side = Side::new();
    for (path, text) in texts {
        let root = format!("{FILE}{path}");
        // Lines first gathered under their headings: a row's name needs its drawer.
        let mut rows: Vec<(usize, &str, String)> = vec![(0, "", String::new())];
        for line in org::lines(text) {
            match org::heading_level(line) {
                0 => rows.last_mut().expect("the file's own").2.push_str(line),
                level => rows.push((level, &line[level..], String::new())),
            }
        }
        let mut open: Vec<(usize, String)> = vec![];
        for (level, head, body) in rows {
            while open.last().is_some_and(|(l, _)| *l >= level) {
                open.pop();
            }
            let (above, up) = open.last().cloned().unwrap_or_default();
            let key = if level == 0 {
                root.clone()
            } else {
                // One id stands once. A copy of it, or a row with none, is known by where it is and
                // all it says: edited, it is another, and the one that was goes unless the other side edited it too.
                let own = org::drawer_value(&body, "ID").filter(|id| !id.is_empty() && !side.contains_key(id));
                own.unwrap_or_else(|| {
                    let whole = format!("{}\u{1}{}", head.trim(), body.trim_end());
                    let says = org::sole_link(head.trim()).filter(|_| body.trim().is_empty()).unwrap_or(&whole);
                    (0..).map(|n| format!("{up}\u{1}{says}\u{1}{n}")).find(|k| !side.contains_key(k)).expect("a name")
                })
            };
            if let Some(p) = side.get_mut(&up) {
                p.kids.push(key.clone());
            }
            side.insert(key.clone(), Row { head: head.to_string(), body, gap: level.saturating_sub(above + 1), up, kids: vec![] });
            open.push((level, key));
        }
    }
    side
}

/// The one that changed. `None` when both did, each in its own way.
fn pick<T: PartialEq + Clone>(base: Option<&T>, a: &T, b: &T) -> Option<T> {
    if a == b || base == Some(b) {
        Some(a.clone())
    } else if base == Some(a) {
        Some(b.clone())
    } else {
        None
    }
}

/// A text without the labels of its links to nodes: they are the nodes' names, and follow them.
fn unlabeled(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find("[[id:") {
        let link = &rest[i..];
        let (Some(label), Some(end)) = (link.find("]["), link.find("]]")) else { break };
        out.push_str(&rest[..i]);
        out.push_str(&link[..label.min(end)]);
        rest = &link[end..];
    }
    out + rest
}

/// `pick` for a text, where a link's label alone is no change of it.
fn pick_text(base: Option<&String>, a: &String, b: &String, first: bool) -> Option<String> {
    pick(base, a, b).or_else(|| {
        let (x, y) = (unlabeled(a), unlabeled(b));
        let to = pick(base.map(|t| unlabeled(t)).as_ref(), &x, &y)?;
        Some(if x == y { if first { a } else { b } } else if to == x { a } else { b }.clone())
    })
}

/// A row's lines cut by what they are.
#[derive(Default)]
struct Cut {
    planning: String,
    /// Each key with its lines, in order; the drawer's own two left out.
    drawer: Vec<(String, String)>,
    rest: String,
    has_drawer: bool,
}

fn cut(body: &str) -> Cut {
    let kind = org::drawer_value(body, "KIND");
    let mut c = Cut::default();
    for (line, part) in org::lines(body).zip(org::parts(body, kind.as_deref())) {
        match part {
            Part::Planning => c.planning.push_str(line),
            Part::Drawer => {
                c.has_drawer = true;
                match org::drawer_entry(line) {
                    Some(("PROPERTIES" | "END", _)) => {}
                    entry => {
                        let key = entry.map_or_else(|| line.trim().to_string(), |(k, _)| k.to_string());
                        match c.drawer.iter_mut().find(|d| d.0 == key) {
                            Some(d) => d.1.push_str(line),
                            None => c.drawer.push((key, line.to_string())),
                        }
                    }
                }
            }
            Part::Body | Part::Note => c.rest.push_str(line),
        }
    }
    c
}

/// Lines changed in different places on the two sides; `None` where they meet.
fn lines_of_both(base: &str, a: &str, b: &str) -> Option<String> {
    let [o, a, b] = [base, a, b].map(|t| org::lines(t).collect::<Vec<_>>());
    if o.len() * (a.len() + b.len()) > 4_000_000 {
        return None;
    }
    // For each line of `o`, the line of `x` it is, by the longest run in common.
    let same = |x: &[&str]| {
        let w = x.len() + 1;
        let mut t = vec![0u32; (o.len() + 1) * w];
        for i in (0..o.len()).rev() {
            for j in (0..x.len()).rev() {
                t[i * w + j] = if o[i] == x[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
            }
        }
        let (mut out, mut i, mut j) = (vec![None; o.len()], 0, 0);
        while i < o.len() && j < x.len() {
            if o[i] == x[j] {
                out[i] = Some(j);
                (i, j) = (i + 1, j + 1);
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        out
    };
    let (in_a, in_b) = (same(&a), same(&b));
    let mut out = String::new();
    let (mut i, mut j, mut k) = (0, 0, 0);
    loop {
        // Up to the next line all three have.
        let next = (i..o.len()).find(|n| in_a[*n].is_some() && in_b[*n].is_some());
        let (ei, ej, ek) = next.map_or((o.len(), a.len(), b.len()), |n| (n, in_a[n].unwrap_or(0), in_b[n].unwrap_or(0)));
        out += &pick(Some(&o[i..ei].concat()), &a[j..ej].concat(), &b[k..ek].concat())?;
        let Some(n) = next else { return Some(out) };
        out += o[n];
        (i, j, k) = (n + 1, ej + 1, ek + 1);
    }
}

/// An id that the same words come to everywhere.
pub(crate) fn id_of(words: &str) -> String {
    let hash = |mut h: u64| {
        for b in words.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h ^ h >> 29
    };
    let (x, y) = (hash(0xcbf2_9ce4_8422_2325), hash(0x9e37_79b9_7f4a_7c15));
    format!("{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}", x >> 32, x >> 16 & 0xffff, x & 0xfff, y >> 48 & 0xfff, y & 0xffff_ffff_ffff)
}

fn updated(r: &Row) -> Option<String> {
    org::drawer_value(&r.body, "UPDATED")
}

/// A row changed on both sides. The second is the text that lost its place, as a row of its own.
fn both(key: &str, base: Option<&Row>, a: &Row, b: &Row) -> (String, String, Option<(String, Row)>) {
    if is_file(key) {
        // A file's first lines: the title and what is above the first heading.
        let body = pick(base.map(|r| &r.body), &a.body, &b.body).or_else(|| lines_of_both(base.map_or("", |r| &r.body), &a.body, &b.body));
        return (String::new(), body.unwrap_or_else(|| a.body.clone().max(b.body.clone())), None);
    }
    // A line that stands for another node says that node's name, as each side last knew it.
    let stands = |r: &Row| r.body.trim().is_empty() && org::sole_link(r.head.trim()).is_some();
    if stands(a) && stands(b) {
        let new = pick(base.map(|r| &r.head), &a.head, &b.head).unwrap_or_else(|| a.head.clone().max(b.head.clone()));
        return (new, a.body.clone(), None);
    }
    let says = |r: &Row| org::read_heading(r.head.trim_end_matches(['\n', '\r']));
    let (sa, sb, so) = (says(a), says(b), base.map(says));
    let (ca, cb, co) = (cut(&a.body), cut(&b.body), base.map(|r| cut(&r.body)));
    // The later one stays in place where only one can.
    let first = (updated(a), &sa.0, &ca.rest) >= (updated(b), &sb.0, &cb.rest);
    let mut lost = false;
    let text = pick_text(so.as_ref().map(|s| &s.0), &sa.0, &sb.0, first).unwrap_or_else(|| {
        lost = true;
        if first { sa.0.clone() } else { sb.0.clone() }
    });
    let old = so.as_ref();
    let task = pick(old.map(|s| &s.1), &sa.1, &sb.1).unwrap_or(if first { sa.1 } else { sb.1 });
    let was = |t: &String| old.is_some_and(|s| s.2.contains(t));
    let mut tags: Vec<String> = sa.2.iter().filter(|t| sb.2.contains(t) || !was(t)).cloned().collect();
    tags.extend(sb.2.iter().filter(|t| !sa.2.contains(t) && !was(t)).cloned());
    let whole = (text, task, tags);
    let head = if whole == sa { a.head.clone() } else if whole == sb { b.head.clone() } else { org::write_heading(&whole.0, whole.1, &whole.2) };

    let none = String::new();
    let mut body = pick(co.as_ref().map(|c| &c.planning), &ca.planning, &cb.planning).unwrap_or(if first { ca.planning.clone() } else { cb.planning.clone() });
    let of = |c: &Cut, k: &str| c.drawer.iter().find(|d| d.0 == k).map_or(String::new(), |d| d.1.clone());
    let mut keys: Vec<&String> = ca.drawer.iter().map(|d| &d.0).collect();
    keys.extend(cb.drawer.iter().map(|d| &d.0).filter(|k| !ca.drawer.iter().any(|d| d.0 == **k)));
    let drawer: String = keys
        .into_iter()
        .map(|k| {
            let (x, y) = (of(&ca, k), of(&cb, k));
            let old = co.as_ref().map(|c| of(c, k));
            pick(old.as_ref(), &x, &y).unwrap_or_else(|| if k == "UPDATED" { x.max(y) } else if x.is_empty() || (!first && !y.is_empty()) { y } else { x })
        })
        .collect();
    if ca.has_drawer || cb.has_drawer {
        body += &format!(":PROPERTIES:\n{drawer}:END:\n");
    }
    let old = co.as_ref().map_or(&none, |c| &c.rest);
    body += &pick_text(co.as_ref().map(|c| &c.rest), &ca.rest, &cb.rest, first).or_else(|| lines_of_both(old, &ca.rest, &cb.rest)).unwrap_or_else(|| {
        lost = true;
        if first { ca.rest.clone() } else { cb.rest.clone() }
    });
    let copy = lost.then(|| {
        let (says, cut) = if first { (&sb, &cb) } else { (&sa, &ca) };
        let id = id_of(&format!("{key}\n{}\n{}", says.0, cut.rest));
        let kind = of(cut, "KIND");
        let row = Row { head: org::write_heading(&says.0, None, &[]), body: format!(":PROPERTIES:\n:ID: {id}\n{kind}:END:\n{}", cut.rest), gap: 0, up: String::new(), kids: vec![] };
        (id, row)
    });
    (head, body, copy)
}

/// A list's rows in the order both sides come to.
fn order(base: &[String], a: &[String], b: &[String], here: &HashSet<&String>) -> Vec<String> {
    let of = |l: &[String]| l.iter().filter(|k| here.contains(k)).cloned().collect::<Vec<_>>();
    let (a, b) = (of(a), of(b));
    let common = |x: &[String]| x.iter().filter(|k| base.contains(k)).cloned().collect::<Vec<_>>();
    let was: Vec<String> = base.iter().filter(|k| a.contains(k)).cloned().collect();
    // The side that put the old rows in another order leads.
    let (mut out, other) = if common(&a) == was { (b, a) } else { (a, b) };
    let mut after: Option<usize> = None;
    for k in other {
        if let Some(i) = out.iter().position(|o| *o == k) {
            after = Some(i);
            continue;
        }
        let at = after.map_or(0, |i| i + 1);
        out.insert(at, k);
        after = Some(at);
    }
    out
}

/// Makes one of the changes `ours` and `theirs` each made to `base`.
pub fn merge(base: &Texts, ours: &Texts, theirs: &Texts) -> Merged {
    // Whose side is whose must not matter, or two computers would never agree.
    let (a, b) = if ours <= theirs { (ours, theirs) } else { (theirs, ours) };
    let (o, a, b) = (read(base), read(a), read(b));
    let mut twice = 0;
    let mut out: BTreeMap<String, Row> = BTreeMap::new();
    let mut copies: Vec<(String, String, Row)> = vec![];
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    let later = |x: &Row, y: &Row| (updated(x), &x.up) >= (updated(y), &y.up);
    for key in keys {
        let old = o.get(key);
        let row = match (a.get(key), b.get(key)) {
            (Some(x), Some(y)) => {
                let up = pick(old.map(|r| &r.up), &x.up, &y.up).unwrap_or_else(|| if later(x, y) { x.up.clone() } else { y.up.clone() });
                let (head, body, copy) = if (&x.head, &x.body) == (&y.head, &y.body) || old.is_some_and(|r| (&r.head, &r.body) == (&y.head, &y.body)) {
                    (x.head.clone(), x.body.clone(), None)
                } else if old.is_some_and(|r| (&r.head, &r.body) == (&x.head, &x.body)) {
                    (y.head.clone(), y.body.clone(), None)
                } else {
                    both(key, old, x, y)
                };
                if let Some((id, row)) = copy {
                    twice += 1;
                    copies.push((key.clone(), id, row));
                }
                Row { head, body, gap: 0, up, kids: vec![] }
            }
            // On one side alone: new there, or taken away on the other. An edit outlives that.
            (Some(x), None) | (None, Some(x)) => {
                if old.is_some_and(|r| (&r.head, &r.body, &r.up) == (&x.head, &x.body, &x.up)) {
                    continue;
                }
                Row { gap: 0, kids: vec![], ..x.clone() }
            }
            (None, None) => continue,
        };
        out.insert(key.clone(), row);
    }
    // A row that stays needs what it stands under.
    let mut owed: Vec<String> = out.values().map(|r| r.up.clone()).collect();
    while let Some(k) = owed.pop() {
        if k.is_empty() || out.contains_key(&k) {
            continue;
        }
        if let Some(r) = a.get(&k).or(b.get(&k)).or(o.get(&k)) {
            owed.push(r.up.clone());
            out.insert(k, Row { gap: 0, kids: vec![], ..r.clone() });
        }
    }
    // Two rows each moved under the other hold on to nothing: they go back where they were.
    let all: Vec<String> = out.keys().cloned().collect();
    for start in &all {
        let (mut at, mut seen) = (start.clone(), vec![]);
        while !at.is_empty() && !seen.contains(&at) {
            seen.push(at.clone());
            at = out.get(&at).map_or(String::new(), |r| r.up.clone());
        }
        if !at.is_empty() {
            // Any one of them breaks the ring.
            let ring = &seen[seen.iter().position(|k| *k == at).unwrap_or(0)..];
            let first = ring.iter().min().cloned().unwrap_or_default();
            let mut top = first.clone();
            while let Some(r) = o.get(&top).or(a.get(&top)).filter(|r| !r.up.is_empty()) {
                top = r.up.clone();
            }
            let old = o.get(&first).map(|r| r.up.clone()).filter(|u| out.contains_key(u) && !ring.contains(u));
            let root = if out.contains_key(&top) && is_file(&top) { top } else { all.iter().find(|k| is_file(k)).cloned().unwrap_or_default() };
            if let Some(r) = out.get_mut(&first) {
                r.up = old.unwrap_or(root);
            }
        }
    }
    let mut under: HashMap<String, HashSet<&String>> = HashMap::new();
    for (k, r) in &out {
        under.entry(r.up.clone()).or_default().insert(k);
    }
    let kids = |s: &Side, k: &String| s.get(k).map(|r| r.kids.clone()).unwrap_or_default();
    let mut lists: HashMap<String, Vec<String>> = HashMap::new();
    for (k, here) in &under {
        let (x, y) = (kids(&a, k), kids(&b, k));
        let mut list = order(&kids(&o, k), &x, &y, here);
        let mut rest: Vec<String> = here.iter().filter(|h| !list.contains(h)).map(|h| (*h).clone()).collect();
        rest.sort();
        list.extend(rest);
        lists.insert(k.clone(), list);
    }
    // The stars as they were written, where a list is as one side has it.
    let mut gaps: HashMap<String, usize> = HashMap::new();
    for (k, list) in &lists {
        for s in [&a, &b] {
            if s.get(k).is_some_and(|r| r.kids == *list) {
                gaps.extend(list.iter().map(|c| (c.clone(), s[c].gap)));
            }
        }
    }
    drop(under);
    for (k, id, row) in copies {
        // The same words, kept beside it before.
        if out.contains_key(&id) {
            continue;
        }
        if let Some(list) = out.get(&k).and_then(|r| lists.get_mut(&r.up)) {
            let at = list.iter().position(|c| *c == k).map_or(list.len(), |i| i + 1);
            list.iter().for_each(|c| {
                gaps.remove(c);
            });
            list.insert(at, id.clone());
            out.insert(id, row);
        }
    }
    let mut texts = Texts::new();
    for k in out.keys().filter(|k| is_file(k)) {
        let mut text = String::new();
        let mut open = vec![(k, 0)];
        while let Some((k, level)) = open.pop() {
            let r = &out[k];
            if level > 0 {
                text.extend(std::iter::repeat_n('*', level));
                text.push_str(&r.head);
                if !r.head.ends_with('\n') {
                    text.push('\n');
                }
            }
            text.push_str(&r.body);
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            for c in lists.get(k).into_iter().flatten().rev() {
                open.push((c, level + 1 + gaps.get(c).copied().unwrap_or(0)));
            }
        }
        let path = &k[FILE.len()..];
        // A file that ended without a new line still does, when nothing else changed.
        let same = [ours, theirs].into_iter().filter_map(|t| t.get(path)).find(|t| t.trim_end_matches('\n') == text.trim_end_matches('\n'));
        texts.insert(path.to_string(), same.cloned().unwrap_or(text));
    }
    Merged { texts, twice }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(stars: &str, text: &str, id: &str) -> String {
        format!("{stars} {text}\n:PROPERTIES:\n:ID: {id}\n:END:\n")
    }

    fn of(home: &str) -> Texts {
        Texts::from([("home.org".into(), format!("#+title: Home\n{home}"))])
    }

    fn merged(o: &str, a: &str, b: &str) -> (String, usize) {
        let m = merge(&of(o), &of(a), &of(b));
        assert_eq!(m, merge(&of(o), &of(b), &of(a)), "whose side is whose matters");
        (m.texts["home.org"].strip_prefix("#+title: Home\n").unwrap().to_string(), m.twice)
    }

    #[test]
    fn edits_in_different_rows_and_parts_are_both_kept() {
        let base = row("*", "Trip", "trip") + &row("**", "Boat", "boat") + &row("**", "Tent", "tent");
        let ours = base.replace("Boat", "Rowing boat");
        let theirs = base.replace("Tent", "TODO Tent  :gear:") + &row("**", "Stove", "stove");
        assert_eq!(merged(&base, &ours, &theirs), (row("*", "Trip", "trip") + &row("**", "Rowing boat", "boat") + &row("**", "TODO Tent  :gear:", "tent") + &row("**", "Stove", "stove"), 0));
        // One row: its text here, its field and its tag there.
        let ours = base.replace("Boat", "Rowing boat  :a:");
        let theirs = base.replace("Boat", "Boat  :b:").replace(":ID: boat\n", ":ID: boat\n:length: 4 m\n");
        let (text, twice) = merged(&base, &ours, &theirs);
        assert!(text.contains("** Rowing boat  :a:b:\n:PROPERTIES:\n:ID: boat\n:length: 4 m\n:END:\n") || text.contains("** Rowing boat  :b:a:\n:PROPERTIES:\n:ID: boat\n:length: 4 m\n:END:\n"), "{text}");
        assert_eq!(twice, 0);
    }

    #[test]
    fn a_text_changed_twice_is_kept_twice() {
        let base = row("*", "Trip", "trip") + &row("*", "Tent", "tent");
        let (text, twice) = merged(&base, &base.replace("Trip", "Trip to the coast"), &base.replace("Trip", "Trip north"));
        assert_eq!(twice, 1);
        assert!(text.starts_with(&row("*", "Trip to the coast", "trip")), "{text}");
        assert!(text.contains("* Trip north\n") && text.ends_with(&row("*", "Tent", "tent")), "{text}");
        // The later edit stays in place.
        let at = |t: &str, n: u8| base.replace("* Trip\n:PROPERTIES:\n", &format!("* {t}\n:PROPERTIES:\n:UPDATED: [2026-12-26 Sat 03:{n:02}]\n"));
        assert!(merged(&base, &at("Trip to the coast", 1), &at("Trip north", 2)).0.starts_with("* Trip north\n"));
    }

    #[test]
    fn a_links_label_is_no_change_of_a_text() {
        let base = row("*", "See [[id:x][Boat]] soon", "trip");
        let named = base.replace("[Boat]", "[Canoe]");
        assert_eq!(merged(&base, &named, &base.replace("soon", "today")), (base.replace("soon", "today"), 0));
        assert_eq!(merged(&base, &named, &base.replace("[Boat]", "[Kayak]")).1, 0);
        assert_eq!(unlabeled("a [[id:x][B]] [[id:y]] [[id:z][C]"), "a [[id:x]] [[id:y]] [[id:z][C]");
    }

    #[test]
    fn a_row_moved_here_and_edited_there_is_both() {
        let base = row("*", "Trip", "trip") + &row("**", "Boat", "boat") + &row("*", "Other", "other");
        let moved = row("*", "Trip", "trip") + &row("*", "Other", "other") + &row("**", "Boat", "boat");
        let edited = base.replace("Boat", "Canoe");
        assert_eq!(merged(&base, &moved, &edited).0, moved.replace("Boat", "Canoe"));
        // Deleted here and edited there: the edit stays, and what it stands under.
        let gone = row("*", "Other", "other");
        assert_eq!(merged(&base, &gone, &edited).0, edited);
        assert_eq!(merged(&base, &gone, &base).0, gone);
        // Each moved under the other: neither is lost.
        let two = row("*", "A", "a") + &row("*", "B", "b");
        let (text, _) = merged(&two, &(row("*", "A", "a") + &row("**", "B", "b")), &(row("*", "B", "b") + &row("**", "A", "a")));
        assert!(text.contains(":ID: a\n") && text.contains(":ID: b\n"), "{text}");
    }

    #[test]
    fn a_notes_lines_are_merged_where_they_dont_meet() {
        let base = row("*", "Trip", "trip") + "one\ntwo\nthree\nfour\n";
        assert_eq!(merged(&base, &base.replace("one", "ONE"), &base.replace("four", "FOUR\nfive")).0, base.replace("one", "ONE").replace("four", "FOUR\nfive"));
        let (text, twice) = merged(&base, &base.replace("two", "2"), &base.replace("two", "II"));
        assert_eq!(twice, 1);
        assert!(text.contains("one\n2\nthree") && text.contains("one\nII\nthree"));
    }
}
