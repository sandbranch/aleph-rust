//! Keys, letters, clicks, drags and pastes at random, into the whole app on a
//! copy of the sample. Nothing may panic, and the files have to hold the
//! outline the window shows. A few runs go with the tests; more with
//! `MONKEY=400 cargo test --release --test monkey` (`MONKEY_AT=17` for one).

use aleph_core::{Key, Workspace};
use aleph_desktop::actions::ACTIONS;
use aleph_desktop::app::{Aleph, Part};
use eframe::egui::{self, Event, ImeEvent, Key as K, Modifiers, MouseWheelUnit, PointerButton, TouchPhase, pos2, vec2};
use egui_kittest::Harness;
use std::path::Path;
use std::sync::{Arc, Mutex, atomic::Ordering};

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.roll(all.len())].clone()
    }
}

const KEYS: [K; 20] = [K::Enter, K::Enter, K::Tab, K::Backspace, K::Backspace, K::Delete, K::ArrowUp, K::ArrowDown, K::ArrowDown, K::ArrowLeft, K::ArrowRight, K::Home, K::End, K::Escape, K::Space, K::PageDown, K::PageUp, K::F2, K::Period, K::Slash];
const SAID: [&str; 26] = ["a", "boat ", "@", "#", "/", "[] ", "=", "name:: ", "```", "*b* ", "~c~", "=SUM(ABOVE)", "{=1+", "}", "é", "👩‍👩‍👧", "日本", "ب", "[[", "]]", "https://example.org ", "3 May", ":tag:", "TODO ", "* ", "(("];
const PASTED: [&str; 6] = ["one line", "- a\n  - b\n- c", "* Org\n** Under\n:PROPERTIES:\n:ID: x\n:END:\n", "a\tb\n1\t2", "", "\n\n# A heading\n\ntext [link](https://example.org)\n"];

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let at = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() { copy(&e.path(), &at) } else { std::fs::copy(e.path(), at).map(|_| ()).unwrap() }
    }
}

/// An outline as it reads, whatever its lines.
fn outline(ws: &Workspace) -> Vec<(String, usize, String, String)> {
    let line = |k: Key| (ws.level_of(k), ws.block(k).content.trim().to_string(), format!("{:?} {:?} {}", ws.block(k).tags, ws.block(k).task, ws.block(k).note));
    let mut files = ws.roots();
    files.sort();
    files.into_iter().flat_map(|(path, root)| ws.subtree(root).into_iter().map(line).map(move |(l, c, r)| (path.clone(), l, c, r)).collect::<Vec<_>>()).collect()
}

