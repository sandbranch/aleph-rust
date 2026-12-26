//! The Map's search of the world and where nodes are made, against a stand-in
//! for Photon and Nominatim on this computer: nothing here reaches the web.

use aleph_core::Workspace;
use aleph_desktop::app::{Aleph, Page};
use aleph_desktop::whereabouts::Here;
use eframe::egui::{self, Event, Key as K, Modifiers};
use egui_kittest::{Harness, kittest::Queryable};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HOME: &str = "#+title: Home\n* Pears\n:PROPERTIES:\n:ID: p\n:END:\n";

/// Answers as the two services do, and keeps what was asked.
fn services() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0; 4096];
            let n = c.read(&mut b).unwrap_or(0);
            let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_string();
            let body = if line.contains("/api/") {
                r#"{"features":[{"geometry":{"coordinates":[-8.6062,41.1473]},"properties":{"name":"Rua das Flores","type":"street","osm_key":"highway","osm_value":"residential","city":"Porto","country":"Portugal"}}]}"#
            } else if line.contains("zoom=3&") {
                r#"{"lat":"39.66","lon":"-8.13","address":{"country":"Portugal"}}"#
            } else if line.contains("zoom=10&") {
                r#"{"lat":"41.15","lon":"-8.61","address":{"city":"Porto","country":"Portugal"}}"#
            } else {
                r#"{"lat":"41.147","lon":"-8.606","address":{"road":"Rua das Flores","suburb":"Ribeira","city":"Porto","country":"Portugal"}}"#
            };
            kept.lock().unwrap().push(line);
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (base, asked)
}

fn app() -> (Harness<'static, Aleph>, tempfile::TempDir, Arc<Mutex<Vec<String>>>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), HOME).unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let (base, asked) = services();
    let mut h = Harness::builder().with_size([1100.0, 800.0]).build_eframe(|cc| {
        let mut a = Aleph::new(&cc.egui_ctx, ws, false);
        a.streets = Some(false);
        (a.world.photon, a.world.nominatim) = (base.clone(), base.clone());
        a
    });
    h.run_steps(3);
    (h, dir, asked)
}

fn until(h: &mut Harness<'static, Aleph>, what: &str, f: impl Fn(&Aleph) -> bool) {
    let start = Instant::now();
    while !f(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn chain(a: &Aleph, name: &str) -> Vec<String> {
    let k = a.ws.pins().iter().map(|p| p.key).find(|k| a.ws.title(*k) == name).unwrap();
    a.ws.place_chain(k).into_iter().map(|k| a.ws.title(k)).collect()
}

#[test]
fn a_street_is_found_only_after_a_yes_and_joins_your_places_with_its_city() {
    let (mut h, _dir, asked) = app();
    h.state_mut().go(Page::Map);
    h.run_steps(3);
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run_steps(3);
    h.event(Event::Text("Rua das".into()));
    h.run_steps(60);
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked before a yes");
    h.get_by_label_contains("Search the world\u{2026}").click();
    h.run_steps(3);
    h.get_by_label("Search the world").click();
    let start = Instant::now();
    while h.query_by_label_contains("Rua das Flores").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "the street never came");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    let first = asked.lock().unwrap()[0].clone();
    assert!(first.contains("q=Rua+das&limit=6&lat="), "{first}");
    h.get_by_label_contains("Rua das Flores").click();
    h.run_steps(4);
    h.get_by_label("Add to your places").click();
    until(&mut h, "the street is a place", |a| !a.ws.pins().is_empty());
    assert_eq!(chain(h.state(), "Rua das Flores"), ["Rua das Flores", "Ribeira", "Porto", "Portugal"]);
}

#[test]
fn a_new_row_says_where_it_was_made_and_the_place_is_asked_for_once() {
    let (mut h, dir, asked) = app();
    let a = h.state_mut();
    a.world.made = true;
    a.world.stand(Here::At { lat: 41.1471, lon: -8.6061, within: 20.0 });
    let row = a.rows.iter().find(|r| a.ws.title(r.key) == "Pears").unwrap().clone();
    a.edit_row(&row, aleph_desktop::app::Part::Text, usize::MAX);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::NONE, K::Enter);
    h.run_steps(2);
    h.event(Event::Text("Plums".into()));
    h.run_steps(2);
    let plums = |a: &Aleph| a.ws.keys().find(|k| a.ws.title(*k) == "Plums").unwrap();
    until(&mut h, "Plums has a place", |a| !a.ws.made_in(plums(a)).is_empty());
    let a = h.state();
    let names: Vec<_> = a.ws.made_in(plums(a)).into_iter().map(|k| a.ws.title(k)).collect();
    assert_eq!(names, ["Ribeira", "Porto", "Portugal"]);
    // The row that was there already says nothing.
    assert!(a.ws.made_in(a.ws.find("p").unwrap()).is_empty());
    let so_far = asked.lock().unwrap().len();
    h.key_press_modifiers(Modifiers::NONE, K::Enter);
    h.run_steps(2);
    h.event(Event::Text("Melons".into()));
    h.run_steps(4);
    let a = h.state();
    let melons = a.ws.keys().find(|k| a.ws.title(*k) == "Melons").unwrap();
    assert!(!a.ws.made_in(melons).is_empty());
    assert_eq!(asked.lock().unwrap().len(), so_far, "a place known is not looked up again");
    h.state_mut().save();
    let text = std::fs::read_to_string(dir.path().join("home.org")).unwrap();
    assert_eq!(text.matches(":MADE_AT: [[id:").count(), 2, "{text}");
}

#[test]
fn nothing_is_recorded_while_it_is_off() {
    let (mut h, _dir, asked) = app();
    let a = h.state_mut();
    let home = a.ws.home();
    a.ws.insert(home, 0, "Plums");
    a.done(None);
    h.run_steps(10);
    h.state_mut().world.made = true;
    h.state_mut().world.stand(Here::At { lat: 41.1471, lon: -8.6061, within: 20.0 });
    h.run_steps(10);
    let a = h.state();
    assert!(a.ws.keys().all(|k| a.ws.made_in(k).is_empty()) && asked.lock().unwrap().is_empty());
}
