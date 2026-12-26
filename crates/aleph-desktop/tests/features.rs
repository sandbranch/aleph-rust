//! What Aleph does beyond typing, driven through the whole app: tags and the
//! Library, fields, views, searches, choosing rows, the Trash, tabs.

use aleph_core::Workspace;
use aleph_desktop::app::{Aleph, Page, Part};
use eframe::egui::{self, Event, Key as K, Modifiers};
use egui_kittest::{Harness, kittest::Queryable};

const HOME: &str = "#+title: Home\n* Pears\n:PROPERTIES:\n:ID: p\n:END:\n** Conference\n:PROPERTIES:\n:ID: c\n:END:\n* Apples\n:PROPERTIES:\n:ID: a\n:END:\n* Figs\n:PROPERTIES:\n:ID: f\n:END:\n* Quinces\n:PROPERTIES:\n:ID: q\n:END:\n";
const TAGS: &str = ":PROPERTIES:\n:ID: 00000000-0000-0000-0000-000000000004\n:END:\n#+title: Tags\n* fruit\n:PROPERTIES:\n:ID: tf\n:END:\n** Fields\n:PROPERTIES:\n:ID: tff\n:KIND: fields\n:END:\n*** [[ref:state][state]]\n";
const FIELDS: &str = ":PROPERTIES:\n:ID: 00000000-0000-0000-0000-000000000005\n:END:\n#+title: Properties\n* state\n:PROPERTIES:\n:ID: state\n:TYPE: free\n:MULTI: false\n:VALUES: fixed\n:END:\n** Options\n:PROPERTIES:\n:ID: so\n:KIND: options\n:END:\n*** Ripe\n:PROPERTIES:\n:ID: ripe\n:END:\n*** Green\n:PROPERTIES:\n:ID: green\n:END:\n* weight\n:PROPERTIES:\n:ID: weight\n:TYPE: number\n:MULTI: false\n:END:\n";

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };
/// Chooses by words, which is Option on a Mac.
const WORD_SHIFT: Modifiers = if cfg!(target_os = "macos") { Modifiers { shift: true, ..Modifiers::ALT } } else { CTRL_SHIFT };

struct App {
    h: Harness<'static, Aleph>,
    dir: tempfile::TempDir,
}

impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [("home.org", HOME), ("tags.org", TAGS), ("properties.org", FIELDS)] {
            std::fs::write(dir.path().join(path), text).unwrap();
        }
        let ws = Workspace::open(dir.path()).unwrap();
        let mut h = Harness::builder().with_size([1100.0, 800.0]).with_os(egui::os::OperatingSystem::Nix).build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
        h.run_steps(3);
        Self { h, dir }
    }

    fn at(&mut self, text: &str) -> &mut Self {
        let app = self.h.state_mut();
        let row = app.rows.iter().find(|r| app.ws.title(r.key) == text).unwrap_or_else(|| panic!("no row {text}")).clone();
        app.edit_row(&row, Part::Text, usize::MAX);
        self.h.run_steps(2);
        self
    }

    fn key(&mut self, m: Modifiers, k: K) -> &mut Self {
        self.h.key_press_modifiers(m, k);
        self.h.run_steps(3);
        self
    }

    fn press(&mut self, k: K) -> &mut Self {
        self.key(Modifiers::NONE, k)
    }

    fn text(&mut self, t: &str) -> &mut Self {
        self.h.event(Event::Text(t.into()));
        self.h.run_steps(2);
        self
    }

    fn click(&mut self, label: &str) -> &mut Self {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
        self
    }

    /// An action by its name, from the palette.
    fn run(&mut self, name: &str) -> &mut Self {
        self.key(CTRL, K::K).text(name).press(K::Enter)
    }

    fn rows(&self) -> Vec<String> {
        let app = self.h.state();
        app.rows.iter().map(|r| format!("{}{}", "\t".repeat(r.depth), app.ws.title(r.key))).collect()
    }

    fn file(&mut self, path: &str) -> String {
        self.h.state_mut().save();
        std::fs::read_to_string(self.dir.path().join(path)).unwrap_or_default()
    }

    fn page(&self) -> &Page {
        &self.h.state().page
    }
}

#[test]
fn a_tag_files_the_row_and_the_caret_stays_in_it() {
    let mut a = App::new();
    a.at("Apples").text(" #fru").press(K::Enter);
    let e = a.h.state().edit.as_ref().expect("still typing");
    assert_eq!(e.line.raw(), "Apples ");
    a.text("and more");
    let home = a.file("home.org");
    assert!(home.contains("* [[id:a][") && !home.contains(":fruit:"), "{home}");
    let month = aleph_core::dates::today().format("library/%Y-%m.org").to_string();
    assert!(a.file(&month).contains("* Apples and more  :fruit:\n"));
    a.key(CTRL, K::Z).key(CTRL, K::Z).key(CTRL, K::Z);
    assert_eq!(a.file("home.org"), HOME);
}

#[test]
fn a_field_is_filled_from_its_options_and_changed() {
    let mut a = App::new();
    a.at("Apples").key(CTRL_SHIFT, K::F).text("sta").press(K::Enter).text("gre").press(K::Enter);
    let node = a.h.state().ws.find("a").unwrap();
    let value = |a: &App| a.h.state().ws.own_fields(node).into_iter().map(|f| (f.name, f.values)).collect::<Vec<_>>();
    assert_eq!(value(&a), [("state".to_string(), vec!["[[id:green][Green]]".to_string()])]);
    a.key(CTRL, K::Period);
    assert_eq!(*a.page(), Page::Node(node));
    a.click("Value of state").text("Bruised").press(K::Enter);
    let v = &value(&a)[0].1[0];
    assert!(v.ends_with("[Bruised]]"), "a new option takes the old one's place: {v}");
    assert!(a.file("properties.org").contains("*** Bruised\n"));
}

#[test]
fn a_list_is_sorted_grouped_and_filtered_and_the_file_keeps_its_order() {
    let mut a = App::new();
    a.run("View of this page").text("Sort").press(K::Enter).text("Text").press(K::Enter).press(K::Escape);
    assert_eq!(a.rows(), ["Apples", "Figs", "Pears", "Quinces"]);
    assert!(a.file("home.org").contains(":SORT: text asc"));
    a.at("Figs").key(CTRL_SHIFT, K::ArrowDown);
    assert_eq!(a.rows(), ["Apples", "Figs", "Pears", "Quinces"], "a sorted list isn't reordered by hand");
    a.press(K::Escape).press(K::Escape).run("View of this page").text("Filter").press(K::Enter).text("figs").press(K::Enter).press(K::Escape);
    assert_eq!(a.rows(), ["Figs"]);
    a.click("says “figs”  ×");
    assert_eq!(a.rows().len(), 4);
    let home = a.file("home.org");
    assert!(home.find("* Pears") < home.find("* Apples"), "{home}");
}

#[test]
fn cards_tabs_and_a_document_show_the_same_rows() {
    let mut a = App::new();
    a.run("View of this page").text("Cards").press(K::Enter);
    assert!(a.h.query_by_label("Card Pears").is_some());
    a.click("Card Pears");
    let pears = a.h.state().ws.find("p").unwrap();
    assert_eq!(*a.page(), Page::Node(pears));
    a.key(CTRL, K::OpenBracket).run("View of this page").text("Tabs").press(K::Enter);
    assert_eq!(a.rows(), ["Conference"], "the first tab's own rows");
    a.run("View of this page").text("Document").press(K::Enter);
    assert_eq!(a.rows(), ["Pears", "\tConference", "Apples", "Figs", "Quinces"], "a document reads whole");
}

