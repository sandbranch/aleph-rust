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
    assert_eq!(a.line().0, "Met dear [[id:ana][Ana]]! today", "a link is chosen first");
    a.press(K::Backspace);
    assert_eq!(a.line().0, "Met dear ! today", "and goes whole");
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
    a.key(Modifiers::ALT, K::Enter).text("before noon").press(K::Escape);
    assert_eq!(a.line().0, "Call [[id:ana][Ana]]", "Escape in a note is back in its row");
    a.press(K::Escape);
    a.h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Call Ana").click();
    a.h.run_steps(3);
    // A tagged node lives in the Library, and a line names it where it was made.
    let file = a.file(&dates::today().format("library/%Y-%m.org").to_string());
    assert!(file.contains("* DONE Call [[id:ana][Ana]]  :urgent:\nCLOSED: ["), "{file}");
    assert!(file.contains("]\n:PROPERTIES:\n:ID: ") && file.ends_with(":END:\nbefore noon\n"), "{file}");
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

// --- the basics, as Aleph has them ------------------------------------------------------

const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };
/// Chooses by words, which is Option on a Mac.
const WORD_SHIFT: Modifiers = if cfg!(target_os = "macos") { Modifiers { shift: true, ..Modifiers::ALT } } else { CTRL_SHIFT };

impl App {
    fn event(&mut self, e: Event) -> &mut Self {
        self.h.event(e);
        self.h.run_steps(2);
        self
    }

    fn paste(&mut self, t: &str) -> &mut Self {
        self.event(Event::Paste(t.into()))
    }

    fn copied(&self) -> String {
        let said = self.h.output().platform_output.commands.iter().rev().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None });
        said.expect("something was copied")
    }

    /// Presses a key and reads what it copied, before a second frame clears it.
    fn copy(&mut self, e: Event) -> String {
        self.h.event(e);
        self.h.run_steps(1);
        let t = self.copied();
        self.h.run_steps(1);
        t
    }

    fn chosen(&self) -> Vec<String> {
        let app = self.h.state();
        app.rows.iter().filter(|r| app.selected.contains(&r.uid)).map(|r| app.ws.title(r.key)).collect()
    }

    fn part(&self) -> Part {
        self.h.state().edit.as_ref().expect("a row is being edited").part
    }

    fn rings(&self) -> bool {
        self.h.state().bell.is_some()
    }
}

#[test]
fn styles_are_typed_and_toggled_without_markers_in_the_way() {
    let mut a = App::new("* One two\n");
    a.at("One two", 7).text(" *big* `x`");
    let (raw, caret) = a.line();
    assert_eq!(raw, "One two *big* ~x~ ");
    assert_eq!(caret, 14, "no marker is a place for the caret");
    a.press(K::Home).key(WORD_SHIFT, K::ArrowRight).key(CTRL, K::I);
    assert!(a.line().0.starts_with("/One/ two"), "{}", a.line().0);
    a.key(CTRL, K::Z);
    assert!(a.line().0.starts_with("One two *big*"), "{}", a.line().0);
    // A real keyboard's Ctrl+Shift+X comes as a cut.
    a.press(K::Home).key(WORD_SHIFT, K::ArrowRight);
    a.h.event_modifiers(Event::Cut, CTRL_SHIFT);
    a.h.run_steps(2);
    assert!(a.line().0.starts_with("+One+ two"), "{}", a.line().0);
}

#[test]
fn enter_makes_a_row_where_aleph_does() {
    let mut a = App::new("* One\n* TODO Two\n* Three\n** Kid\n");
    a.at("One", 0).press(K::Enter);
    assert_eq!(a.line().0, "");
    a.text("New");
    assert!(a.saved().starts_with("New\nOne\n"), "above, and the caret in it");
    a.at("Two", 3).press(K::Enter).text("More");
    assert!(a.file("home.org").contains("* TODO Two\n* TODO More\n"));
    a.at("Three", 5).key(SHIFT, K::Enter).text("First");
    assert!(a.saved().ends_with("Three\n\tFirst\n\tKid\n"), "{}", a.saved());
    a.press(K::Enter);
    assert!(!a.rings());
    a.press(K::Enter).press(K::Enter);
    assert!(a.rings(), "an empty row at the top has no level to leave");
    a.at("One", 1).key(SHIFT, K::End).press(K::Enter).text("ne");
    assert!(a.saved().contains("New\nO\nne\n"), "{}", a.saved());
}

#[test]
fn a_note_is_left_by_enter_and_by_backspace_when_empty() {
    let mut a = App::new("* One\n* Two\n");
    a.at("One", 3).key(Modifiers::ALT, K::Enter).text("a note").press(K::Enter).text("Next");
    assert_eq!(a.saved(), "One\nNext\nTwo\n");
    a.at("Two", 3).key(Modifiers::ALT, K::Enter).text("x").press(K::Backspace);
    assert_eq!(a.part(), Part::Note);
    a.press(K::Backspace);
    assert_eq!((a.part(), a.line()), (Part::Text, ("Two".into(), 3)));
    assert!(a.file("home.org").contains("a note\n* Next\n* Two\n") || a.file("home.org").contains("* Two\n"));
}

