//! What a node's page lists of the nodes that name it, and one tag put in the
//! place of another, against what Aleph's own tests ask
//! (`inverse-by-tag.test.ts`, `inverse-relations.test.ts`, `tag-replace.test.ts`).

use aleph_core::{Key, Workspace};

const HOME: &str = "00000000-0000-0000-0000-000000000008";

fn open(files: &[(&str, String)]) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    files.iter().for_each(|(path, text)| std::fs::write(dir.path().join(path), text).unwrap());
    let ws = Workspace::open(dir.path()).unwrap();
    (dir, ws)
}

/// A heading with its drawer.
fn node(stars: usize, text: &str, id: &str, more: &str) -> String {
    format!("{} {text}\n:PROPERTIES:\n:ID: {id}\n:CREATED: [2026-10-19 Mon 09:00]\n{more}:END:\n", "*".repeat(stars))
}

fn names(ws: &Workspace, keys: &[Key]) -> Vec<String> {
    let mut v: Vec<String> = keys.iter().map(|k| ws.title(*k)).collect();
    v.sort();
    v
}

#[test]
fn what_holds_a_node_is_listed_under_the_heading_its_tag_gives() {
    let to = ":projecto: [[id:cc][Command Center]]\n";
    let home = [
        node(0, "", HOME, "").trim_start().to_string(),
        node(1, "Command Center", "cc", ""),
        node(1, "Plan the launch  :iniciativa:", "launch", to),
        node(1, "Weekly  :reunião:", "weekly", to),
        node(1, "An idea  :nota:", "idea", to),
        node(1, "Kickoff  :iniciativa:reunião:", "both", to),
        node(1, "Beside words", "beside", ":projecto: Some of [[id:cc][Command Center]]\n"),
    ]
    .concat();
    let fields = |id: &str| format!("{}*** [[ref:p1][projecto]]\n", node(2, "Fields", id, ":KIND: fields\n"));
    let tags = [node(0, "", "00000000-0000-0000-0000-000000000004", "").trim_start().to_string(), node(1, "iniciativa", "t1", ""), fields("f1"), node(1, "reunião", "t2", ""), fields("f2"), node(1, "nota", "t3", ""), fields("f3")].concat();
    let props = node(0, "", "00000000-0000-0000-0000-000000000005", "").trim_start().to_string()
        + &node(1, "projecto", "p1", ":TYPE: free\n:MULTI: false\n:VALUES: nodes\n:INVERSE: Iniciativas\n:PART_OF: t\n:INVERSE_FOR: #reunião \"Reuniões\" #nota \"\"\n:PART_OF_FOR: #reunião nil #nota nil\n");
    let (_d, mut ws) = open(&[("home.org", home), ("tags.org", tags), ("properties.org", props)]);
    let cc = ws.find("cc").unwrap();
    let (named, rest) = ws.referring(cc);
    let named: Vec<(String, Vec<String>)> = named.into_iter().map(|(n, k)| (n, names(&ws, &k))).collect();
    assert_eq!(named.len(), 2);
    assert!(named.contains(&("Iniciativas".into(), vec!["Kickoff".into(), "Plan the launch".into()])), "{named:?}");
    assert!(named.contains(&("Reuniões".into(), vec!["Weekly".into()])));
    assert_eq!(names(&ws, &rest), ["An idea", "Beside words"]);
    // A field that says no name lists what is part of the node as its parts.
    let p = ws.find("p1").unwrap();
    ws.set_setting(p, "INVERSE", None);
    ws.set_setting(p, "INVERSE_FOR", None);
    ws.commit(None);
    let (named, rest) = ws.referring(cc);
    assert_eq!(named.iter().map(|n| (n.0.as_str(), names(&ws, &n.1))).collect::<Vec<_>>(), [("Parts", vec!["Beside words".into(), "Kickoff".into(), "Plan the launch".into()][1..].to_vec())]);
    assert_eq!(rest.len(), 3);
    // Renamed, a tag keeps what the field says of it.
    assert!(ws.rename_tag("reunião", "meeting"));
    assert!(ws.setting(p, "PART_OF_FOR").unwrap().contains("#meeting nil"));
}

#[test]
fn a_row_that_says_a_name_is_offered_a_link() {
    let home = [
        node(0, "", HOME, "").trim_start().to_string(),
        node(1, "Acme Website", "acme", ":ALIASES: \"The Site\"\n"),
        node(1, "Meet about the ácme - website *now*", "a", ""),
        node(1, "Acme websites are many", "b", ""),
        node(1, "See [[id:acme][Acme Website]] and Acme Website", "c", ""),
        node(1, "On https://acme.example/acme-website only", "d", ""),
        node(1, "Is the site up?", "e", ""),
        node(1, "abc", "short", ""),
        node(1, "abc abc", "f", ""),
    ]
    .concat();
    let (_d, mut ws) = open(&[("home.org", home)]);
    let acme = ws.find("acme").unwrap();
    assert_eq!(names(&ws, &ws.unlinked(acme)), ["Is the site up?", "Meet about the ácme - website now"]);
    assert!(ws.unlinked(ws.find("short").unwrap()).is_empty(), "a name of three letters finds too much");
    let (a, e) = (ws.find("a").unwrap(), ws.find("e").unwrap());
    assert!(ws.link_mention(a, acme) && ws.link_mention(e, acme));
    ws.commit(None);
    assert_eq!(ws.block(a).content, "Meet about the [[id:acme][ácme - website]] *now*");
    assert_eq!(ws.block(e).content, "Is [[id:acme][the site]] up?");
    assert!(ws.unlinked(acme).is_empty());
}