#[test]
fn a_search_node_is_built_rule_by_rule() {
    let mut a = App::new();
    a.at("Figs").press(K::Enter).text("Everything ripe").run("Turn into search node");
    let node = a.h.state().rows.iter().find(|r| a.h.state().ws.title(r.key) == "Everything ripe").unwrap().node;
    a.h.state_mut().go_node(node);
    a.h.run_steps(3);
    a.click("says “Everything ripe”  ×").click("+ Rule").text("conf").press(K::Enter).press(K::Escape);
    assert_eq!(a.rows(), ["Conference"]);
    assert!(a.file("home.org").contains(":QUERY: {\"filter\":{"));
}

#[test]
fn chosen_rows_move_indent_copy_and_go_to_the_trash_together() {
    let mut a = App::new();
    a.at("Apples").key(Modifiers::SHIFT, K::ArrowDown).key(Modifiers::SHIFT, K::ArrowDown);
    assert_eq!(a.h.state().selected.len(), 2);
    a.key(CTRL_SHIFT, K::ArrowUp);
    assert_eq!(a.rows(), ["Apples", "Figs", "Pears", "Quinces"]);
    a.key(CTRL_SHIFT, K::ArrowDown).key(CTRL_SHIFT, K::ArrowDown);
    assert_eq!(a.rows(), ["Pears", "Quinces", "Apples", "Figs"]);
    a.press(K::Tab);
    assert_eq!(a.rows(), ["Pears", "Quinces", "\tApples", "\tFigs"]);
    a.key(Modifiers::SHIFT, K::Tab);
    assert_eq!(a.rows(), ["Pears", "Quinces", "Apples", "Figs"]);
    a.press(K::Delete);
    assert_eq!(a.rows(), ["Pears", "Quinces"]);
    let trash = a.file(".aleph/trash.org");
    assert!(trash.contains("* Apples\n") && trash.contains("* Figs\n"), "{trash}");
    a.key(CTRL, K::Num8);
    assert_eq!(*a.page(), Page::Trash);
    a.h.get_all_by_label("Put back").next().unwrap().click();
    a.h.run_steps(4);
    a.key(CTRL, K::Num2);
    assert_eq!(a.rows().len(), 3);
}

#[test]
fn the_row_menu_moves_a_row_and_places_it_twice() {
    let mut a = App::new();
    a.h.get_by_label("Bullet of Figs").click_secondary();
    a.h.run_steps(4);
    a.text("Move to").press(K::Enter).text("Conference").press(K::Enter);
    assert_eq!(a.rows(), ["Pears", "Apples", "Quinces"]);
    let (figs, conference) = (a.h.state().ws.find("f").unwrap(), a.h.state().ws.find("c").unwrap());
    assert_eq!(a.h.state().ws.node(figs).parent, Some(conference));
    a.h.get_by_label("Bullet of Quinces").click_secondary();
    a.h.run_steps(4);
    a.text("Place also").press(K::Enter).text("Apples").press(K::Enter);
    let quinces = a.h.state().ws.find("q").unwrap();
    assert_eq!(a.h.state().ws.places(quinces).len(), 2);
    assert!(a.h.state().ws.in_library(quinces));
}

#[test]
fn pages_open_in_tabs_each_with_its_own_way_back() {
    let mut a = App::new();
    let (pears, home) = (a.h.state().ws.find("p").unwrap(), a.h.state().ws.home());
    a.at("Pears").run("Open in new tab");
    assert_eq!(*a.page(), Page::Node(pears));
    assert!(!a.h.state().can_step(false));
    a.key(CTRL, K::Num6).key(CTRL, K::Tab);
    assert_eq!(*a.page(), Page::Node(home));
    a.key(CTRL, K::Tab).key(CTRL, K::OpenBracket);
    assert_eq!(*a.page(), Page::Node(pears));
    a.key(CTRL, K::W);
    assert_eq!((a.page().clone(), a.h.state().tabs.len()), (Page::Node(home), 1));
    a.key(Modifiers { alt: true, ..CTRL }, K::T);
    assert_eq!(*a.page(), Page::Node(pears));
}

#[test]
fn a_tag_page_changes_what_the_tag_is() {
    let mut a = App::new();
    a.at("Figs").key(CTRL_SHIFT, K::T).text("fruit").press(K::Enter).press(K::Escape);
    a.h.state_mut().go(Page::Tag("fruit".into()));
    a.h.run_steps(3);
    assert_eq!(a.rows(), ["Figs"]);
    a.click("Color: by its name").text("teal").press(K::Enter);
    a.click("+ Field").text("weight").press(K::Enter);
    let tags = a.file("tags.org");
    assert!(tags.contains(":COLOR: teal") && tags.contains("*** [[ref:weight][weight]]"), "{tags}");
    a.h.key_press(K::Escape);
    a.h.run_steps(3);
    a.click("Rename…").text("orchard").press(K::Enter);
    assert_eq!(*a.page(), Page::Tag("orchard".into()));
    assert_eq!(a.rows(), ["Figs"]);
}

#[test]
fn every_page_draws() {
    let mut a = App::new();
    let field = a.h.state().ws.find("state").unwrap();
    for page in [Page::Calendar, Page::Day(aleph_core::dates::today()), Page::Library, Page::Tags, Page::Tag("fruit".into()), Page::Fields, Page::Node(field), Page::Trash, Page::Graph] {
        a.h.state_mut().go(page.clone());
        a.h.run_steps(3);
        assert_eq!(*a.page(), page);
    }
}

#[test]
fn a_formula_is_typed_and_worked_out_as_you_go() {
    let mut a = App::new();
    a.at("Apples").press(K::Enter);
    for t in ["=", "S", "U"] {
        a.text(t);
    }
    // The function is offered, and Enter takes it.
    a.press(K::Enter);
    a.text("2*3;").text("4)");
    assert!(a.file("home.org").contains("* =SUM(2*3;4)\n"), "{}", a.file("home.org"));
    assert!(a.file("home.org").contains(":KIND: formula"));
    a.press(K::Escape);
    assert!(a.rows().contains(&"10".to_string()), "{:?}", a.rows());
    // Its text comes back to edit, and without its = it is a row like any other.
    a.at("10").key(CTRL, K::A).text("plain");
    assert!(!a.file("home.org").contains(":KIND: formula"));
}

#[test]
fn a_page_is_looked_at_as_it_was_and_restored() {
    let mut a = App::new();
    let data = tempfile::tempdir().unwrap();
    a.h.state_mut().start_history(data.path());
    let pears = a.h.state().ws.find("p").unwrap();
    a.h.state_mut().go_node(pears);
    a.h.run_steps(2);
    a.at("Conference").text(" pears");
    a.h.state_mut().save();
    a.h.state_mut().open_history(pears);
    a.h.run_steps(3);
    assert_eq!(a.h.state().past.as_ref().unwrap().versions.len(), 2);
    a.click("Older");
    // The version is on the screen, and typing does nothing to it.
    assert!(a.h.query_by_label("Conference").is_some());
    a.text("x").press(K::Backspace).press(K::Enter);
    assert!(a.file("home.org").contains("** Conference pears\n"));
    a.click("Restore");
    assert!(a.h.state().past.is_none());
    assert_eq!(a.file("home.org"), HOME);
    a.key(CTRL, K::Z);
    assert!(a.file("home.org").contains("** Conference pears\n"));
}

#[test]
fn a_city_found_on_the_map_becomes_a_place_and_undo_takes_it_back() {
    let mut a = App::new();
    a.key(CTRL, K::Num4);
    assert_eq!(*a.page(), Page::Map);
    a.h.get_by_role(egui::accesskit::Role::TextInput).focus();
    a.h.run_steps(2);
    a.text("lisbo").press(K::Enter);
    a.click("Add to your places");
    let month = aleph_core::dates::today().format("library/%Y-%m.org").to_string();
    assert!(a.file(&month).contains("* Lisbon  :place:\n"));
    a.h.state_mut().undo(false);
    a.h.run_steps(3);
    assert_eq!(a.h.state().ws.pins(), []);
}

