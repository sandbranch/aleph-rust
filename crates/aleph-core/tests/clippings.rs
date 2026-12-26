//! Clippings of a PDF: their places, their order, and what the file says.

use aleph_core::Workspace;
use aleph_core::clippings::{Place, find_passage, passage_text};

#[test]
fn a_place_reads_and_writes_as_org_noter_has_it() {
    for (text, page, top, left) in [("3", 3, None, None), ("(3 . 0.4213)", 3, Some(0.4213), None), ("(12 0.5000 . 0.1100)", 12, Some(0.5), Some(0.11))] {
        let p = Place::read(text).unwrap();
        assert_eq!((p.page, p.top, p.left, p.write().as_str()), (page, top, left, text));
    }
    for bad in ["", "0", "(0 . 0.5)", "(3 0.5)", "three", "(3 . x)"] {
        assert_eq!(Place::read(bad), None, "{bad}");
    }
    assert_eq!(Place { page: 2, top: Some(1.7), left: None }.write(), "(2 . 1.0000)");
}

#[test]
fn a_passage_is_one_paragraph_and_is_found_again() {
    assert_eq!(passage_text("The clin-\nker  hull\r\nis Lap-\nStrake "), "The clinker hull is Lap- Strake");
    let page: Vec<char> = "1\nThe clin-\nker hull is laid\nplank over plank.".chars().collect();
    let (a, b) = find_passage(&page, "the clinker hull is laid plank").unwrap();
    assert_eq!(page[a..b].iter().collect::<String>(), "The clin-\nker hull is laid\nplank");
    // An end edited since still leaves its start to go by.
    assert!(find_passage(&page, "The clinker hull is laid plank and then some words of my own").is_some());
    assert!(find_passage(&page, "carvel").is_none() && find_passage(&page, " - ").is_none());
}

/// A clipping with a tag is filed in the Library, and a line stands for it.
fn read(dir: &std::path::Path) -> String {
    let library = std::fs::read_dir(dir.join("library")).unwrap();
    library.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()).collect()
}

#[test]
fn clippings_stand_in_the_order_of_their_pages() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), "#+title: Home\n* The manual [[file:assets/manual.pdf][manual.pdf]]\n:PROPERTIES:\n:ID: m\n:END:\n** Mine\n:PROPERTIES:\n:ID: n\n:END:\n").unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    ws.ensure_tag("clipping");
    ws.set_clip_tag(Some("clipping"));
    let host = ws.find("m").unwrap();
    for (page, top, text) in [(3, 0.5, "Third"), (1, 0.2, "First"), (3, 0.1, "Second *starred*"), (9, 0.0, "Last")] {
        ws.clip_passage(host, text, Place { page, top: Some(top), left: None }, "assets/manual.pdf").unwrap();
    }
    ws.commit(None);
    ws.save().unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let host = ws.find("m").unwrap();
    let rows: Vec<String> = ws.rows(host).map(|k| ws.title(k)).collect();
    assert_eq!(rows, ["Mine", "First", "Second *starred*", "Third", "Last"]);
    let text = read(dir.path());
    assert!(text.contains(":KIND: quote\n") && text.contains(":NOTER_PAGE: (1 . 0.2000)\n:NOTER_DOCUMENT: assets/manual.pdf\n:END:\n#+begin_quote\nFirst\n#+end_quote\n"), "{text}");
    let list = ws.clippings("assets/manual.pdf", Some(host));
    assert_eq!(list.len(), 4);
    assert!(list.iter().any(|c| c.1 == "Second *starred*"));
    // A quote edited keeps its text in its block, whatever stands around it.
    let mut ws = ws;
    let third = ws.rows(host).map(|k| ws.shown(k)).find(|k| ws.title(*k) == "Third").unwrap();
    ws.set_note(third, "Mine to keep");
    ws.set_text(third, "The third");
    ws.commit(None);
    ws.save().unwrap();
    let text = read(dir.path());
    assert!(text.contains("#+begin_quote\nThe third\n#+end_quote\nMine to keep\n") && !text.contains("Third"), "{text}");
    assert_eq!((ws.title(third).as_str(), ws.block(third).note.as_str()), ("The third", "Mine to keep"));
    let (k, ..) = list[0];
    assert_eq!(ws.block(k).tags, ["clipping"]);
    let line = ws.rows(host).nth(1).unwrap();
    assert_eq!(ws.clip_source(line), Some((host, "assets/manual.pdf".into())));
    assert_eq!(ws.setting(host, "NOTER_DOCUMENT").as_deref(), Some("assets/manual.pdf"));
}