fn run(seed: u64, steps: usize, log: &Mutex<Vec<String>>) {
    let dir = tempfile::tempdir().unwrap();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample"), dir.path());
    let ws = Workspace::open(dir.path()).unwrap();
    let mut h = Harness::builder().with_size([1000.0, 700.0]).with_os(egui::os::OperatingSystem::Nix).build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
    h.run_steps(2);
    let first = outline(&h.state().ws);
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
    let letters: Vec<K> = K::ALL.iter().copied().filter(|k| k.name().len() == 1).collect();
    for step in 1..=steps {
        let mut events = vec![];
        let some = |d: &mut Dice| match d.roll(6) {
            0 => Modifiers::SHIFT,
            1 => ctrl,
            2 => ctrl | Modifiers::SHIFT,
            3 => Modifiers::ALT,
            _ => Modifiers::NONE,
        };
        let press = |k: K, m: Modifiers, down: bool| Event::Key { key: k, physical_key: None, pressed: down, repeat: false, modifiers: m };
        match dice.roll(20) {
            0..6 => events.push(Event::Text(dice.of(&SAID).into())),
            6..11 => {
                let (k, m) = (dice.of(&KEYS), some(&mut dice));
                events.extend([press(k, m, true), press(k, m, false)]);
            }
            11..13 => {
                let (k, m) = (dice.of(&letters), if dice.roll(3) == 0 { ctrl | Modifiers::SHIFT } else { ctrl });
                events.extend([press(k, m, true), press(k, m, false)]);
            }
            13..17 => {
                // Most of what there is to press is in the page.
                let at = if dice.roll(4) == 0 { pos2(dice.roll(1000) as f32, dice.roll(700) as f32) } else { pos2(260.0 + dice.roll(500) as f32, 60.0 + dice.roll(620) as f32) };
                let to = if dice.roll(3) == 0 { at + vec2(dice.roll(300) as f32 - 150.0, dice.roll(300) as f32 - 150.0) } else { at };
                let button = if dice.roll(5) == 0 { PointerButton::Secondary } else { PointerButton::Primary };
                let m = if dice.roll(5) == 0 { some(&mut dice) } else { Modifiers::NONE };
                for _ in 0..=usize::from(dice.roll(6) == 0) {
                    events.push(Event::PointerMoved(at));
                    events.push(Event::PointerButton { pos: at, button, pressed: true, modifiers: m });
                    if at != to {
                        events.extend([Event::PointerMoved(at.lerp(to, 0.5)), Event::PointerMoved(to)]);
                    }
                    events.push(Event::PointerButton { pos: to, button, pressed: false, modifiers: m });
                }
            }
            17 => events.push(Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(0.0, dice.roll(21) as f32 - 10.0), modifiers: some(&mut dice), phase: TouchPhase::Move }),
            18 => events.push(match dice.roll(4) {
                0 => Event::Copy,
                1 => Event::Cut,
                _ => Event::Paste(dice.of(&PASTED).into()),
            }),
            _ => events.extend([Event::Ime(ImeEvent::Preedit { text: "にほ".into(), active_range_chars: None }), Event::Ime(ImeEvent::Commit("日本".into()))]),
        }
        // Often into a row, and now and then an action by its name, as from the list of them.
        if dice.roll(6) == 0 {
            let app = h.state_mut();
            if app.capture.is_none() && !app.rows.is_empty() {
                let row = app.rows[dice.roll(app.rows.len())].clone();
                let caret = dice.roll(12);
                log.lock().unwrap().push(format!("{step}: into {:?} at {caret}", app.ws.block(row.key).content));
                app.edit_row(&row, Part::Text, caret);
            }
        } else if dice.roll(6) == 0 {
            let id = ACTIONS[dice.roll(ACTIONS.len())].id;
            log.lock().unwrap().push(format!("{step}: {id}"));
            let ctx = h.ctx.clone();
            h.state_mut().run(id, &ctx);
        }
        log.lock().unwrap().push(format!("{step}: {events:?}"));
        for e in events {
            h.event(e);
            h.run_steps(1);
        }
        h.run_steps(1);
        if step % 40 == 0 || step == steps {
            h.state_mut().save();
            let shown = outline(&h.state().ws);
            let kept = outline(&Workspace::open(dir.path()).unwrap());
            if let Some((a, b)) = shown.iter().zip(&kept).find(|(a, b)| a != b) {
                panic!("the window has {a:?}\nthe files have {b:?}");
            }
            assert_eq!(shown.len(), kept.len(), "as many rows in the window as in the files");
            if std::env::var_os("MONKEY_SAYS").is_some() {
                let new = shown.iter().filter(|r| !first.contains(r)).count();
                println!("seed {seed} step {step}: {} rows, {new} changed, on {:?}, editing {}, asking {}", shown.len(), h.state().page, h.state().edit.is_some(), h.state().asking.is_some());
            }
        }
    }
}

#[test]
fn nothing_pressed_breaks_it() {
    aleph_desktop::outside::SHUT.store(true, Ordering::Relaxed);
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let seeds: Vec<u64> = match number("MONKEY_AT") {
        Some(one) => vec![one],
        None => (1..=number("MONKEY").unwrap_or(4)).collect(),
    };
    let next = Mutex::new(seeds.into_iter());
    let broken = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some(seed) = next.lock().unwrap().next() else { return };
                    let log = Arc::new(Mutex::new(vec![]));
                    let steps = number("MONKEY_STEPS").unwrap_or(300) as usize;
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(seed, steps, &log))).is_err() {
                        let log = log.lock().unwrap_or_else(|e| e.into_inner());
                        let last: Vec<String> = log.iter().rev().take(6).rev().map(|l| l.chars().take(400).collect()).collect();
                        broken.lock().unwrap().push(format!("seed {seed}, after\n  {}", last.join("\n  ")));
                    }
                }
            });
        }
    });
    let broken = broken.into_inner().unwrap();
    assert!(broken.is_empty(), "{} runs broke:\n{}", broken.len(), broken.join("\n"));
}