#[test]
fn the_maps_streets_are_asked_for_after_a_yes_and_kept() {
    let (site, asked) = a_site();
    let data = tempfile::tempdir().unwrap();
    let open = |streets: Option<bool>| {
        let mut a = App::new();
        let ctx = a.h.ctx.clone();
        let s = a.h.state_mut();
        s.map.streets.base = site.clone();
        s.start_web(data.path(), &ctx);
        s.streets = streets;
        a.key(CTRL, K::Num4);
        a.h.get_by_role(egui::accesskit::Role::TextInput).focus();
        a.h.run_steps(2);
        a.text("lisbo").press(K::Enter);
        // On its way there, then until all it wants came.
        for _ in 0..60 {
            a.h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        a
    };
    let mut a = open(None);
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked before the answer");
    a.click("Draw from the web");
    assert_eq!(a.h.state().streets, Some(true));
    drop(open(Some(true)));
    let first = asked.lock().unwrap().clone();
    assert_eq!(first.iter().filter(|p| *p == "/planet").count(), 1);
    assert!(first.iter().any(|p| p.starts_with("/week/") && p.ends_with(".pbf")), "{first:?}");
    let mut once = first.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), first.len(), "each is asked for once");
    // The next time it is drawn from what was kept: the same place asks for nothing new there.
    asked.lock().unwrap().clear();
    let kept = |p: &str| data.path().join("map").join(p.trim_start_matches("/week/")).exists();
    assert!(first.iter().filter(|p| p.ends_with(".pbf")).all(|p| kept(p)));
    let mut b = open(Some(true));
    assert!(asked.lock().unwrap().iter().all(|p| !first.contains(p)), "{:?}", asked.lock().unwrap());
    b.h.state_mut().map.streets.forget();
    assert!(!data.path().join("map").exists());
    drop(open(Some(false)));
    assert!(!data.path().join("map").exists());
}

#[test]
fn what_another_program_wrote_while_you_typed_is_there_too() {
    let mut a = App::new();
    let home = a.dir.path().join("home.org");
    a.at("Figs").text(" and plums");
    std::fs::write(&home, format!("{}* From elsewhere\n", std::fs::read_to_string(&home).unwrap())).unwrap();
    let text = a.file("home.org");
    assert!(text.contains("Figs and plums\n") && text.contains("* From elsewhere\n"), "{text}");
    assert!(a.h.state().rows.iter().any(|r| a.h.state().ws.title(r.key) == "From elsewhere"));
    a.text(", ripe");
    assert!(a.file("home.org").contains("Figs and plums, ripe\n"), "the caret is where it was");
    assert_eq!(std::fs::read_dir(a.dir.path()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("home")).count(), 1);
}

#[test]
fn the_graph_shows_what_its_switches_say() {
    let mut a = App::new();
    a.at("Apples").text(" #fru").press(K::Enter).text("@Pea").press(K::Enter);
    a.key(CTRL, K::Num3);
    a.click("Show tags");
    assert!(!a.h.state().graph_shows.tags);
    a.click("Local graph");
    a.click("3");
    assert_eq!(a.h.state().graph_shows.local, Some(3));
}

#[test]
fn a_slash_does_what_a_row_can_do() {
    let mut a = App::new();
    a.at("Figs").text(" /").text("add ta");
    assert!(a.h.state().offers().is_some());
    a.press(K::Enter).text("fru").press(K::Enter).press(K::Escape);
    let figs = a.h.state().ws.find("f").unwrap();
    assert_eq!(a.h.state().ws.block(figs).tags, ["fruit"]);
    assert_eq!(a.h.state().ws.block(figs).content, "Figs", "what was typed for the menu goes");
    a.at("Quinces").text(" /").text("turn code").press(K::Enter);
    assert!(a.h.state().ws.block(a.h.state().ws.find("q").unwrap()).is_code());
    a.at("Apples").text(" and/or");
    assert!(a.h.state().offers().is_none(), "not inside a word");
}

#[test]
fn the_last_action_is_done_again() {
    let mut a = App::new();
    a.at("Figs").key(CTRL_SHIFT, K::T).text("fruit").press(K::Enter).press(K::Escape);
    a.at("Quinces").key(CTRL_SHIFT, K::Y);
    let ws = &a.h.state().ws;
    assert_eq!(ws.block(ws.find("q").unwrap()).tags, ["fruit"]);
    assert!(a.h.state().bell.is_none());
    a.key(CTRL_SHIFT, K::Y);
    assert!(a.h.state().bell.is_some(), "nothing left to change");
    a.at("Quinces").key(CTRL_SHIFT, K::M).text("pears").press(K::Enter);
    a.at("Apples").key(CTRL_SHIFT, K::Y);
    let ws = &a.h.state().ws;
    let pears = ws.find("p").unwrap();
    assert_eq!(ws.node(pears).children.iter().map(|k| ws.title(ws.shown(*k))).collect::<Vec<_>>(), ["Conference", "Quinces", "Apples"]);
}

#[test]
fn a_node_comes_back_on_a_day_and_stands_where_it_is_cloned() {
    let mut a = App::new();
    a.at("Figs").run("Bring back on").text("tomorrow").press(K::Enter);
    let day = aleph_core::dates::today() + chrono::Days::new(1);
    let ws = &a.h.state().ws;
    let figs = ws.find("f").unwrap();
    assert_eq!(ws.node(ws.day(day).unwrap()).children.iter().map(|k| ws.shown(*k)).collect::<Vec<_>>(), [figs]);
    assert_eq!(a.rows(), ["Pears", "Apples", "Figs", "Quinces"], "and stays where it was");
    // Copied, and placed once more with Shift.
    a.at("Quinces").key(Modifiers::SHIFT, K::ArrowDown);
    a.h.event(Event::Copy);
    a.h.run_steps(1);
    let text = a.h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).unwrap();
    a.at("Pears");
    a.h.event_modifiers(Event::Paste(text), CTRL_SHIFT);
    a.h.run_steps(3);
    let ws = &a.h.state().ws;
    assert_eq!(ws.places(ws.find("q").unwrap()).len(), 2);
    assert_eq!(a.rows(), ["Pears", "Quinces", "Apples", "Figs", "Quinces"]);
}

#[test]
fn chosen_words_link_to_a_node_or_are_searched_for() {
    let mut a = App::new();
    a.at("Figs").text(" from there").key(WORD_SHIFT, K::ArrowLeft);
    a.run("Link to a node").text("pears").press(K::Enter);
    let figs = a.h.state().ws.find("f").unwrap();
    assert_eq!(a.h.state().ws.block(figs).content, "Figs from [[id:p][there]]");
    a.at("Apples").key(CTRL, K::A).run("Search for the selection");
    assert_eq!(a.h.state().asking.as_ref().unwrap().query, "Apples");
}

#[test]
fn writing_mode_leaves_the_page_alone_and_escape_ends_it() {
    let mut a = App::new();
    a.at("Figs").run("Writing mode");
    assert!(a.h.query_by_label("Library").is_none(), "no sidebar");
    a.text(" and dates").press(K::Escape);
    assert!(a.h.state().writing);
    a.press(K::Escape);
    assert!(!a.h.state().writing);
    a.click("Bullet of Pears").at("Apples").run("Collapse all but this branch");
    assert_eq!(a.rows(), ["Pears", "Apples", "Figs and dates", "Quinces"]);
}

