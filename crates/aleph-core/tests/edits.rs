//! Edits: what they write, that they undo, and that no outside change is lost.

use aleph_core::Workspace;
use aleph_core::doc::Key;
use aleph_core::org::Task;
use std::path::Path;

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let at = to.join(e.file_name());
        if e.path().is_dir() { copy(&e.path(), &at) } else { std::fs::copy(e.path(), at).map(|_| ()).unwrap() }
    }
}

fn corpus(name: &str) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name), dir.path());
    let ws = Workspace::open(dir.path()).unwrap();
    (dir, ws)
}

fn named(ws: &Workspace, text: &str) -> Key {
    ws.keys().find(|k| ws.block(*k).content == text).unwrap_or_else(|| panic!("no row {text}"))
}

/// The outline as lines: each heading's level, text and note.
fn shape(ws: &Workspace) -> Vec<String> {
    let mut roots = ws.roots();
    roots.sort();
    roots
        .iter()
        .filter(|(_, r)| !ws.node(*r).children.is_empty())
        .flat_map(|(p, r)| ws.subtree(*r).into_iter().skip(1).map(move |k| (p, k)))
        .map(|(p, k)| {
            let b = ws.block(k);
            format!("{p} {} {:?} {:?} {:?} {:?} {:?}", ws.level_of(k), b.task, b.content, b.tags, b.id, b.note)
        })
        .collect()
}

#[test]
fn an_edit_changes_its_own_lines_only() {
    let (dir, mut ws) = corpus("corpus");
    let before = std::fs::read_to_string(dir.path().join("home.org")).unwrap();
    let row = named(&ws, "Typed in Emacs, no drawer");
    ws.set_text(row, "Typed in Rust, no drawer");
    let saved = ws.save().unwrap();
    assert_eq!(saved.written, ["home.org"]);
    let after = std::fs::read_to_string(dir.path().join("home.org")).unwrap();
    assert_eq!(after, before.replace("Typed in Emacs, no drawer", "Typed in Rust, no drawer"));
    assert!(!ws.is_dirty() && !ws.changed_outside());
}

#[test]
fn a_row_moves_between_files_with_all_under_it() {
    let (_dir, mut ws) = corpus("corpus");
    let row = named(&ws, "Typed in Emacs, no drawer");
    let friday = named(&ws, "2026-10-02 Friday");
    assert!(ws.move_to(row, friday, 0));
    ws.commit(None);
    let texts = ws.texts();
    assert!(!texts["home.org"].contains("Typed in Emacs"));
    assert!(texts["calendar/2026-10.org"].contains("** Typed in Emacs, no drawer\n*** and its child, no drawer either\n"));
    assert!(!ws.move_to(friday, row, 0), "a row can't go inside itself");
    let saved = ws.save().unwrap();
    assert_eq!(saved.written, ["calendar/2026-10.org", "home.org"]);
}

#[test]
fn mentions_and_tags_follow_an_edit() {
    let (_dir, mut ws) = corpus("corpus");
    let ana = ws.find("fd000000-0000-4000-a000-000000000004").unwrap();
    let before = ws.mentions(ana).len();
    let row = named(&ws, "A new row");
    let link = ws.link_to(ana);
    ws.set_text(row, &format!("A new row with {link}"));
    ws.set_tags(row, &["quiet_tag".into()]);
    ws.commit(None);
    assert_eq!(ws.mentions(ana).len(), before + 1);
    assert_eq!(ws.tagged("quiet_tag"), [row]);
    ws.undo();
    assert_eq!(ws.mentions(ana).len(), before);
    assert!(ws.tagged("quiet_tag").is_empty());
}

#[test]
fn a_day_takes_its_place_in_its_month() {
    let (dir, mut ws) = corpus("corpus");
    let date = |s: &str| s.parse().unwrap();
    let day = ws.ensure_day(date("2026-10-15"));
    ws.insert(day, 0, "In the middle");
    let new = ws.ensure_day(date("2031-02-03"));
    ws.insert(new, 0, "In a new month");
    ws.save().unwrap();
    let october = std::fs::read_to_string(dir.path().join("calendar/2026-10.org")).unwrap();
    let at = |s: &str| october.find(s).unwrap_or_else(|| panic!("{s}"));
    assert!(at("* 2026-10-02 Friday") < at("* 2026-10-15 Thursday") && at("* 2026-10-15 Thursday") < at("* 2026-10-28 Wednesday"));
    let february = std::fs::read_to_string(dir.path().join("calendar/2031-02.org")).unwrap();
    assert!(february.starts_with(":PROPERTIES:\n:ID: 00000000-0000-0000-0003-000020310200\n:END:\n#+title: 2031-02 February\n* 2031-02-03 Monday\n"));
}