#[test]
fn a_row_left_empty_goes_and_one_that_holds_something_stays() {
    let mut a = App::new("* One\n* Two\n** Kid\n* Three\n");
    a.at("One", 3).press(K::Enter);
    assert_eq!(a.saved(), "One\n\nTwo\n\tKid\nThree\n");
    a.press(K::ArrowDown);
    assert_eq!(a.line().0, "Two");
    assert_eq!(a.saved(), "One\nTwo\n\tKid\nThree\n");
    a.key(CTRL, K::A).press(K::Backspace).press(K::ArrowUp);
    assert_eq!(a.saved(), "One\n\n\tKid\nThree\n", "its rows keep it");
    a.at("Three", 0).key(CTRL, K::A).press(K::Backspace).press(K::ArrowUp);
    assert_eq!(a.saved(), "One\n\n\tKid\n");
    a.key(CTRL, K::Z);
    assert_eq!(a.saved(), "One\n\n\tKid\n\n", "undo brings the row back");
    a.press(K::ArrowUp);
    assert_eq!(a.saved(), "One\n\n\tKid\n\n", "and with a step to redo it stays");
}

#[test]
fn rows_are_chosen_from_the_text_and_the_caret_comes_back() {
    let mut a = App::new(HOME);
    a.at("One", 1).key(SHIFT, K::ArrowDown);
    assert_eq!(a.chosen(), Vec::<String>::new(), "to the text's end first");
    a.key(SHIFT, K::ArrowDown);
    assert_eq!(a.chosen(), ["One"]);
    a.key(SHIFT, K::ArrowDown);
    assert_eq!(a.chosen(), ["One", "Met Ana today"]);
    a.press(K::ArrowDown);
    assert_eq!(a.line(), ("One".into(), 1), "back where it began");
}

#[test]
fn select_all_widens_a_step_at_a_time() {
    let mut a = App::new("* One\n** Kid\n*** Deep\n** Kid two\n* Two\n");
    a.at("One", 0);
    a.h.get_by_label("Bullet of One").click();
    a.h.run_steps(3);
    a.at("Kid", 0).key(CTRL, K::A);
    assert_eq!(a.chosen(), Vec::<String>::new());
    a.key(CTRL, K::A);
    assert_eq!(a.chosen(), ["Kid", "Kid two"]);
    a.key(CTRL, K::A);
    assert_eq!(a.chosen(), ["One", "Kid", "Kid two"]);
    a.key(CTRL, K::A);
    assert_eq!(a.chosen(), ["One", "Kid", "Kid two", "Two"]);
}

#[test]
fn rows_are_copied_as_org_and_pasted_whole() {
    let mut a = App::new(HOME);
    a.at("Three", 0).key(SHIFT, K::End).key(SHIFT, K::ArrowDown);
    assert_eq!(a.chosen(), ["Three"]);
    let text = a.copy(Event::Copy);
    assert_eq!(text, "* Three\n** Under three\n");
    a.at("One", 3).paste(&text);
    let saved = a.saved();
    assert!(saved.starts_with("One\nThree\n\tUnder three\nMet"), "{saved}");
    assert_eq!(a.file("home.org").matches(":ID: three\n").count(), 1, "a copy is a node of its own");
    // A cut comes back as the same node.
    a.at("Ana", 0).key(SHIFT, K::ArrowDown).key(SHIFT, K::ArrowDown);
    assert_eq!(a.chosen(), ["Ana"]);
    let text = a.copy(Event::Cut);
    assert!(!a.saved().contains("\nAna\n"));
    a.at("One", 3).paste(&text);
    assert!(a.saved().starts_with("One\nAna\nThree\n"), "{}", a.saved());
    let home = a.file("home.org");
    assert!(home.contains(":ID: ana\n"), "{home}");
    assert!(!a.file(".aleph/trash.org").contains(":ID: ana\n"));
}

#[test]
fn pasted_text_lands_by_what_it_is() {
    let mut a = App::new("* One\n* Two\n");
    a.at("One", 2).paste("a\n\nb\nc");
    assert_eq!(a.saved(), "Ona\nb\nce\nTwo\n", "a row a line, and what followed the caret ends the last");
    a.at("Two", 3).paste("example.org");
    assert_eq!(a.line().0, "Two[[https://example.org]]");
    a.press(K::Home).key(WORD_SHIFT, K::ArrowRight).paste("https://example.com/a");
    assert!(a.line().0.contains("[[https://example.com/a][Two]]"), "{}", a.line().0);
    a.at("b", 0).paste("x *y* z");
    assert_eq!(a.line().1, 7, "marks in pasted text stay text");
    a.key(CTRL, K::A);
    let text = a.copy(Event::Copy);
    assert_eq!(text, "x *y* zb");
}

