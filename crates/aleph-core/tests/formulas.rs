//! Formulas, held to what Aleph's own evaluator answers: its corpus, which it
//! checks against LibreOffice, and some more (`tools/formulas.mts`).

use aleph_core::formula::eval::{Arg, Eval, Source, World};
use aleph_core::formula::value::{Day, Fail, Got, Value, near, num};
use aleph_core::formula::parse;
use aleph_core::{Key, Workspace};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::path::Path;

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn oracle() -> Json {
    serde_json::from_str(&std::fs::read_to_string(fixtures().join("formulas.json")).unwrap()).unwrap()
}

/// The corpus's lists and values, each a node; the nodes' keys are borrowed
/// from a workspace of as many rows.
struct Corpus {
    names: HashMap<String, Key>,
    values: HashMap<Key, Value>,
    rows: HashMap<Key, Vec<Key>>,
    this: Key,
    today: Day,
}

fn cell(c: &Json) -> Value {
    match c {
        Json::Null => Value::Empty,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => num(n.as_f64().unwrap()),
        Json::String(s) => Value::Text(s.clone()),
        c if c["date"].is_string() => Value::Date(Day::read(c["date"].as_str().unwrap()).unwrap()),
        c if c["error"] == "#DIV/0!" => Value::Fail(Fail::DivZero),
        _ => Value::Fail(Fail::NotNumber),
    }
}

impl World for Corpus {
    fn this(&self) -> Key {
        self.this
    }
    fn find(&self, id: &str) -> Option<Key> {
        self.names.get(id).copied()
    }
    fn value(&self, node: Key) -> Arg {
        Arg::read(self.values[&node].clone())
    }
    fn is_formula(&self, _: Key) -> bool {
        false
    }
    fn rows(&self, node: Key) -> Vec<Key> {
        self.rows.get(&node).cloned().unwrap_or_default()
    }
    fn above(&self) -> Vec<Key> {
        vec![]
    }
    fn field(&self, _: Key, _: &str) -> Vec<Value> {
        vec![]
    }
    fn up(&self, _: usize) -> Option<Key> {
        None
    }
    fn tagged(&self, _: Key) -> Option<Got<Key>> {
        None
    }
    fn source(&self, _: Source, _: Key, _: Option<&str>) -> Vec<Key> {
        vec![]
    }
    fn today(&self) -> Day {
        self.today
    }
}

fn json_of(v: &Value) -> Json {
    match v {
        Value::Number(n) => json!(n),
        Value::Text(s) => json!(format!("\"{s}")),
        Value::Bool(b) => json!(b),
        Value::Date(d) => json!(format!("{}{}", d.date().unwrap(), d.minutes.map_or(String::new(), |m| format!("+{m}")))),
        Value::Fail(f) => json!(f.code()),
        Value::Empty => Json::Null,
    }
}

fn answer(a: &Arg) -> Json {
    match a {
        Arg::One { value, .. } => json_of(value),
        Arg::Many(l) => l.items.iter().map(json_of).collect(),
    }
}

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => near(a.as_f64().unwrap(), b.as_f64().unwrap()) || (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-12,
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        _ => a == b,
    }
}

#[test]
fn every_formula_of_the_corpus_comes_to_what_aleph_says() {
    let o = oracle();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.org"), "* x\n".repeat(200)).unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let mut keys = ws.rows(ws.home());
    let mut next = || keys.next().unwrap();
    let mut c = Corpus { names: HashMap::new(), values: HashMap::new(), rows: HashMap::new(), this: next(), today: Day::read(o["today"].as_str().unwrap()).unwrap() };
    for (name, items) in o["lists"].as_object().unwrap() {
        let list = next();
        c.names.insert(name.clone(), list);
        c.values.insert(list, Value::Text(name.clone()));
        for item in items.as_array().unwrap() {
            let k = next();
            c.values.insert(k, cell(item));
            c.rows.entry(list).or_default().push(k);
        }
    }
    for (name, v) in o["values"].as_object().unwrap() {
        let k = next();
        c.names.insert(name.clone(), k);
        c.values.insert(k, cell(v));
    }
    let mut wrong = vec![];
    let all = o["formulas"].as_array().unwrap();
    for f in all {
        let formula = f[0].as_str().unwrap();
        if formula == "=CHILDREN" {
            continue; // Aleph's test world has no node for the formula itself.
        }
        let mut linked = String::new();
        let mut rest = formula;
        while let Some(at) = rest.find('@') {
            let end = at + 2 + rest[at + 2..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - at - 2);
            linked += &rest[..at];
            linked += &if c.names.contains_key(&rest[at + 1..end]) { format!("[[id:{0}][{0}]]", &rest[at + 1..end]) } else { rest[at..end].to_string() };
            rest = &rest[end..];
        }
        linked += rest;
        let (_, at) = parse::split(&linked).unwrap();
        let body = parse::body(&linked[at..]);
        let got = answer(&Eval::run(&c, body.as_ref()));
        if !same(&got, &f[1]) {
            wrong.push(format!("{formula}\n    aleph {}\n    here  {got}", f[1]));
        }
    }
    assert!(all.len() > 470);
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), all.len(), wrong.join("\n"));
}