#[test]
fn a_node_opens_to_the_side_and_each_pane_keeps_its_own_way() {
    let mut a = App::new();
    let (home, pears) = (a.h.state().ws.home(), a.h.state().ws.find("p").unwrap());
    a.at("Pears").run("Open to the side");
    assert!(a.h.state().at_side);
    assert_eq!((a.page().clone(), a.rows()), (Page::Node(pears), vec!["Conference".to_string()]));
    // An edit in one shows in the other.
    a.at("Conference").text(" at sea").press(K::Escape);
    a.click("Bullet of Pears");
    assert!(!a.h.state().at_side, "a press in the main view takes the focus back");
    assert_eq!(*a.page(), Page::Node(home));
    assert_eq!(a.rows(), ["Pears", "\tConference at sea", "Apples", "Figs", "Quinces"]);
    assert_eq!(a.h.query_all_by_label("Conference at sea").count(), 2);
    // The sidebar changes the main view, and the pane stays.
    a.click("Library, Tags, Properties and Trash").click("Library");
    assert_eq!(*a.page(), Page::Library);
    assert!(a.h.state().has_side());
    // A page that goes takes the pane with it, and undo is safe with it open.
    a.run("Notebook").at("Pears").run("Delete block");
    assert!(!a.h.state().has_side());
    a.key(CTRL, K::Z);
    a.at("Pears").run("Open to the side").key(CTRL, K::W);
    assert!(!a.h.state().has_side() && !a.h.state().at_side);
}

#[test]
fn the_folder_read_again_keeps_both_panes() {
    let mut a = App::new();
    a.at("Pears").run("Open to the side").at("Conference");
    std::fs::write(a.dir.path().join("home.org"), format!("{HOME}* From Emacs\n")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    a.h.run_steps(4);
    let (home, pears) = (a.h.state().ws.home(), a.h.state().ws.find("p").unwrap());
    assert_eq!(*a.page(), Page::Node(pears));
    assert_eq!(a.h.state().edit.as_ref().map(|e| e.line.raw()), Some("Conference".into()));
    a.click("Bullet of Apples");
    assert_ne!(*a.page(), Page::Node(home), "a bullet with no rows opens its node");
    a.key(CTRL, K::OpenBracket);
    assert_eq!(a.rows().last().unwrap(), "From Emacs");
}

impl App {
    fn settings_file(&self) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.path().join(".aleph/settings.json")).unwrap()).unwrap()
    }
}

#[test]
fn settings_change_the_look_at_once_and_are_kept_in_the_workspace() {
    let mut a = App::new();
    let light = a.h.state().theme.surface;
    a.key(CTRL, K::Comma).click("Settings: Appearance").click("Theme: Dark").click("Page width: Wide").click("Text size: Large");
    assert_eq!(a.settings_file(), serde_json::json!({ "text": { "size": "large", "width": "wide" } }));
    assert_eq!(a.h.state().column, 900.0);
    assert!((a.h.ctx.zoom_factor() - 17.0 / 15.0).abs() < 1e-4);
    assert!(a.h.state().theme.dark && a.h.state().theme.surface != light);
    // The theme is this computer's, not the workspace's.
    assert!(a.settings_file().get("theme").is_none());
    a.press(K::Escape);
    assert!(a.h.state().pane.is_none());
}