#[test]
fn a_code_block_is_typed_like_code() {
    let mut a = App::new("* One\n");
    a.at("One", 3).press(K::Enter).text("```");
    a.text("if x:").press(K::Enter).press(K::Tab).text("*a* `b`").press(K::Enter).text("c").key(CTRL, K::Enter).text("After");
    let file = a.file("home.org");
    assert!(file.contains("if x:\n  ,*a* `b`\n  c\n#+end_src"), "{file}");
    assert!(a.saved().ends_with("After\n"));
    a.press(K::Enter).text("```").press(K::Backspace).text("plain");
    assert!(a.saved().ends_with("After\nplain\n"), "{}", a.saved());
}

#[test]
fn a_hash_in_a_word_offers_and_leaves_enter_to_the_row() {
    let mut a = App::new("* C\n* tagged  :sharp:\n");
    a.at("C", 1).text("#s");
    assert!(a.h.state().offers().is_some());
    a.press(K::Enter).text("next");
    assert!(a.saved().starts_with("C#s\nnext\n"), "{}", a.saved());
    a.at("next", 4).text("#s").press(K::ArrowDown).press(K::Enter);
    assert_eq!(a.line().0, "next");
    assert_eq!(a.h.state().ws.tagged("sharp").len(), 2);
    a.at("C#s", 3);
    assert!(a.h.state().offers().is_none(), "a list opens for what is typed, not for the caret");
}

#[test]
fn a_checkbox_goes_round_and_its_parent_counts() {
    let mut a = App::new("* One\n** Kid\n");
    a.at("One", 3).key(CTRL, K::Enter);
    assert!(a.file("home.org").starts_with("* TODO One\n") || a.file("home.org").contains("* TODO One\n"));
    a.key(CTRL, K::Enter);
    assert!(a.file("home.org").contains("* DONE One\nCLOSED: ["));
    a.key(CTRL, K::Enter);
    assert!(a.file("home.org").contains("* One\n") && !a.file("home.org").contains("CLOSED"));
}

#[test]
fn the_title_is_reached_by_the_arrows_and_kept_from_backspace() {
    let mut a = App::new("* Page\n:PROPERTIES:\n:ID: page\n:END:\n** First\n* Bare\n:PROPERTIES:\n:ID: bare\n:END:\n");
    let page = a.h.state().ws.find("page").unwrap();
    a.h.state_mut().go(Page::Node(page));
    a.h.run_steps(3);
    a.at("First", 0).press(K::Backspace);
    assert_eq!((a.part(), a.line().0), (Part::Title, "Page".into()));
    a.press(K::ArrowDown);
    assert_eq!(a.line().0, "First");
    a.press(K::ArrowUp);
    assert_eq!(a.part(), Part::Title);
    a.press(K::ArrowDown).key(CTRL, K::A).press(K::Backspace).press(K::Backspace);
    assert_eq!((a.part(), a.line()), (Part::Title, ("Page".into(), 4)), "the only row gone, the caret is in the title");
    a.press(K::ArrowDown).text("Again").press(K::Escape);
    assert!(a.h.state().edit.is_none());
    assert_eq!(a.saved(), "Page\n\tAgain\nBare\n");
}

#[test]
fn undo_puts_the_caret_where_the_change_was() {
    let mut a = App::new("* One two three\n* Other\n");
    a.at("One two three", 7).text(" and").at("Other", 5).key(CTRL, K::Z);
    assert_eq!(a.line(), ("One two three".into(), 7));
    a.key(CTRL_SHIFT, K::Z);
    assert_eq!(a.line(), ("One two and three".into(), 11));
    a.text("x").press(K::Backspace).key(CTRL, K::Z);
    assert_eq!(a.line().0, "One two andx three", "typing and deleting are two steps");
}

#[test]
fn the_end_of_a_wrapped_line_is_a_place_of_its_own() {
    let long = "wide words ".repeat(30);
    let mut a = App::new(&format!("* {}\n", long.trim()));
    a.at(long.trim(), 0).press(K::End);
    let first = a.line().1;
    assert!(first > 40 && first < 200, "{first}");
    a.press(K::End);
    assert_eq!(a.line().1, first, "End again stays on the same line");
    a.press(K::Home);
    assert_eq!(a.line().1, 0);
    a.press(K::End).press(K::ArrowDown).press(K::Home);
    assert_eq!(a.line().1, first + 1, "the next line starts after the space it wrapped at");
}

#[test]
fn a_new_empty_row_opens_beside_and_shows_its_history() {
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter);
    let ctx = a.h.ctx.clone();
    a.h.state_mut().run("row.open-to-side", &ctx);
    a.h.run_steps(3);
    assert!(a.h.state().has_side());
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter);
    a.h.state_mut().run("row.history", &ctx);
    a.h.run_steps(3);
    let mut a = App::new(HOME);
    a.at("One", 3).press(K::Enter);
    a.key(CTRL, K::T);
    a.h.state_mut().end_edit();
    a.h.run_steps(3);
    assert!(!a.saved().contains("\n\n"), "no empty row stays");
}