#[test]
fn the_formulas_in_the_files_come_to_what_aleph_says() {
    let ws = Workspace::open(&fixtures().join("corpus")).unwrap();
    let mut wrong = vec![];
    for r in oracle()["rows"].as_array().unwrap() {
        let k = ws.find(r[0].as_str().unwrap()).unwrap();
        let got = answer(&r[1].as_str().map_or_else(|| ws.value_of(k), |body| ws.inline_value(k, body)));
        if !same(&got, &r[2]) {
            wrong.push(format!("{r}\n    here {got}: {}", ws.block(k).content));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn open(files: &[(&str, &str)]) -> (Workspace, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        std::fs::write(dir.path().join(path), text).unwrap();
    }
    (Workspace::open(dir.path()).unwrap(), dir)
}

fn row(depth: usize, id: &str, text: &str, more: &str) -> String {
    format!("{} {text}\n:PROPERTIES:\n:ID: {id}\n{more}:END:\n", "*".repeat(depth))
}

#[test]
fn a_formula_reads_the_nodes_around_it() {
    let f = |id: &str, text: &str| row(2, id, text, ":KIND: formula\n");
    let home = format!(
        "#+title: Home\n{}{}{}{}{}{}{}{}{}",
        row(1, "shop", "Shopping", ""),
        row(2, "a", "12", ""),
        row(2, "b", "30.5", ""),
        f("sum", "Total =SUM(ABOVE)"),
        f("half", "=[[id:sum][Total]]/2"),
        f("parent", "=PARENT"),
        f("siblings", "=COUNTA(SIBLINGS)"),
        f("loop", "=[[id:pool][x]]+1"),
        f("pool", "=IFERROR([[id:loop][x]];0)"),
    ) + &row(2, "said", "That is {=[[id:sum][Total]]*2} in all", "");
    let (mut ws, _dir) = open(&[("home.org", &home)]);
    let show = |ws: &Workspace, id: &str| ws.value_of(ws.find(id).unwrap()).show();
    assert_eq!(show(&ws, "sum"), "42.5");
    assert_eq!(show(&ws, "half"), "21.25");
    assert_eq!(show(&ws, "parent"), "Shopping");
    assert_eq!(show(&ws, "siblings"), "8");
    // What reads itself says so, whatever fallback stands on the way.
    assert_eq!(show(&ws, "loop"), "#REF!");
    assert_eq!(show(&ws, "pool"), "#REF!");
    assert_eq!(ws.title(ws.find("said").unwrap()), "That is 85 in all");
    assert_eq!(ws.title(ws.find("sum").unwrap()), "Total = 42.5");
    // A change is seen at once, and its undo.
    let b = ws.find("b").unwrap();
    ws.set_text(b, "1000");
    ws.commit(None);
    assert_eq!(show(&ws, "sum"), "1\u{202F}012");
    ws.undo();
    assert_eq!(show(&ws, "sum"), "42.5");
}

#[test]
fn a_property_can_work_itself_out() {
    let fields = format!(
        "#+title: Properties\n{}{}{}{}",
        row(1, "price", "Price", ":TYPE: number\n"),
        row(1, "count", "Count", ":TYPE: number\n"),
        row(1, "cost", "Cost", ":TYPE: number\n:SET_BY: formula\n"),
        row(2, "how", "=[@[[id:price][Price]]]*[@[[id:count][Count]]]", ":KIND: formula\n"),
    );
    let home = format!(
        "#+title: Home\n{}{}{}{}",
        row(1, "l", "List", ""),
        row(2, "x", "Rope", ":price: 4\n:count: 3\n"),
        row(2, "y", "Cleats", ":price: 2.5\n:count: 10\n"),
        row(1, "all", "=SUM([[id:l][List]][[[id:cost][Cost]]])", ":KIND: formula\n"),
    );
    let (ws, _dir) = open(&[("home.org", &home), ("properties.org", &fields)]);
    assert_eq!(ws.set_value(ws.find("y").unwrap(), "cost").unwrap().show(), "25");
    assert_eq!(ws.value_of(ws.find("all").unwrap()).show(), "37");
    // The property's own formula has a value a node, none of its own.
    assert!(ws.formula_error(ws.find("how").unwrap()).unwrap().contains("for each node"));
}

#[test]
fn a_long_chain_of_formulas_is_worked_out() {
    let mut home = String::from("#+title: Home\n");
    for i in 0..5000 {
        let text = if i == 0 { "1".to_string() } else { format!("=[[id:n{}][x]]+1", i - 1) };
        home += &row(1, &format!("n{i}"), &text, if i == 0 { "" } else { ":KIND: formula\n" });
    }
    let (ws, _dir) = open(&[("home.org", &home)]);
    assert_eq!(ws.value_of(ws.find("n4999").unwrap()).show(), "5\u{202F}000");
}

/// What the sample shows is worked out, and its view reads.
#[test]
fn the_sample_works_itself_out() {
    let ws = Workspace::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample")).unwrap();
    let find = |t: &str| ws.keys().find(|k| ws.block(*k).content.starts_with(t) && ws.block(*k).placement.is_none()).unwrap();
    let cost = ws.definitions().into_iter().find(|d| d.name == "cost").unwrap().id;
    assert_eq!(ws.set_value(find("Copper nails"), &cost).unwrap().show(), "42");
    assert_eq!(ws.shown_text(find("Sail area")), "Sail area in m² = 6.6");
    assert!(ws.shown_text(find("Three coats")).contains("take 24 hours"));
    // The formula under a property is worked out for each node that has it, and nowhere on its own.
    let wrong = ws.keys().filter(|k| ws.formula_error(*k).is_some()).count();
    assert_eq!(wrong, 1);
    assert_eq!(ws.pins().len(), 4);
    let view = ws.view(find("Fitting out"));
    assert!(view.group.is_some() && view.show.as_ref().is_some_and(|s| s.len() == 3));
    // A list is sorted by what a formula comes to, too.
    let list = find("Fitting out");
    let groups = ws.in_view(list, ws.rows(list).collect(), &view).unwrap();
    let rows: Vec<Vec<String>> = groups.iter().map(|(_, l)| l.iter().map(|k| ws.title(*k)).collect()).collect();
    assert_eq!(rows, [vec!["Rope, 10 mm", "Rudder fittings"], vec!["Varnish"], vec!["Larch planks", "Copper nails"]]);
}

#[test]
fn a_comma_for_the_decimals_is_read_shown_and_typed_and_the_file_keeps_its_point() {
    use aleph_core::formula::{displayed, stored};
    let dir = tempfile::tempdir().unwrap();
    let top = ":PROPERTIES:\n:ID: 00000000-0000-0000-0000-000000000001\n:END:\n#+title: Home\n";
    let row = |id: &str, kind: &str, text: &str| format!("* {text}\n:PROPERTIES:\n:ID: {id}\n{kind}:END:\n");
    let f = ":KIND: formula\n";
    std::fs::write(dir.path().join("home.org"), format!("{top}{}{}{}{}", row("a", "", "1.234,5"), row("b", f, "=[[id:a][a]] * 2"), row("c", f, "=ROUND(2.345;1)"), row("d", f, "=TEXT(1234.5;\"#,##0.00\")"))).unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    let show = |ws: &Workspace, id: &str| ws.value_of(ws.find(id).unwrap()).show();
    assert_eq!((show(&ws, "c").as_str(), show(&ws, "d").as_str()), ("2.3", "1,234.50"));
    assert_eq!(displayed("Sum = SUM(1.5;2)"), "Sum = SUM(1.5,2)");
    ws.settings.set_marks(',', ',').unwrap();
    ws.forget_values();
    assert_eq!(["b", "c", "d"].map(|id| show(&ws, id)), ["2\u{202F}469", "2,3", "1.234,50"]);
    for (typed, file) in [
        ("=SUM(1,5;2)", "=SUM(1.5;2)"),
        ("a, b = IF([[id:a][1,5]] > ,5;\"1,5;2\";[Cost, net])", "a, b = IF([[id:a][1,5]] > .5;\"1,5;2\";[Cost, net])"),
        ("=LOG10(1,25)", "=LOG10(1.25)"),
    ] {
        assert_eq!(stored(typed), file);
        assert_eq!(displayed(file), typed);
        assert_eq!(stored(file), file, "a formula of the file stays itself");
    }
    // Kept as Aleph keeps it, and back at the point.
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(".aleph/settings.json")).unwrap()).unwrap();
    assert_eq!(kept["numbers"], serde_json::json!({ "decimalMark": ",", "separator": ";" }));
    ws.settings.set_marks('.', ';').unwrap();
    assert_eq!((stored("=SUM(1.5, 2)").as_str(), displayed("=SUM(1.5;2)").as_str()), ("=SUM(1.5; 2)", "=SUM(1.5;2)"));
}