#[test]
fn settings_changed_by_another_program_are_taken() {
    let mut a = App::new();
    std::fs::create_dir_all(a.dir.path().join(".aleph")).unwrap();
    std::fs::write(a.dir.path().join(".aleph/settings.json"), r#"{"text":{"size":"small","width":"full"},"name":"Orchard"}"#).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    a.h.run_steps(4);
    assert_eq!(a.h.state().column, f32::INFINITY);
    assert_eq!(a.h.state().ws.settings.name().as_deref(), Some("Orchard"));
}

#[test]
fn an_action_takes_new_keys_and_the_other_loses_them() {
    let mut a = App::new();
    a.key(CTRL, K::Comma).click("Settings: Shortcuts").click("Keys of Open to the side").key(CTRL_SHIFT, K::T);
    assert_eq!(a.settings_file()["shortcuts"], serde_json::json!({ "row.open-to-side": "Shift+Mod+T", "row.add-tag": null }));
    a.press(K::Escape).at("Pears").key(CTRL_SHIFT, K::T);
    assert!(a.h.state().at_side, "the new keys run it");
    // Keys the window holds to stay where they are.
    a.key(CTRL, K::Comma).click("Settings: Shortcuts").click("Keys of Open to the side").key(CTRL, K::W);
    assert_eq!(a.settings_file()["shortcuts"]["row.open-to-side"], "Shift+Mod+T");
    a.click("Reset keys of Open to the side");
    assert_eq!(a.settings_file()["shortcuts"], serde_json::json!({ "row.add-tag": null }));
}

#[test]
fn a_section_turned_off_is_gone_everywhere() {
    let mut a = App::new();
    a.key(CTRL, K::Num3);
    assert_eq!(*a.page(), Page::Graph);
    a.key(CTRL, K::Comma).click("Settings: Features").click("Turn the Graph on");
    assert_eq!(*a.page(), Page::Node(a.h.state().ws.home()));
    a.press(K::Escape).key(CTRL, K::Num3);
    assert!(a.h.query_by_label("Graph").is_none());
    assert_ne!(*a.page(), Page::Graph);
}

#[test]
fn every_day_carries_the_tag_settings_gives_it_and_no_file_says_so() {
    let mut a = App::new();
    let day = aleph_core::dates::today();
    let k = a.h.state_mut().ws.ensure_day(day);
    a.h.state_mut().done(None);
    a.h.state_mut().go(Page::Day(day));
    a.key(CTRL, K::Comma).click("Settings: Calendar").click("Tag for every day: None").text("fruit").press(K::Enter);
    assert_eq!(a.settings_file()["calendarTags"]["day"], "tf");
    let ws = &a.h.state().ws;
    assert_eq!(ws.fields(k).iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["state"]);
    assert_eq!(ws.tagged("fruit"), [k]);
    assert!(ws.block(k).tags.is_empty());
}

#[test]
fn with_continuous_scrolling_a_day_is_a_place_on_the_calendars_page() {
    let mut a = App::new();
    let day = aleph_core::dates::today();
    a.key(CTRL, K::Comma).click("Settings: Calendar").click("Scroll continuously").press(K::Escape);
    a.key(CTRL_SHIFT, K::Num1);
    a.h.run_steps(6);
    assert_eq!(*a.page(), Page::Calendar);
    // Today stands at the top, and its first row makes the day.
    let label = aleph_core::dates::day_label(day);
    let y = a.h.get_by_label(&label).rect().top();
    assert!((40.0..140.0).contains(&y), "today is at {y}");
    let add = a.h.query_all_by_label("New node").map(|n| n.rect()).find(|r| r.top() > y).unwrap();
    a.h.get_all_by_label("New node").find(|n| n.rect() == add).unwrap().click();
    a.h.run_steps(3);
    a.text("Tide at nine");
    let ws = &a.h.state().ws;
    assert_eq!(ws.rows(ws.day(day).unwrap()).map(|k| ws.title(k)).collect::<Vec<_>>(), ["Tide at nine"]);
}

#[test]
fn recent_lists_what_was_opened_and_unused_files_are_found() {
    let mut a = App::new();
    let (p, q) = (a.h.state().ws.find("p").unwrap(), a.h.state().ws.find("q").unwrap());
    a.h.state_mut().go(Page::Node(p));
    a.h.state_mut().go(Page::Node(q));
    a.h.state_mut().go(Page::Node(p));
    assert_eq!(a.h.state().recent_ids(), ["p", "q"]);
    let assets = a.dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::write(assets.join("Kept.png"), [0; 10]).unwrap();
    std::fs::write(assets.join("lost.png"), [0; 20]).unwrap();
    a.h.run_steps(3);
    a.at("Conference").text(" [[file:assets/kept.png]]");
    let s = a.h.state().stored();
    assert_eq!((s.files, s.bytes, s.unused), (2, 30, vec![("lost.png".to_string(), 20)]));
}

#[test]
fn a_date_is_picked_on_a_calendar_in_words_and_with_a_repeat() {
    let mut a = App::new();
    std::fs::write(a.dir.path().join("properties.org"), format!("{FIELDS}* when\n:PROPERTIES:\n:ID: when\n:TYPE: date\n:MULTI: false\n:END:\n")).unwrap();
    std::fs::write(a.dir.path().join("home.org"), "#+title: Home\n* TODO Tea\n:PROPERTIES:\n:ID: t\n:when: <2026-09-24 Thu 09:00>\n:END:\n* Note\n:PROPERTIES:\n:ID: n\n:when: <2026-09-25 Fri>\n:END:\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    a.h.run_steps(4);
    let value = |a: &App, id: &str| {
        let ws = &a.h.state().ws;
        ws.own_fields(ws.find(id).unwrap()).into_iter().find(|f| f.name == "when").map(|f| f.values.join(" "))
    };
    // A day pressed keeps the time, and the task may repeat.
    a.click("Bullet of Tea").click("Value of when").click("Pick 2026-09-26").click("+ Repeat").click("Repeat by day").click("Done");
    assert_eq!(value(&a, "t").as_deref(), Some("<2026-09-26 Sat 09:00 +1d>"));
    let t = a.h.state().ws.find("t").unwrap();
    a.h.state_mut().tick_task(t, false);
    a.h.run_steps(3);
    assert_eq!(a.h.state().ws.block(t).task, Some(aleph_core::org::Task::Todo), "it repeats");
    assert_eq!(value(&a, "t").as_deref(), Some("<2026-09-27 Sun 09:00 +1d>"));
    a.key(CTRL, K::Z).key(CTRL, K::Z);
    assert_eq!(value(&a, "t").as_deref(), Some("<2026-09-24 Thu 09:00>"));
    // Words do as well. A repeat is for tasks.
    a.click("Value of when").text("12 october 2026 14:00-15:30 every 2 weeks").press(K::Enter);
    assert_eq!(value(&a, "t").as_deref(), Some("<2026-10-12 Mon 14:00-15:30 +2w>"));
    a.click("Bullet of Tea").click("Bullet of Note").click("Value of when").text("2026-10-01 every week").press(K::Enter);
    assert_eq!(value(&a, "n").as_deref(), Some("<2026-10-01 Thu>"));
    a.click("Value of when").press(K::Escape);
    assert_eq!(value(&a, "n").as_deref(), Some("<2026-10-01 Thu>"));
    a.click("Value of when").click("+ End day").click("Pick 2026-10-03").click("Done");
    assert_eq!(value(&a, "n").as_deref(), Some("<2026-10-01 Thu>--<2026-10-03 Sat>"));
    a.click("Value of when").click("Clear");
    assert_eq!(value(&a, "n"), None);
}

#[test]
fn an_icon_stands_before_a_name_and_undo_takes_it_away() {
    let mut a = App::new();
    let home = a.h.state().ws.home();
    let row = a.h.state().ws.rows(home).next().unwrap();
    let name = a.h.state().ws.title(row);
    a.click(&format!("Bullet of {name}"));
    a.h.state_mut().ask(aleph_desktop::ask::Ask::Icon(row));
    a.h.run_steps(3);
    a.text("compass").press(K::Enter);
    assert_eq!(a.h.state().ws.setting(row, "ICON").as_deref(), Some("🧭"));
    assert_eq!(a.h.state().named(row), format!("🧭 {name}"));
    assert_eq!(a.h.state().ws.title(row), name, "the icon is no part of the name");
    a.key(CTRL, K::Z);
    assert_eq!(a.h.state().ws.setting(row, "ICON"), None);
}

#[test]
fn a_links_label_and_address_are_edited() {
    let mut a = App::new();
    std::fs::write(a.dir.path().join("home.org"), "#+title: Home\n* Read [[id:d][Dune]] at [[https://a.example][the site]]\n:PROPERTIES:\n:ID: r\n:END:\n* Dune\n:PROPERTIES:\n:ID: d\n:END:\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    a.h.run_steps(4);
    let said = |a: &App| a.h.state().ws.block(a.h.state().ws.find("r").unwrap()).content.clone();
    let r = a.h.state().ws.find("r").unwrap();
    let row = a.h.state().rows.iter().find(|x| x.node == r).unwrap().clone();
    a.h.state_mut().edit_row(&row, aleph_desktop::app::Part::Text, 6);
    a.run("Edit link label").key(CTRL, K::A).text("the [old] book").press(K::Enter);
    assert_eq!(said(&a), "Read [[id:d][the [old] book]] at [[https://a.example][the site]]");
    a.run("Edit link label").key(CTRL, K::A).press(K::Backspace).press(K::Enter);
    assert_eq!(said(&a), "Read [[id:d][Dune]] at [[https://a.example][the site]]");
    let row = a.h.state().rows.iter().find(|x| x.node == r).unwrap().clone();
    a.h.state_mut().edit_row(&row, aleph_desktop::app::Part::Text, usize::MAX);
    a.run("Edit link address").key(CTRL, K::A).text("https://b.example").press(K::Enter);
    assert_eq!(said(&a), "Read [[id:d][Dune]] at [[https://b.example][the site]]");
}

#[test]
fn words_chosen_with_the_mouse_bring_a_bar_of_styles() {
    let mut a = App::new();
    a.at("Figs").press(K::Enter).text("one two");
    let at = a.h.state().caret_at.unwrap() - egui::vec2(8.0, 10.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let from = at + egui::vec2(40.0, 0.0);
    let to = at - egui::vec2(17.0, 0.0);
    for e in [Event::PointerMoved(from), button(from, true), Event::PointerMoved(at), Event::PointerMoved(to), button(to, false)] {
        a.h.event(e);
        a.h.run_steps(1);
    }
    a.h.run_steps(2);
    a.click("Make Highlight");
    let said = |a: &App| a.h.state().edit.as_ref().map(|e| e.line.raw()).unwrap_or_default();
    assert_eq!(said(&a), "one ==two==");
    a.click("Make Highlight").press(K::Escape);
    assert_eq!(said(&a), "one two");
    assert!(a.h.query_by_label("Make Bold").is_none(), "Esc takes the bar away and leaves the row open");
}

#[test]
fn words_are_chosen_by_drawing_over_a_row_not_being_edited() {
    let mut a = App::new();
    let r = a.h.get_by_label("Quinces").rect();
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (from, to) = (r.left_center() + egui::vec2(1.0, 0.0), r.left_center() + egui::vec2(300.0, 0.0));
    for e in [Event::PointerMoved(from), button(from, true), Event::PointerMoved(from + egui::vec2(15.0, 0.0)), Event::PointerMoved(to), button(to, false)] {
        a.h.event(e);
        a.h.run_steps(1);
    }
    a.h.run_steps(2);
    let e = a.h.state().edit.as_ref().unwrap();
    assert_eq!((e.line.selected_text().as_str(), e.tools), ("Quinces", true));
    a.click("Make Bold");
    assert_eq!(a.h.state().edit.as_ref().unwrap().line.raw(), "*Quinces*");
}

#[test]
fn the_year_and_the_month_lead_to_their_days() {
    let mut a = App::new();
    let d = chrono::NaiveDate::from_ymd_opt(2025, 3, 14).unwrap();
    let day = a.h.state_mut().ws.ensure_day(d);
    a.h.state_mut().ws.insert(day, 0, "Pie");
    a.h.state_mut().go(Page::Year(2026));
    a.h.run_steps(3);
    a.click("Previous year").click("March 2025");
    assert_eq!(a.h.state().page, Page::Month(chrono::NaiveDate::from_ymd_opt(2025, 3, 1).unwrap()));
    assert!(a.h.query_by_label("Pie").is_some());
    a.click("Previous month");
    assert_eq!(a.h.state().page, Page::Month(chrono::NaiveDate::from_ymd_opt(2025, 2, 1).unwrap()));
    a.h.state_mut().go(Page::Year(2025));
    a.h.run_steps(3);
    a.click("2025-03-14");
    assert_eq!(a.h.state().page, Page::Day(d));
}

#[test]
fn a_picture_opens_by_itself() {
    let mut a = App::new();
    std::fs::create_dir_all(a.dir.path().join("assets")).unwrap();
    image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 30, 30, 255])).save(a.dir.path().join("assets/red.png")).unwrap();
    a.at("Figs").press(K::Enter).text("x");
    let k = a.h.state().edit.as_ref().unwrap().row.node;
    a.h.state_mut().ws.set_text(k, "[[file:assets/red.png][red.png]]");
    a.press(K::Escape);
    a.h.state_mut().refresh();
    a.h.run_steps(3);
    a.click("Picture of red.png");
    assert!(a.h.state().viewing.is_some());
    a.click("Larger picture").key(CTRL, K::Num0).press(K::Escape);
    assert!(a.h.state().viewing.is_none());
    // Its link opens it here too, in a title as in a row.
    let ctx = a.h.ctx.clone();
    a.h.state_mut().follow(&aleph_core::inline::Target::File("assets/red.png".into()), &ctx);
    assert!(a.h.state().viewing.is_some());
}

/// A site on this computer that counts what is asked of it.
fn a_site() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let (log, own) = (asked.clone(), at.clone());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
            let path = lines.next().unwrap().unwrap().split(' ').nth(1).unwrap().to_string();
            while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
            log.lock().unwrap().push(path.clone());
            let mut png = std::io::Cursor::new(vec![]);
            image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 90, 200, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
            let (kind, body) = match path.as_str() {
                "/tides" => ("text/html; charset=utf-8", b"<html><title>Tides</title><meta property=og:title content='High water'><meta name=description content='When to go out'><meta property=og:image content='/sea.png'><link rel=icon href='/i.png'></html>".to_vec()),
                "/planet" => ("application/json", format!(r#"{{"tiles":["{own}/week/{{z}}/{{x}}/{{y}}.pbf"]}}"#).into_bytes()),
                p if p.ends_with(".png") => ("image/png", png.into_inner()),
                _ => ("text/plain", vec![]),
            };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    (at, asked)
}

#[test]
fn a_link_shows_its_page_once_asked_and_never_before() {
    let (site, asked) = a_site();
    let data = tempfile::tempdir().unwrap();
    let mut a = App::new();
    let ctx = a.h.ctx.clone();
    a.h.state_mut().start_web(data.path(), &ctx);
    let wait = |a: &mut App, done: &dyn Fn(&App) -> bool| {
        for _ in 0..400 {
            if done(a) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            a.h.run_steps(1);
        }
        panic!("waited too long");
    };
    let url = format!("{site}/tides");
    a.at("Figs").press(K::Enter).text(&format!("See {url} ")).press(K::Escape);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(asked.lock().unwrap().is_empty(), "nothing is read before it is asked for");
    let row = a.h.state().rows.iter().find(|r| a.h.state().ws.block(r.node).content.contains("/tides")).unwrap().clone();
    a.h.state_mut().toggle_previews(&row, &ctx);
    wait(&mut a, &|a| a.h.query_by_label("Preview of High water").is_some());
    let card = a.h.state().web.cards[&url].clone();
    assert_eq!((card.about.as_str(), card.site.as_str(), card.picture), ("When to go out", "127.0.0.1", true));
    wait(&mut a, &|a| a.h.state().web.sign(&url).is_some());
    assert!(!a.file("home.org").contains("High water"), "the file holds the link alone");
    // It is there again the next time, and goes for good when taken off.
    let n = asked.lock().unwrap().len();
    let ws = Workspace::open(a.dir.path()).unwrap();
    let again = Harness::builder().build_eframe(|cc| {
        let mut b = Aleph::new(&cc.egui_ctx, ws, false);
        b.start_web(data.path(), &cc.egui_ctx);
        b
    });
    assert!(again.state().web.cards.contains_key(&url) && again.state().web.sign(&url).is_some());
    assert_eq!(asked.lock().unwrap().len(), n);
    a.click("Take the preview off");
    assert!(a.h.state().web.cards.is_empty() && a.h.query_by_label("Preview of High water").is_none());
    // With the switch on, a new link gets its own when its row is left.
    a.h.state_mut().ws.settings.set("previews", serde_json::json!({ "on": true, "sites": {} })).unwrap();
    a.at("Figs").press(K::Enter).text(&format!("Also {url}?2 "));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(asked.lock().unwrap().len(), n, "not while it is typed");
    a.press(K::Escape);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(asked.lock().unwrap().last().map(String::as_str), Some("/tides?2"));
}

#[test]
fn a_page_offers_links_for_what_says_its_name_and_a_tag_is_replaced() {
    let mut a = App::new();
    a.at("Figs").press(K::Enter).text("Ask about quinces at the market").press(K::Escape);
    let quinces = a.h.state().rows.iter().find(|r| a.h.state().ws.title(r.node) == "Quinces").unwrap().node;
    a.h.state_mut().go(Page::Node(quinces));
    a.h.run_steps(3);
    a.click("Unlinked mentions").click("Link");
    a.h.run_steps(3);
    assert!(a.h.query_by_label("Link").is_none() && a.h.state().ws.mentions(quinces).len() == 1);
    assert!(a.file("home.org").contains("][quinces]] at the market"));
    let s = a.h.state_mut();
    s.ws.add_tag(quinces, "fruit");
    s.done(None);
    s.go(Page::Tag("fruit".into()));
    a.h.run_steps(3);
    a.click("Replace…");
    a.text("orchard");
    a.h.run_steps(2);
    a.press(K::Enter);
    let s = a.h.state();
    assert_eq!(s.page, Page::Tag("orchard".into()));
    assert_eq!(s.ws.block(quinces).tags, ["orchard"]);
}

#[test]
fn a_tags_formula_builds_its_rows_text_around_what_is_typed() {
    let mut a = App::new();
    let quinces = a.h.state().rows.iter().find(|r| a.h.state().ws.title(r.node) == "Quinces").unwrap().node;
    let s = a.h.state_mut();
    s.ws.add_tag(quinces, "fruit");
    s.done(None);
    s.go(Page::Tag("fruit".into()));
    a.h.run_steps(3);
    a.click("Text: as typed");
    a.h.run_steps(2);
    let f = a.h.state().rows.iter().find(|r| a.h.state().is_formula(r.node)).unwrap().clone();
    a.h.state_mut().edit_row(&f, aleph_desktop::app::Part::Text, 1);
    a.text("\"Buy: \"&").press(K::Escape).press(K::Escape);
    a.h.state_mut().end_edit();
    let home = a.h.state().ws.home();
    a.h.state_mut().go(Page::Node(home));
    a.h.run_steps(3);
    // A tagged node is kept in the Library.
    let all = |a: &App| a.h.state().ws.texts().into_values().collect::<String>();
    assert!(all(&a).contains("* Buy: Quinces  :fruit:"));
    a.at("Buy: Quinces");
    assert_eq!(a.h.state().edit.as_ref().unwrap().line.raw(), "Quinces");
    a.press(K::End).text(" now").press(K::Escape);
    let file = all(&a);
    assert!(file.contains("* Buy: Quinces now  :fruit:") && file.contains(":TEXT: Quinces now\n"), "{file}");
}

#[test]
fn a_formula_offers_nodes_and_lists_what_it_finds() {
    let mut a = App::new();
    a.at("Figs").press(K::Enter).text("=").text("links(").text("quin");
    let (_, offers) = a.h.state().offers().unwrap();
    assert!(offers.iter().any(|o| matches!(o, aleph_desktop::app::Offer::Node(k) if a.h.state().ws.title(*k) == "Quinces")), "{offers:?}");
    a.press(K::Enter).text(")").press(K::Escape);
    a.h.state_mut().end_edit();
    let quinces = a.h.state().rows.iter().find(|r| a.h.state().ws.title(r.node) == "Quinces").unwrap().node;
    let figs = a.h.state().rows.iter().find(|r| a.h.state().ws.title(r.node) == "Figs").unwrap().node;
    let s = a.h.state_mut();
    let link = s.ws.link_to(figs);
    s.ws.set_text(quinces, &format!("Quinces {link}"));
    s.done(None);
    s.refresh();
    let f = s.rows_of_page().into_iter().find(|r| s.is_formula(r.node)).unwrap();
    s.open.insert(f.uid);
    let rows = s.rows_of_page();
    let at = rows.iter().position(|r| r.uid == f.uid).unwrap();
    assert_eq!((rows[at + 1].node, rows[at + 1].depth), (figs, f.depth + 1));
}

#[test]
fn the_finder_opens_a_tags_page() {
    for typed in ["#fru", "frui"] {
        let mut a = App::new();
        a.key(CTRL, K::K).text(typed).press(K::Enter);
        assert_eq!(a.page(), &Page::Tag("fruit".into()), "{typed}");
    }
}

#[test]
fn a_node_is_connected_to_another_and_the_way_is_kept() {
    let mut a = App::new();
    let s = a.h.state_mut();
    let of = |s: &Aleph, t: &str| s.rows.iter().find(|r| s.ws.title(r.node) == t).unwrap().node;
    let (figs, quinces, apples) = (of(s, "Figs"), of(s, "Quinces"), of(s, "Apples"));
    let [to_q, to_a] = [quinces, apples].map(|k| s.ws.link_to(k));
    s.ws.set_text(figs, &format!("Figs go with {to_q}"));
    s.ws.set_text(quinces, &format!("Quinces and {to_a}"));
    s.done(None);
    s.refresh();
    a.at("Figs go with Quinces").run("Connect to…");
    a.text("apples").press(K::Enter);
    a.h.run_steps(3);
    assert!(a.h.state().has_side() && matches!(a.page(), Page::Connect(f, t) if f == "f" && t == "a"), "{:?}", a.page());
    let q = a.h.state().trail.as_ref().unwrap();
    assert_eq!(q.paths.as_ref().unwrap()[0].stops, [figs, quinces, apples]);
    a.click("Keep");
    assert!(a.h.query_by_label("Kept: open it").is_some());
    let text: String = a.h.state().ws.texts().into_values().collect();
    assert!(text.contains(":KIND: trail\n:FROM: [[id:f][Figs go with Quinces]]\n:TO: [[id:a][Apples]]\n"), "{text}");
    assert!(text.contains("** from → [[id:f]") && text.contains("** mentions → [[id:a][Apples]]"), "{text}");
    a.click("Kept: open it").click("Answer again");
    assert_eq!(a.h.state().trail.as_ref().unwrap().paths.as_ref().unwrap().len(), 1);
    a.key(CTRL, K::Z);
    assert!(!a.h.state().ws.texts().into_values().any(|t| t.contains(":KIND: trail")));
}

const CAPTURE: Modifiers = if cfg!(target_os = "macos") { Modifiers { alt: true, ctrl: true, shift: false, mac_cmd: false, command: false } } else { Modifiers { alt: true, ..CTRL } };

impl App {
    fn today(&self) -> Vec<String> {
        let ws = &self.h.state().ws;
        ws.day(aleph_core::dates::today()).map_or(vec![], |d| ws.rows(d).map(|k| ws.title(k)).collect())
    }

    fn files(&self) -> String {
        aleph_core::Workspace::open(self.dir.path()).unwrap().roots().iter().map(|(p, _)| std::fs::read_to_string(self.dir.path().join(p)).unwrap()).collect()
    }
}

#[test]
fn a_capture_lands_in_today_and_until_then_is_nowhere() {
    let mut a = App::new();
    let page = a.h.state().page.clone();
    a.key(CAPTURE, K::Space).text("Ring the harbor #fru").press(K::Enter).text("about paint");
    a.h.state_mut().save();
    assert_eq!(a.today(), Vec::<String>::new());
    assert!(!a.files().contains("harbor") && a.h.state().ws.tagged("fruit").is_empty());
    // One row: these make no other and move nothing.
    a.press(K::Tab).key(Modifiers::SHIFT, K::Enter).text("!");
    a.key(CTRL, K::Enter).key(Modifiers::ALT, K::Enter).text("before noon").press(K::Enter);
    assert!(a.h.state().capture.is_none());
    assert_eq!(a.today(), ["Ring the harbor about paint!"]);
    let app = a.h.state();
    let ws = &app.ws;
    let k = ws.tagged("fruit")[0];
    assert_eq!((ws.block(k).note.as_str(), ws.block(k).task), ("before noon", Some(aleph_core::org::Task::Todo)));
    // The main window is as it was, and one undo takes the capture back.
    assert!(app.page == page && !app.capturing);
    a.key(CTRL, K::Z);
    assert_eq!(a.today(), Vec::<String>::new());
}

#[test]
fn a_capture_put_away_comes_back_and_a_deleted_one_does_not() {
    let mut a = App::new();
    a.at("Apples").text(" and more");
    a.key(CAPTURE, K::Space).text("half a tho").press(K::Escape);
    assert!(a.h.state().capture.is_none() && a.today().is_empty());
    // An undo in the outline is about the outline.
    a.key(CTRL, K::Z);
    assert!(a.rows().contains(&"Apples".to_string()));
    a.key(CAPTURE, K::Space).text("ught").key(CTRL, K::Z).key(CTRL, K::Z).key(CTRL, K::Z);
    assert!(a.h.state().capture.is_some());
    a.text("ught").press(K::Escape).key(CAPTURE, K::Space);
    let line = a.h.state().capture.as_ref().map(|_| a.h.state().drafts.values().next().unwrap()["content"].clone());
    assert_eq!(line.unwrap(), "half a thought");
    a.text(" /del").press(K::Enter);
    assert!(a.h.state().capture.is_none() && a.h.state().drafts.is_empty() && a.today().is_empty());
    // A blank one lands nothing.
    a.key(CAPTURE, K::Space).press(K::Backspace).press(K::Enter);
    assert!(a.h.state().capture.is_none() && a.today().is_empty());
}

#[test]
fn a_row_takes_the_tag_its_parents_tag_gives_children() {
    let mut a = App::new();
    let app = a.h.state_mut();
    let (fruit, pears) = (app.ws.tag_node("fruit").unwrap(), app.ws.find("p").unwrap());
    app.ws.ensure_tag("seed");
    app.ws.set_setting(fruit, "CHILDREN", Some("seed"));
    app.ws.add_tag(pears, "fruit");
    app.done(None);
    app.go_node(pears);
    a.h.run_steps(3);
    a.at("Conference").press(K::Enter).text("Pips");
    assert_eq!(a.h.state().ws.tagged("seed").len(), 1);
    // Left empty it goes, tag and all.
    a.press(K::Enter).press(K::Escape);
    assert_eq!(a.h.state().ws.tagged("seed").len(), 1);
    a.at("Pips").press(K::Enter).press(K::Backspace);
    assert_eq!(a.h.state().ws.tagged("seed").len(), 1);
    assert_eq!(a.rows(), ["Conference", "Pips"]);
    assert!(a.h.state().ws.trash().is_empty());
}

#[test]
fn a_pin_opens_its_rows_in_place_drags_and_has_its_own_menu() {
    let mut a = App::new();
    for name in ["Pears", "Apples", "Figs"] {
        a.at(name).run("Pin to sidebar");
    }
    a.press(K::Escape).press(K::Escape);
    let order = |a: &App| -> Vec<String> {
        let ws = &a.h.state().ws;
        ws.rows(ws.root("favorites.org").unwrap()).map(|k| ws.title(k)).collect()
    };
    let named = |a: &App, name: &str| a.h.get_all_by_label(name).map(|n| n.rect()).find(|r| r.left() < 100.0);
    assert_eq!(order(&a), ["Pears", "Apples", "Figs"]);
    // The bullet opens its rows; the name opens the page.
    assert!(named(&a, "Pears").is_some() && a.h.query_by_label("Unfold Conference in the sidebar").is_none());
    a.click("Unfold Pears in the sidebar");
    let sub = a.h.get_all_by_label("Conference").map(|n| n.rect()).find(|r| r.left() < 100.0).expect("its row in the sidebar");
    let figs = named(&a, "Figs").unwrap();
    assert!(sub.top() < figs.top() && matches!(a.page(), Page::Node(k) if *k == a.h.state().ws.home()));

    // Up past the others, one undo step, and the press opens nothing.
    let to = named(&a, "Pears").unwrap();
    let (from, up) = (figs.center(), to.top() + 3.0);
    a.h.event(Event::PointerMoved(from));
    a.h.event(Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    a.h.run_steps(2);
    for i in 1..=8 {
        a.h.event(Event::PointerMoved(egui::pos2(from.x, from.y + (up - from.y) * i as f32 / 8.0)));
        a.h.run_steps(1);
    }
    a.h.event(Event::PointerButton { pos: egui::pos2(from.x, up), button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    a.h.run_steps(20);
    assert_eq!(order(&a), ["Figs", "Pears", "Apples"]);
    assert!(named(&a, "Figs").unwrap().top() < named(&a, "Pears").unwrap().top());
    assert!(matches!(a.page(), Page::Node(k) if *k == a.h.state().ws.home()));
    a.key(CTRL, K::Z);
    assert_eq!(order(&a), ["Pears", "Apples", "Figs"]);

    // A pin's menu is the node's, with no Delete; a row under it keeps Delete.
    let menu = |a: &mut App, at: egui::Pos2| {
        a.h.event(Event::PointerMoved(at));
        for pressed in [true, false] {
            a.h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
            a.h.run_steps(2);
        }
        let app = a.h.state();
        let r = app.targets()[0].clone();
        let names: Vec<&str> = app.row_actions(&r).iter().map(|x| x.name).collect();
        (app.ws.title(r.node), names.contains(&"Delete block"), names.contains(&"Unpin from sidebar"))
    };
    let at = named(&a, "Figs").unwrap().center();
    assert_eq!(menu(&mut a, at), ("Figs".into(), false, true));
    a.text("unpin").press(K::Enter);
    assert_eq!(order(&a), ["Pears", "Apples"]);
    let at = named(&a, "Conference").unwrap().center();
    assert_eq!(menu(&mut a, at), ("Conference".into(), true, false));
    a.press(K::Escape);

    let at = named(&a, "Conference").unwrap().center();
    a.h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        a.h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    a.h.run_steps(4);
    assert!(matches!(a.page(), Page::Node(k) if a.h.state().ws.title(*k) == "Conference"));
    // Recent lists it now, and a click on its head folds the list.
    a.click("Pinned");
    assert!(a.h.query_by_label("Fold Pears in the sidebar").is_none());
}

#[test]
fn a_name_and_two_colons_make_a_field() {
    let mut a = App::new();
    let fields = |a: &App, id: &str| -> Vec<(String, Vec<String>)> {
        let ws = &a.h.state().ws;
        ws.own_fields(ws.find(id).unwrap()).into_iter().map(|f| (f.name, f.values)).collect()
    };
    // Alone in its row: the row goes, and the field asks for its value.
    a.at("Pears").key(CTRL, K::ArrowDown);
    a.at("Conference").press(K::Enter);
    for c in ["o", "r", "i", "g", "i", "n", ":", ":"] {
        a.text(c);
    }
    assert_eq!(a.rows(), ["Pears", "\tConference", "Apples", "Figs", "Quinces"]);
    a.text("Tuscany").press(K::Enter).press(K::Escape);
    assert_eq!(fields(&a, "p"), [("origin".into(), vec!["Tuscany".to_string()])]);
    // With text after it, the row is the value, and keeps its id.
    a.at("Conference").press(K::Home).text("kind:").text(":");
    assert_eq!(a.rows(), ["Pears", "Apples", "Figs", "Quinces"]);
    assert!(fields(&a, "p").contains(&("kind".into(), vec!["Conference".to_string()])));
    let home = a.file("home.org");
    assert!(home.contains(":ID: c\n") && home.contains("][kind]]\n"), "{home}");
    a.key(CTRL, K::Z);
    assert_eq!(a.rows()[1], "\tkind::Conference");
    a.key(CTRL, K::Z);
    // A field with a value already, and a row of the Notebook itself, stay text.
    a.at("Conference").press(K::Home).text("origin:").text(":");
    assert_eq!(a.rows()[1], "\torigin::Conference");
    a.at("Figs").text(":").text(":");
    assert!(a.rows().contains(&"Figs::".to_string()));
}

#[test]
fn a_comma_for_the_decimals_is_typed_and_shown_and_a_year_shows_its_tags_properties() {
    let mut a = App::new();
    a.h.state_mut().open_settings(aleph_desktop::settings::Section::Workspace);
    a.h.run_steps(3);
    a.click("Decimal mark: 1,5");
    a.h.state_mut().pane = None;
    assert_eq!(a.h.state().ws.settings.marks().decimal, ',');
    a.at("Figs").press(K::Enter).text("=").text("SUM(1,5;2)");
    a.at("Apples");
    assert!(a.file("home.org").contains("* =SUM(1.5;2)\n"));
    let ws = &a.h.state().ws;
    let row = ws.keys().find(|k| ws.block(*k).kind.as_deref() == Some("formula")).unwrap();
    assert_eq!(ws.value_of(row).show(), "3,5");
    // It is edited as it was typed.
    let raw = a.h.state().line_of(row, Part::Text).raw();
    assert_eq!(raw, "=SUM(1,5;2)");
    a.h.state_mut().go(Page::Year(2026));
    a.h.state_mut().open_settings(aleph_desktop::settings::Section::Calendar);
    a.h.run_steps(3);
    a.click("Tag for every year: None").click("#fruit");
    a.h.state_mut().pane = None;
    a.h.run_steps(3);
    a.click("Value of state").text("gre").press(K::Enter);
    assert!(a.file("calendar/2026.org").contains("green"));
}

#[test]
fn a_wrong_word_is_marked_and_mended_from_its_menu() {
    let mut a = App::new();
    let dir = a.dir.path().join("data/dictionaries");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pl.aff"), "SET UTF-8\nTRY aeiouprs\n").unwrap();
    std::fs::write(dir.join("pl.dic"), "3\npears\napples\nfigs\n").unwrap();
    let data = a.dir.path().join("data");
    let app = a.h.state_mut();
    app.start_spell(&data);
    app.spell.chosen = Some(vec!["pl".into()]);
    app.ws.settings.set("spellcheck", serde_json::json!(true)).unwrap();
    a.at("Pears").text(" peers here");
    let line = |a: &App| a.h.state().edit.as_ref().unwrap().line.clone();
    let start = std::time::Instant::now();
    while a.h.state().spell.wrong(&line(&a)).is_empty() {
        assert!(start.elapsed().as_secs() < 10, "the dictionary never opened");
        a.h.step();
    }
    // The first word is right with its capital; the last is still being typed.
    assert!(a.h.state().spell.wrong(&line(&a)).iter().eq(&[6..11_usize; 1]));
    let at = a.h.state().caret_at.unwrap() - egui::vec2(52.0, 10.0);
    a.h.event(Event::PointerMoved(at));
    a.h.run_steps(2);
    for pressed in [true, false] {
        a.h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        a.h.run_steps(2);
    }
    a.click("pears");
    assert_eq!(line(&a).raw(), "Pears pears here");
    a.key(CTRL, K::Z);
    assert_eq!(line(&a).raw(), "Pears peers here");
    a.h.state_mut().keep_word("peers");
    assert!(!a.h.state().spell.wrong(&line(&a)).contains(&(6..11)));
    assert_eq!(std::fs::read_to_string(dir.join("words.txt")).unwrap(), "peers\n");
}
