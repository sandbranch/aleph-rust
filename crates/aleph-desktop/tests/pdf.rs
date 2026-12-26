//! The PDF viewer through the app, on the sample's own PDF.

use aleph_core::Workspace;
use aleph_desktop::app::Aleph;
use aleph_desktop::pdf::{Link, letters};
use eframe::egui::{self, Event, Key as K, Modifiers, PointerButton, pos2};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::PathBuf;

fn sample() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sample/assets/steaming.pdf")
}

#[test]
fn letters_come_with_their_places_and_links_with_their_pages() {
    let pdf = hayro::hayro_syntax::Pdf::new(std::fs::read(sample()).unwrap()).unwrap();
    let l = letters(&pdf, 1);
    let text = l.text(0, usize::MAX);
    assert!(text.starts_with("The box\nFour meters of drain pipe, a kettle, and rags at both\nends make"), "{text}");
    let at = text.find("dowels").unwrap();
    let boxes = l.lines(at, at + 6);
    assert_eq!(boxes.len(), 1);
    // The gap a point is nearest to, from either side of a letter.
    assert_eq!(l.at(boxes[0].left_center() + egui::vec2(0.5, 0.0)), Some(at));
    assert_eq!(l.at(boxes[0].right_center()), Some(at + 6));
    let of = |p| letters(&pdf, p).links.into_iter().map(|l| l.1).collect::<Vec<_>>();
    assert!(matches!(of(0)[..], [Link::Page(1, _), Link::Page(2, _)]), "{:?}", of(0));
    assert_eq!(of(2), [Link::Web("https://example.org/larch".into())]);
}

#[test]
fn a_passage_is_clipped_and_leads_back() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::copy(sample(), dir.path().join("assets/steaming.pdf")).unwrap();
    std::fs::write(dir.path().join("assets/broken.pdf"), "%PDF-1.4\nnothing").unwrap();
    std::fs::write(dir.path().join("home.org"), "#+title: Home\n* Guide [[file:assets/steaming.pdf][steaming.pdf]]\n:PROPERTIES:\n:ID: g\n:END:\n").unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let mut h = Harness::builder().with_size([1200.0, 900.0]).build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
    let wait = |h: &mut Harness<Aleph>, until: &dyn Fn(&Harness<Aleph>) -> bool| {
        for _ in 0..500 {
            h.step();
            if until(h) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("it never came");
    };
    // Its first page shows in the row, and a press on it opens it.
    wait(&mut h, &|h| h.query_by_label_contains("Picture of Guide").is_some());
    h.get_by_label_contains("Picture of Guide").click();
    h.run_steps(3);
    wait(&mut h, &|h| h.query_by_label("Find in the PDF").is_some());
    // Typing goes to it and not to the page under it.
    h.key_press_modifiers(Modifiers::COMMAND, K::F);
    h.run_steps(2);
    h.event(Event::Text("lignin".into()));
    wait(&mut h, &|h| h.query_by_label("1 of 1").is_some());
    h.run_steps(10);

    // Drawn over, words can be clipped: the one found stands 160 under the top of the pages.
    let from = pos2(200.0, 16.0 + 46.0 + 1.0 + 165.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.event(Event::PointerMoved(from));
    h.event(button(from, true));
    h.run_steps(2);
    for i in 1..=6 {
        h.event(Event::PointerMoved(from + egui::vec2(140.0 * i as f32, 0.0)));
        h.run_steps(1);
    }
    h.event(button(from + egui::vec2(840.0, 0.0), false));
    h.run_steps(3);
    h.get_by_label("Clip").click();
    h.run_steps(3);
    let ws = &h.state().ws;
    let host = ws.find("g").unwrap();
    let clips = ws.clippings("assets/steaming.pdf", Some(host));
    assert_eq!(clips.len(), 1);
    assert!(clips[0].1.contains("the lignin stays stiff"), "{:?}", clips[0]);
    assert_eq!(clips[0].2.page, 2);
    assert_eq!(ws.rows(host).count(), 1);

    // Escape lets go of the words, then closes; the clipping opens it again at its page.
    for _ in 0..2 {
        h.key_press(K::Escape);
        h.run_steps(2);
    }
    assert!(h.state().reader.is_none());
    let (host, clip) = (h.state().ws.find("g").unwrap(), h.state().ws.clippings("assets/steaming.pdf", None)[0].0);
    let ctx = h.ctx.clone();
    h.state_mut().read_pdf(host, "assets/steaming.pdf", Some(clip), &ctx);
    wait(&mut h, &|h| h.state().reader.as_ref().is_some_and(|r| r.page == 1));
    // One that can't be read says so and takes nothing down.
    h.state_mut().read_pdf(host, "assets/broken.pdf", None, &ctx);
    h.run_steps(20);
    std::thread::sleep(std::time::Duration::from_millis(100));
    h.run_steps(3);
    h.key_press(K::Escape);
    h.run_steps(2);
    assert!(h.state().reader.is_none());
}
