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
fn a_change_made_outside_is_never_written_over() {
    let (dir, mut ws) = corpus("corpus");
    let home = dir.path().join("home.org");
    let theirs = format!("{}* From Emacs\n", std::fs::read_to_string(&home).unwrap());
    std::fs::write(&home, &theirs).unwrap();
    assert!(ws.changed_outside());
    let row = named(&ws, "A new row");
    ws.set_text(row, "Edited here");
    let saved = ws.save().unwrap();
    assert!(saved.written.is_empty());
    let (path, aside) = &saved.conflicts[0];
    assert_eq!(path, "home.org");
    assert_eq!(std::fs::read_to_string(&home).unwrap(), theirs);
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

#[test]
fn any_edits_read_back_as_the_same_outline_and_undo_to_the_same_bytes() {
    const TEXTS: [&str; 9] = ["", "plain", "* starred", "TODO not yet", "  spaced  ", "ends :tag:", "[[id:n1][x]]", ":PROPERTIES:", "é 👩‍👩‍👧 ]]"];
    for seed in 1..=120u64 {
        let (dir, mut ws) = corpus(if seed % 2 == 0 { "odd" } else { "corpus" });
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let original = ws.texts();
        for n in 0..40 {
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
