//! Dates in words and repeating stamps, against what Aleph answers
//! (`tools/dates.mts`).

use aleph_core::org::Task;
use aleph_core::when::{Repeat, When, move_on, read_repeat, read_time, read_words};
use aleph_core::{Workspace, when};
use chrono::{NaiveDateTime, Timelike};
use serde_json::{Value, json};

/// Aleph hears `15h` as fifteen hours from now, `tomorrow 15h` not at all, and
/// `last friday` as the coming one. Here they are three in the afternoon, and
/// the Friday that was.
const OURS: [&str; 3] = ["15h", "tomorrow 15h", "last friday"];

fn asked() -> Value {
    serde_json::from_str(include_str!("fixtures/dates.json")).unwrap()
}

fn now(v: &Value) -> NaiveDateTime {
    v["now"].as_str().unwrap().parse().unwrap()
}

/// The value as Aleph's index keeps it.
fn said(w: When) -> String {
    let p = |p: when::Point| p.time.map_or(p.day.to_string(), |t| format!("{}T{}", p.day, t.format("%H:%M")));
    w.end.map_or(p(w.start), |e| format!("{}/{}", p(w.start), p(e)))
}

#[test]
fn dates_in_words_are_read_as_aleph_reads_them() {
    let all = asked();
    let (mut n, mut wrong) = (0, vec![]);
    for at in all["typed"].as_array().unwrap() {
        for (text, want) in at["reads"].as_object().unwrap().iter().filter(|(t, _)| !OURS.contains(&t.as_str())) {
            n += 1;
            let got = json!(read_words(text, now(at)).map(said));
            if got != *want {
                wrong.push(format!("{} {text:?}: {got}, Aleph {want}", at["now"]));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.join("\n"));
    let at = "2026-03-18T10:00:00".parse().unwrap();
    assert_eq!(OURS.map(|t| said(read_words(t, at).unwrap())), ["2026-03-18T15:00", "2026-03-19T15:00", "2026-03-13"]);
}

#[test]
fn repeats_move_as_aleph_moves_them() {
    let all = asked();
    for at in all["moved"].as_array().unwrap() {
        for (text, want) in at["to"].as_object().unwrap() {
            assert_eq!(json!(move_on(text, now(at))), *want, "{text} at {}", at["now"]);
        }
    }
    for (text, want) in all["repeats"].as_object().unwrap() {
        let (rest, r) = read_repeat(text);
        assert_eq!(json!([rest, r.map(|r| r.org())]), *want, "{text}");
    }
    for (cookies, want) in all["words"].as_object().unwrap() {
        assert_eq!(json!(Repeat::of(cookies).map(|r| r.words())), *want, "{cookies}");
    }
    for c in all["cookies"].as_array().unwrap() {
        assert_eq!(Repeat::put(c[0].as_str().unwrap(), Repeat::of(c[1].as_str().unwrap())), c[2], "{c}");
    }
}

#[test]
fn times_and_stamps_are_written_as_aleph_writes_them() {
    let all = asked();
    for (text, want) in all["clock"].as_object().unwrap() {
        assert_eq!(json!(read_time(text).map(|t| [t.hour(), t.minute()])), *want, "{text:?}");
    }
    for (value, want) in all["org"].as_object().unwrap() {
        let (when, cookies) = When::read(want[0].as_str().unwrap()).unwrap();
        assert_eq!((when.org(&cookies), said(when)), (want[0].as_str().unwrap().into(), want[1].as_str().unwrap().into()), "{value}");
    }
}

#[test]
fn a_repeating_task_moves_its_dates_and_stays_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let home = "#+title: Home\n* TODO Weekly review\nSCHEDULED: <2026-10-02 Fri +1w>\n:PROPERTIES:\n:ID: w\n:when: <2026-10-05 Mon 09:00 +1w -1d>\n:END:\nNext on <2026-10-03 Sat +1d>, was [2026-09-25 Fri].\n* TODO Once\nDEADLINE: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: o\n:END:\n";
    std::fs::write(dir.path().join("home.org"), home).unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    let (w, o) = (ws.find("w").unwrap(), ws.find("o").unwrap());
    ws.set_box(w, Some(Task::Done));
    ws.commit(None);
    let text = &ws.texts()["home.org"];
    assert!(text.contains("* TODO Weekly review\nSCHEDULED: <2026-10-09 Fri +1w>\n"), "{text}");
    assert!(text.contains(":when: <2026-10-12 Mon 09:00 +1w -1d>\n") && text.contains("Next on <2026-10-04 Sun +1d>, was [2026-09-25 Fri]."), "{text}");
    assert!(text.contains(":LAST_REPEAT: [") && !text.contains("CLOSED:"), "{text}");
    ws.undo();
    assert_eq!(ws.texts()["home.org"], home);
    // One that doesn't repeat is done.
    ws.set_box(o, Some(Task::Done));
    assert!(ws.texts()["home.org"].contains("* DONE Once\nCLOSED: ["));
}