fn albums() -> (tempfile::TempDir, Workspace) {
    let copy = ":TEMPLATE_TAG: album\n:TEMPLATE_SOURCE: tracks\n";
    let home = [
        node(0, "", HOME, "").trim_start().to_string(),
        node(1, "Album one  :album:", "one", ""),
        node(2, "Track list", "copy1", copy),
        node(1, "Album two  :album:disco:", "two", ""),
        node(2, "Track list, with my notes", "copy2", copy),
        node(1, "Records", "search", ":KIND: search\n:QUERY: {\"filter\":{\"kind\":\"tag\",\"op\":\"has-any\",\"tags\":[\"album\",\"disco\"]}}\n"),
        node(1, "See [[id:album][album]] for the list", "link", ""),
    ]
    .concat();
    let tags = [
        node(0, "", "00000000-0000-0000-0000-000000000004", "").trim_start().to_string(),
        node(1, "album", "album", ":COLOR: red\n:CLIPPINGS: on\n"),
        node(2, "Template", "tmpl", ":KIND: template\n"),
        node(3, "Track list", "tracks", ""),
        node(1, "disco", "disco", ":COLOR: blue\n"),
        node(1, "live", "live", ":EXTENDS: album\n"),
    ]
    .concat();
    open(&[("home.org", home), ("tags.org", tags)])
}

#[test]
fn a_tag_takes_the_place_of_another() {
    let (_d, mut ws) = albums();
    let before = ws.texts();
    let of = |id: &str, ws: &Workspace| ws.find(id).unwrap();
    assert!(ws.replace_tag("album", "disco"));
    ws.commit(None);
    for id in ["one", "two"] {
        assert_eq!(ws.block(of(id, &ws)).tags, ["disco"]);
    }
    let gone = |id: &str| ws.find(id).is_none_or(|k| ws.is_trashed(k)) && ws.texts()[".aleph/trash.org"].contains(&format!(":ID: {id}\n"));
    assert!(gone("album") && gone("copy1") && !gone("copy2"));
    assert_eq!(ws.setting(of("copy2", &ws), "TEMPLATE_TAG"), None);
    assert_eq!(ws.setting(of("search", &ws), "QUERY").unwrap(), r#"{"filter":{"kind":"tag","op":"has-any","tags":["disco"]}}"#);
    assert_eq!(ws.setting(of("live", &ws), "EXTENDS").as_deref(), Some("disco"));
    assert_eq!(ws.block(of("link", &ws)).content, "See [[id:disco][disco]] for the list");
    assert_eq!((ws.setting(of("disco", &ws), "CLIPPINGS").as_deref(), ws.setting(of("disco", &ws), "COLOR").as_deref()), (Some("on"), Some("blue")));
    // One step back is all of it.
    ws.undo();
    assert_eq!(ws.texts(), before);
}

#[test]
fn a_tag_goes_into_a_new_one_and_never_makes_a_ring() {
    let (_d, mut ws) = albums();
    assert!(ws.replace_tag("album", "vinyl"));
    ws.commit(None);
    assert_eq!(ws.block(ws.find("two").unwrap()).tags, ["disco", "vinyl"]);
    let (_d, mut ws) = albums();
    assert!(ws.replace_tag("album", "live"));
    ws.commit(None);
    assert_eq!(ws.setting(ws.find("live").unwrap(), "EXTENDS"), None);
    assert!(!ws.replace_tag("nothing", "live") && !ws.replace_tag("live", "live"));
}

#[test]
fn a_built_row_is_linked_in_what_was_typed_alone() {
    let home = format!("#+title: Home\n{}{}{}", node(1, "Command Center", "cc", ""), node(1, "Visit  :visit:", "v", ""), node(1, "Plans", "p", ""));
    let (_dir, mut ws) = open(&[("home.org", home), ("tags.org", format!("#+title: Tags\n{}{}", node(1, "visit", "tv", ":TEXT_BY: formula\n"), node(2, "=\"Command Center: \"&THIS", "tvf", ":KIND: formula\n")))]);
    ws.settle_built(None);
    let [cc, v, p] = ["cc", "v", "p"].map(|i| ws.find(i).unwrap());
    assert_eq!(ws.title(v), "Command Center: Visit");
    assert!(ws.unlinked(cc).is_empty() && !ws.link_mention(v, cc));
    ws.set_text(v, "Visit to plans");
    assert_eq!(names(&ws, &ws.unlinked(p)), ["Command Center: Visit to plans"]);
    assert!(ws.link_mention(v, p));
    assert_eq!(ws.typed_text(v), "Visit to [[id:p][plans]]");
    assert_eq!(ws.title(v), "Command Center: Visit to plans");
}