#[test]
fn a_change_made_outside_and_one_made_here_are_both_kept() {
    let (dir, mut ws) = corpus("corpus");
    let home = dir.path().join("home.org");
    let before = std::fs::read_to_string(&home).unwrap();
    let mark = format!("# Written by Aleph: {}\n", "0123456789".repeat(4));
    std::fs::write(&home, format!("{before}* From Emacs\n{mark}")).unwrap();
    assert!(ws.changed_outside());
    let row = named(&ws, "A new row");
    ws.set_text(row, "Edited here");
    ws.commit(None);
    // Undone and done again, what the disk held is still known.
    ws.undo();
    ws.redo();
    let saved = ws.save().unwrap();
    assert_eq!((saved.merged, saved.conflicts), (vec!["home.org".to_string()], vec![]));
    let text = std::fs::read_to_string(&home).unwrap();
    assert!(text.contains("Edited here") && !text.contains("A new row\n") && text.ends_with(&format!("* From Emacs\n{mark}")), "{text}");
    // A row taken to another file here, and written in there.
    let mut ws = Workspace::open(dir.path()).unwrap();
    let row = named(&ws, "Edited here");
    let day = ws.ensure_day("2026-10-15".parse().unwrap());
    ws.ensure_id(row);
    ws.save().unwrap();
    std::fs::write(&home, std::fs::read_to_string(&home).unwrap().replace("Edited here", "Edited there")).unwrap();
    assert!(ws.move_to(row, day, 0));
    ws.commit(None);
    assert!(ws.save().unwrap().conflicts.is_empty());
    assert!(!std::fs::read_to_string(&home).unwrap().contains("Edited"));
    assert!(std::fs::read_to_string(dir.path().join("calendar/2026-10.org")).unwrap().contains("** Edited there\n"));
}

#[test]
fn a_file_that_cant_be_read_is_never_written_over() {
    let (dir, mut ws) = corpus("corpus");
    let home = dir.path().join("home.org");
    std::fs::write(&home, b"* Not text: \xff\xfe\n").unwrap();
    ws.set_text(named(&ws, "A new row"), "Edited here");
    let saved = ws.save().unwrap();
    assert!(saved.written.is_empty());
    let (path, aside) = &saved.conflicts[0];
    assert_eq!(path, "home.org");
    assert_eq!(std::fs::read(&home).unwrap(), b"* Not text: \xff\xfe\n");
    assert!(std::fs::read_to_string(dir.path().join(aside)).unwrap().contains("Edited here"));
}

#[test]
fn a_mark_stays_the_files_last_line() {
    let dir = tempfile::tempdir().unwrap();
    let mark = format!("# Written by Aleph: {}\n", "0123456789".repeat(4));
    std::fs::write(dir.path().join("home.org"), format!("#+title: Home\n* One\n{mark}")).unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    assert_eq!(ws.block(named(&ws, "One")).note, "");
    let home = ws.home();
    ws.insert(home, 9, "Two");
    ws.save().unwrap();
    let text = std::fs::read_to_string(dir.path().join("home.org")).unwrap();
    assert!(text.contains("* Two\n:PROPERTIES:") && text.ends_with(&format!(":END:\n{mark}")));
}

#[test]
fn a_sync_services_copies_are_merged_in() {
    use aleph_core::doc::copied_from;
    for (copy, of) in [
        ("home (conflicted copy 2026-12-26 031500).org", Some("home.org")),
        ("home (Somebody's conflicted copy 2026-12-26).org", Some("home.org")),
        ("library/2026-10.sync-conflict-20261226-031500-ABCDEFG.org", Some("library/2026-10.org")),
        ("home 2.org", Some("home.org")),
        ("home (aleph-rust 2026-12-26 031500).org", Some("home.org")),
        ("shopping list.org", None),
        ("shopping (old).org", None),
        ("home.org", None),
    ] {
        assert_eq!(copied_from(copy).as_deref(), of, "{copy}");
    }
    let row = |text: &str, id: &str| format!("* {text}\n:PROPERTIES:\n:ID: {id}\n:END:\n");
    let dir = tempfile::tempdir().unwrap();
    let put = |name: &str, text: String| std::fs::write(dir.path().join(name), text).unwrap();
    put("home.org", row("One", "one") + &row("Two, here", "two") + &row("Only here", "here"));
    put("home 2.org", row("One", "one") + &row("Two, there", "two") + &row("Only there", "there"));
    let mut ws = Workspace::open(dir.path()).unwrap();
    assert_eq!(ws.copies(), [("home 2.org".to_string(), "home.org".to_string())]);
    let done = ws.merge_copies().unwrap();
    assert_eq!((done.merged, done.written, done.twice), (vec!["home 2.org".to_string()], vec!["home.org".to_string()], 1));
    let ws = Workspace::open(dir.path()).unwrap();
    let mut rows: Vec<String> = ws.rows(ws.home()).map(|k| ws.title(k)).collect();
    rows.sort();
    assert_eq!(rows, ["One", "Only here", "Only there", "Two, here", "Two, there"]);
}

