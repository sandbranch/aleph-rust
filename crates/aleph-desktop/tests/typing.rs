//! The outliner driven as a person drives it: real key and pointer events into
//! the whole app, and what they leave in the files.

use aleph_core::{Workspace, dates};
use aleph_desktop::app::{Aleph, Page, Part};
use eframe::egui::{self, Event, ImeEvent, Key as K, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable};

const HOME: &str = "#+title: Home\n* One\n:PROPERTIES:\n:ID: one\n:END:\n* Met [[id:ana][Ana]] today\n:PROPERTIES:\n:ID: met\n:END:\n* Three\n:PROPERTIES:\n:ID: three\n:END:\n** Under three\n:PROPERTIES:\n:ID: under\n:END:\n* Ana\n:PROPERTIES:\n:ID: ana\n:END:\n";

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

struct App {
    h: Harness<'static, Aleph>,
    dir: tempfile::TempDir,
}

impl App {
    fn new(home: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("home.org"), home).unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        let mut h = Harness::builder()
            .with_size([1000.0, 700.0])
            .with_os(egui::os::OperatingSystem::Nix)
            .build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
        h.run_steps(3);
        Self { h, dir }
    }

    /// Puts the caret in the row that reads `text`, at an atom.
    fn at(&mut self, text: &str, caret: usize) -> &mut Self {
        let app = self.h.state_mut();
        let row = app.rows.iter().find(|r| app.ws.title(r.key) == text).unwrap_or_else(|| panic!("no row {text}")).clone();
        app.edit_row(&row, Part::Text, caret);
        self.h.run_steps(2);
        self
    }

    fn key(&mut self, m: Modifiers, k: K) -> &mut Self {
        self.h.key_press_modifiers(m, k);
        self.h.run_steps(2);
        self
    }

    fn press(&mut self, k: K) -> &mut Self {
        self.key(Modifiers::NONE, k)
    }

    fn text(&mut self, t: &str) -> &mut Self {
        for c in t.chars() {
            self.h.event(Event::Text(c.into()));
            self.h.run_steps(1);
        }
        self
    }

    fn line(&self) -> (String, usize) {
        let e = self.h.state().edit.as_ref().expect("a row is being edited");
        (e.line.raw(), e.line.caret)
    }

    fn file(&mut self, path: &str) -> String {
        self.h.state_mut().save();
        std::fs::read_to_string(self.dir.path().join(path)).unwrap()
    }

    /// The outline as the saved files hold it, a level a tab.
    fn saved(&mut self) -> String {
        self.h.state_mut().save();
        let ws = Workspace::open(self.dir.path()).unwrap();
        ws.subtree(ws.home())
            .into_iter()
            .skip(1)
            .map(|k| format!("{}{}\n", "\t".repeat(ws.level_of(k) - 1), ws.block(k).content))
            .collect()
    }
}

#[test]
fn the_caret_walks_past_a_link_and_typing_lands_where_it_stands() {
    let mut a = App::new(HOME);
    a.at("Met Ana today", 4).press(K::ArrowRight);
    assert_eq!(a.line().1, 5);
    a.text("!").press(K::ArrowLeft).press(K::ArrowLeft).text("dear ");
    assert_eq!(a.line().0, "Met dear [[id:ana][Ana]]! today");
    a.press(K::ArrowRight).press(K::Backspace);
    assert_eq!(a.line().0, "Met dear ! today", "a link goes whole");
    a.key(CTRL, K::Z);
    assert!(a.saved().contains("[[id:ana][Ana]]"));
}

#[test]
fn enter_tab_and_backspace_shape_the_outline() {
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter).text("Two").press(K::Tab).press(K::Enter).text("Two and a half").key(Modifiers::SHIFT, K::Tab);
    let saved = a.saved();
    assert!(saved.starts_with("One\n\tTwo\nTwo and a half\nMet"), "{saved}");
    assert_eq!(a.line(), ("Two and a half".into(), 14), "the caret stays through a move");
    a.press(K::Home).press(K::Backspace);
    assert_eq!(a.line(), ("TwoTwo and a half".into(), 3));
    a.press(K::Enter);
    let saved = a.saved();
    assert!(saved.starts_with("One\n\tTwo\n\tTwo and a half\nMet"), "{saved}");
    for _ in 0..12 {
        a.key(CTRL, K::Z);
    }
    assert_eq!(a.file("home.org"), HOME, "undone to the last byte");
}

#[test]
fn up_and_down_keep_their_column() {
    let long = "wide words ".repeat(20);
    let mut a = App::new(&format!("* {}\n* ab\n* Another line that is longer\n", long.trim()));
    a.at("Another line that is longer", 12).press(K::ArrowUp);
    assert_eq!(a.line(), ("ab".into(), 2));
    a.press(K::ArrowUp);
    let (text, caret) = a.line();
    assert!(text.starts_with("wide") && caret > 100, "enters the wrapped row by its last line, at {caret}");
    a.press(K::ArrowDown).press(K::ArrowDown);
    let (_, caret) = a.line();
    assert!((11..=13).contains(&caret), "back to the column it left, at {caret}");
}

