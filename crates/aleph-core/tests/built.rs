//! Text built from a tag's formula, against what Aleph builds and writes
//! (`tools/built.mts`).

use aleph_core::Workspace;
use aleph_core::built::Build;
use serde_json::Value;

/// One text of a whole workspace as the files it is kept in, each heading two levels up.
fn files(text: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&str, String)> = vec![];
    for line in text.split_inclusive('\n') {
        match line.trim_end() {
            "** Home" => out.push(("home.org", String::new())),
            "** Tags" => out.push(("tags.org", String::new())),
            "** Properties" => out.push(("properties.org", String::new())),
            _ => {
                if let Some(f) = out.last_mut() {
                    f.1 += line.strip_prefix("**").filter(|_| line.starts_with("***")).unwrap_or(line);
                }
            }
        }
    }
    out
}

fn open(text: &str) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    files(text).iter().for_each(|(p, t)| std::fs::write(dir.path().join(p), t).unwrap());
    let ws = Workspace::open(dir.path()).unwrap();
    (dir, ws)
}

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures/built.json")).unwrap()
}

#[test]
fn rows_are_built_and_written_as_aleph_does() {
    let mut wrong = vec![];
    for case in cases() {
        let formula = case["formula"].as_str().unwrap();
        let (_d, mut ws) = open(case["text"].as_str().unwrap());
        for (id, want) in case["built"].as_object().unwrap() {
            let got = match ws.build_of(ws.find(id).unwrap()) {
                None => Value::Null,
                Some(Build::Failed(f)) => serde_json::json!({ "error": f.code() }),
                Some(Build::Text { raw, around, typed }) => {
                    let place = if around.is_some() { "around" } else if typed { "alone" } else { "none" };
                    let (before, after) = around.unwrap_or_default();
                    serde_json::json!({ "content": raw, "place": place, "before": before, "after": after })
                }
            };
            if got != *want {
                wrong.push(format!("{formula}  {id}\n  ours {got}\n  want {want}"));
            }
        }
        ws.settle_built(None);
        ws.commit(None);
        let home = &ws.texts()["home.org"];
        for (id, want) in case["kept"].as_object().unwrap() {
            let at = home.find(&format!(":ID: {id}\n")).unwrap();
            let from = home[..at].rfind("\n*").unwrap() + 1;
            let mut got: Vec<String> = home[from..at + home[at..].find(":END:").unwrap()].lines().filter(|l| ![":ID:", ":CREATED:", ":UPDATED:", ":PROPERTIES:"].iter().any(|k| l.starts_with(k))).map(str::to_string).collect();
            let mut want: Vec<String> = want.as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).filter(|l| ![":people:", ":when:", ":count:"].iter().any(|k| l.starts_with(k))).collect();
            got.retain(|l| ![":people:", ":when:", ":count:"].iter().any(|k| l.starts_with(k)));
            // Aleph writes a heading's tags sorted; ours keep their order.
            let head = |l: &str| l.trim_start_matches('*').replace(":meeting:alpha:", ":alpha:meeting:").split_whitespace().collect::<Vec<_>>().join(" ");
            for l in [&mut got[0], &mut want[0]] {
                *l = head(l);
            }
            got[1..].sort();
            want[1..].sort();
            if got != want {
                wrong.push(format!("{formula}  {id} in the file\n  ours {got:?}\n  want {want:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
}

#[test]
fn what_is_typed_in_a_built_row_is_built_and_comes_back() {
    let case = cases().into_iter().find(|c| c["formula"] == "=\"Meet: \" & THIS").unwrap();
    let (_d, mut ws) = open(case["text"].as_str().unwrap());
    ws.settle_built(None);
    ws.commit(None);
    let k = ws.find("kickoff").unwrap();
    let before = ws.texts();
    assert_eq!((ws.block(k).content.as_str(), ws.typed_text(k).as_str()), ("Meet: Kickoff", "Kickoff"));
    ws.set_text(k, "Kickoff *two*");
    ws.commit(Some(k));
    assert_eq!((ws.block(k).content.as_str(), ws.typed_text(k).as_str()), ("Meet: Kickoff two", "Kickoff *two*"));
    ws.undo();
    assert_eq!(ws.texts(), before);
    // Written in another program, it is left as it was written there, until it is built again.
    let hand = ws.find("hand").unwrap();
    ws.set_text(hand, "By another hand");
    ws.commit(None);
    assert_eq!(ws.block(hand).content, "By another hand");
    ws.build_again(hand);
    ws.commit(None);
    assert_eq!(ws.block(hand).content, "Meet: Hand");
    // The tag off, or its formula, the row reads as it was typed and keeps no line of it.
    ws.remove_tag(k, "meeting");
    ws.settle_built(None);
    ws.commit(None);
    assert_eq!(ws.block(k).content, "Kickoff");
    ws.toggle_built("meeting");
    ws.commit(None);
    let home = &ws.texts()["home.org"];
    assert!(home.contains("* Meet [[id:ada][Ada]] *now*  :meeting:\n") && !home.contains(":TEXT: Meet"), "{home}");
    assert!(home.contains("* Stopped  :meeting:"));
}

#[test]
fn a_tags_formula_reads_as_written_and_shows_what_it_builds() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), "#+title: Home\n* Sail  :visit:\n:PROPERTIES:\n:ID: s\n:END:\n").unwrap();
    std::fs::write(dir.path().join("tags.org"), "#+title: Tags\n* visit\n:PROPERTIES:\n:ID: v\n:TEXT_BY: formula\n:END:\n** =\"Go: \"&THIS\n:PROPERTIES:\n:ID: f\n:KIND: formula\n:END:\n").unwrap();
    let mut ws = aleph_core::Workspace::open(dir.path()).unwrap();
    ws.settle_built(None);
    let f = ws.find("f").unwrap();
    assert_eq!((ws.shown_text(f).as_ref(), ws.formula_error(f)), ("=\"Go: \"&THIS", None));
    assert!(matches!(ws.build_shown(f), Some(aleph_core::built::Build::Text { raw, .. }) if raw == "Go: Sail"));
}