/// A link's label is the name of the node it is to, and is no text of the row's own.
fn no_labels(text: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split("[[id:").enumerate() {
        if i > 0 {
            out.push_str("[[id:");
        }
        match (i > 0).then(|| part.find("][").zip(part.find("]]"))).flatten() {
            Some((label, end)) if label < end => {
                out.push_str(&part[..label]);
                out.push_str(&part[end..]);
            }
            _ => out.push_str(part),
        }
    }
    out
}

/// A small generator, seeded, so a failure names the run that made it.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const TEXTS: [&str; 9] = ["", "plain", "* starred", "TODO not yet", "  spaced  ", "ends :tag:", "[[id:n1][x]]", ":PROPERTIES:", "é 👩‍👩‍👧 ]]"];

fn edit(ws: &mut Workspace, dice: &mut Dice, times: usize) {
    for n in 0..times {
        let rows: Vec<Key> = ws.keys().filter(|k| !ws.is_file(*k)).collect();
        if rows.is_empty() {
            break;
        }
        let row = rows[dice.roll(rows.len())];
        let other = rows[dice.roll(rows.len())];
        let text = TEXTS[dice.roll(TEXTS.len())];
        match dice.roll(11) {
            0 => ws.set_text(row, text),
            1 => ws.set_note(row, ["", "a note", "* star\n:PROPERTIES:\nend", "CLOSED: [x]\n\n,* a"][dice.roll(4)]),
            2 => ws.set_task(row, [None, Some(Task::Todo), Some(Task::Done)][dice.roll(3)]),
            3 => ws.set_tags(row, &[vec![], vec!["a".to_string(), "b_c".to_string()]][dice.roll(2)]),
            4 => drop(ws.insert(other, dice.roll(4), text)),
            5 | 6 => drop(ws.move_to(row, other, dice.roll(5))),
            7 if n % 4 == 0 => ws.remove(row),
            8 if row != other && ws.can_join(other, row) && !ws.path_to(other).contains(&row) => ws.join(other, row),
            9 => drop(ws.split(row, row, "left", "right", dice.roll(2) == 0)),
            10 => drop(ws.link_to(row)),
            _ => {}
        }
        ws.commit((dice.roll(3) == 0).then_some(row));
    }
}

#[test]
fn any_edits_read_back_as_the_same_outline_and_undo_to_the_same_bytes() {
    for seed in 1..=120u64 {
        let (dir, mut ws) = corpus(if seed % 2 == 0 { "odd" } else { "corpus" });
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let original = ws.texts();
        edit(&mut ws, &mut dice, 40);
        let edited = ws.texts();
        assert_ne!(edited, original, "seed {seed} edited nothing");
        let ours = shape(&ws);
        ws.save().unwrap();
        let again = Workspace::open(dir.path()).unwrap();
        assert_eq!(shape(&again), ours, "seed {seed}");
        let mut undone = 0;
        while ws.undo().is_some() || undone < 60 {
            undone += 1;
        }
        assert_eq!(ws.texts(), original, "undo, seed {seed}");
        let mut redone = 0;
        while ws.redo().is_some() || redone < 60 {
            redone += 1;
        }
        assert_eq!(ws.texts(), edited, "redo, seed {seed}");
    }
}