#[test]
fn a_task_a_tag_a_note_and_a_link_are_typed() {
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter).text("[] Call @An");
    assert_eq!(a.line().0, "Call @An");
    a.press(K::Enter).text(" #urgent").press(K::Enter);
    a.key(Modifiers::ALT, K::Enter).text("before noon").press(K::Enter).text("or after").press(K::Escape);
    a.press(K::Escape);
    a.h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Call Ana").click();
    a.h.run_steps(3);
    // A tagged node lives in the Library, and a line names it where it was made.
    let file = a.file(&dates::today().format("library/%Y-%m.org").to_string());
    assert!(file.contains("* DONE Call [[id:ana][Ana]]  :urgent:\n:PROPERTIES:\n:ID: "), "{file}");
    assert!(file.ends_with(":END:\nbefore noon\nor after\n"), "{file}");
    assert!(a.file("home.org").contains("][Call Ana]]\n* Met"));
}

#[test]
fn backspace_takes_an_empty_tasks_box_and_then_the_row() {
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter).text("[] ").press(K::Backspace);
    assert!(a.h.state().ws.block(a.h.state().edit.as_ref().unwrap().row.node).task.is_none());
    a.press(K::Backspace);
    assert_eq!(a.line(), ("One".into(), 3));
}

#[test]
fn a_name_no_node_has_makes_a_page_and_a_day_makes_a_day() {
    let mut a = App::new(HOME);
    a.at("One", 3).text(" @Boathouse").press(K::Enter).text(" @today").press(K::Enter);
    let month = dates::today().format("%Y-%m").to_string();
    assert!(a.file(&format!("library/{month}.org")).contains("* Boathouse\n:PROPERTIES:\n:ID: "));
    assert!(a.file(&format!("calendar/{month}.org")).contains(&format!("* {}\n", dates::day_heading(dates::today()))));
    assert!(a.file("home.org").contains("* One [[id:"));
}

#[test]
fn an_input_method_composes_beside_a_link() {
    let mut a = App::new(HOME);
    a.at("Met Ana today", 5);
    a.h.event(Event::Ime(ImeEvent::Preedit { text: "にほ".into(), active_range_chars: None }));
    a.h.run_steps(2);
    assert_eq!(a.line().0, "Met [[id:ana][Ana]] today", "not in the text until it is chosen");
    a.h.event(Event::Ime(ImeEvent::Commit("日本".into())));
    a.h.run_steps(2);
    assert_eq!(a.line(), ("Met [[id:ana][Ana]]日本 today".into(), 7));
}

#[test]
fn pasted_lines_become_rows() {
    let mut a = App::new("* One\n");
    a.at("One", 3).press(K::Enter);
    a.h.event(Event::Paste("- Hull\n  - Keel\n    - Bolts\n  - Ribs\n- Sail\n".into()));
    a.h.run_steps(2);
    assert_eq!(a.saved(), "One\nHull\n\tKeel\n\t\tBolts\n\tRibs\nSail\n");
}

#[test]
fn the_pointer_edits_folds_and_follows() {
    let mut a = App::new(HOME);
    a.h.get_by_label("Bullet of Three").click();
    a.h.run_steps(3);
    a.h.get_by_label("Under three").click();
    a.h.run_steps(3);
    assert_eq!(a.line().0, "Under three");
    // Just inside the left of "Ana" in "Met Ana today".
    let link = a.h.get_by_label("Met Ana today").rect().left_center() + vec2(44.0, 0.0);
    a.h.hover_at(link);
    a.h.run_steps(2);
    a.h.drag_at(link);
    a.h.run_steps(1);
    a.h.drop_at(link);
    a.h.run_steps(3);
    let ana = a.h.state().ws.find("ana").unwrap();
    assert_eq!(a.h.state().page, Page::Node(ana));
    assert!(a.h.query_by_label("Met Ana today").is_some(), "Ana's page lists what mentions her");
    a.key(CTRL, K::OpenBracket);
    let home = a.h.state().ws.home();
    assert_eq!(a.h.state().page, Page::Node(home));
}

#[test]
fn an_edit_made_in_another_program_shows_here() {
    let mut a = App::new(HOME);
    a.at("Three", 2);
    std::fs::write(a.dir.path().join("home.org"), format!("{HOME}* From Emacs\n")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    a.h.run_steps(4);
    assert!(a.h.query_by_label("From Emacs").is_some());
    assert_eq!(a.line(), ("Three".into(), 2), "the caret stays where it was");
}