/// Two sides edit at random: whoever merges them comes to the same files,
/// which read back, and nothing either side wrote is lost.
#[test]
fn any_two_sides_come_to_one_and_lose_nothing() {
    use aleph_core::merge::merge;
    for seed in 1..=300u64 {
        let (_dir, mut ws) = corpus(if seed % 2 == 0 { "odd" } else { "corpus" });
        let base = ws.texts();
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        edit(&mut ws, &mut dice, 12);
        let a = ws.texts();
        let mut ws = Workspace::of_texts(&ws.dir, &base);
        edit(&mut ws, &mut dice, 12);
        let b = ws.texts();
        let m = merge(&base, &a, &b);
        assert_eq!(m, merge(&base, &b, &a), "seed {seed}: two computers disagree");
        assert_eq!(merge(&base, &a, &base).texts, a, "seed {seed}: one side alone");
        assert_eq!(merge(&base, &b, &b).texts, b, "seed {seed}: the same on both");
        let open = |t| Workspace::of_texts(&ws.dir, t);
        let (o, a, b, m) = (open(&base), open(&a), open(&b), open(&m.texts));
        assert_eq!(open(&m.texts()).texts(), m.texts(), "seed {seed}");
        let says = |w: &Workspace, k: Key| (no_labels(w.block(k).content.trim()), no_labels(&w.block(k).note));
        let all: Vec<_> = m.keys().map(|k| says(&m, k)).collect();
        for side in [&a, &b] {
            for k in side.keys().filter(|k| !side.is_file(*k)) {
                let said = says(side, k);
                let was = side.id(k).and_then(|id| o.find(id)).map(|k| says(&o, k));
                // A first word in capitals or a last one between colons reads as a keyword or a tag once the other side changed those.
                let text = all.iter().any(|x| x.0 == said.0) || said.0.ends_with(':') || said.0.starts_with("TODO ");
                let note = all.iter().any(|x| x.1.contains(&said.1));
                // An id a program copied is no name either.
                let once = |w: &Workspace| w.keys().filter(|x| w.id(*x) == side.id(k)).count() < 2;
                if side.id(k).is_some() && once(side) && once(&o) {
                    // What this side changed of it. The rest is the other's to change.
                    assert!(text || was.as_ref().is_some_and(|w| w.0 == said.0), "seed {seed}: {said:?} is gone");
                    let had = was.map(|w| w.1).unwrap_or_default();
                    for line in said.1.lines().filter(|l| !had.lines().any(|h| h == *l)) {
                        assert!(all.iter().any(|x| x.1.contains(line) || x.0.contains(line)), "seed {seed}: {line:?} is gone from the note of {said:?}");
                    }
                } else if !o.keys().any(|k| says(&o, k) == said) {
                    // With no id it is only known by its place among those that say the same.
                    assert!(text || (note && !said.1.is_empty()), "seed {seed}: {said:?} is gone");
                }
            }
        }
    }
}

#[test]
fn a_word_across_the_edge_of_a_link_is_found() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), "* un[[https://example.org][link]]ed\n* linked\n").unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let found = |q: &str| aleph_core::search::find(&ws, q, 9).len();
    assert_eq!((found("unlinked"), found("linked"), found("unlinks")), (1, 2, 0));
}

#[test]
fn a_year_and_a_month_carry_the_tag_settings_gives_them_and_keep_what_is_filled_in() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), "#+title: Home\n").unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    let field = ws.ensure_field("Aim", "text");
    let tag = ws.ensure_tag("period");
    let id = ws.ensure_id(tag);
    let day = ws.ensure_day("2026-10-15".parse().unwrap());
    ws.settings.set_calendar_tag("year", Some(&id)).unwrap();
    ws.settings.set_calendar_tag("month", Some(&id)).unwrap();
    let (year, month) = (ws.ensure_year(2026), ws.ensure_month("2026-10-01".parse().unwrap()));
    assert!(ws.carried(year).eq(["period"]) && ws.carried(month).eq(["period"]) && ws.carried(day).next().is_none());
    assert_eq!(ws.tagged("period").len(), 2);
    ws.save().unwrap();
    assert!(!dir.path().join("calendar/2026.org").exists(), "a year that says nothing has no file");
    ws.set_field(year, &field, &["Sail more".into()]);
    ws.save().unwrap();
    let text = std::fs::read_to_string(dir.path().join("calendar/2026.org")).unwrap();
    assert!(text.starts_with(":PROPERTIES:\n:ID: 00000000-0000-0000-0003-000020260000\n") && text.contains("Sail more") && !text.contains("period"), "{text}");
    let again = Workspace::open(dir.path()).unwrap();
    let year = again.root("calendar/2026.org").unwrap();
    assert_eq!(again.fields(year)[0].values, ["Sail more"]);
}
