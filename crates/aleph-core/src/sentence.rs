//! A search node's search in plain words, one sentence, as the phone shows it
//! under the node's title (`packages/shared/src/search-line.ts`, word for word).

use crate::dates;
use serde_json::Value;

/// The names of the nodes a search asks about; `None` for one that is gone.
type Names<'a> = &'a dyn Fn(&str) -> Option<String>;

pub const EMPTY: &str = "This search has no filters yet. Add one on the Mac.";
const UNREADABLE: &str = "Aleph can’t read what this search looks for. Set it again on the Mac.";

pub fn of(query: Option<&str>, names: Names) -> String {
    let Some(query) = query else { return EMPTY.into() };
    let Ok(q) = serde_json::from_str::<Value>(query) else { return UNREADABLE.into() };
    let f = &q["filter"];
    if is_empty(f) {
        return EMPTY.into();
    }
    if word(f, "kind") == "any" && list(f, "children").len() > 1 {
        return format!("Lists the nodes {}.", joined(&list(f, "children").iter().map(|c| phrase(c, names, false)).collect::<Vec<_>>(), "or"));
    }
    let mut clauses = vec![];
    flat(f, &mut clauses);
    // The first task or kind names what is listed; the others say more of it.
    let at = clauses.iter().position(|c| noun(c).is_some());
    let head = at.and_then(|i| noun(clauses[i])).unwrap_or("nodes");
    let rest: Vec<String> = clauses.iter().enumerate().filter(|(i, _)| Some(*i) != at).map(|(_, c)| phrase(c, names, false)).collect();
    if rest.is_empty() { format!("Lists the {head}.") } else { format!("Lists the {head} {}.", joined(&rest, "and")) }
}

fn word<'a>(f: &'a Value, key: &str) -> &'a str {
    f[key].as_str().unwrap_or("")
}

fn list<'a>(f: &'a Value, key: &str) -> &'a [Value] {
    f[key].as_array().map_or(&[], Vec::as_slice)
}

fn is_empty(f: &Value) -> bool {
    f.is_null() || matches!(word(f, "kind"), "all" | "any") && list(f, "children").iter().all(is_empty)
}

fn flat<'a>(f: &'a Value, out: &mut Vec<&'a Value>) {
    let inner = list(f, "children");
    match word(f, "kind") {
        "all" => inner.iter().for_each(|c| flat(c, out)),
        "any" if inner.len() == 1 => flat(&inner[0], out),
        _ if is_empty(f) => {}
        _ => out.push(f),
    }
}

fn joined(parts: &[String], word: &str) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} {word} {last}", most.join(", ")),
    }
}

fn neither(parts: &[String]) -> String {
    match parts {
        [most @ .., last] if !most.is_empty() => format!("neither {} nor {last}", most.join(", ")),
        _ => joined(parts, ""),
    }
}

fn noun(f: &Value) -> Option<&'static str> {
    Some(match (word(f, "kind"), word(f, "state"), word(f, "is")) {
        ("task", "todo", _) => "open tasks",
        ("task", "done", _) => "done tasks",
        ("task", ..) => "tasks",
        ("block-kind", _, "search") => "search nodes",
        ("block-kind", _, "code") => "code blocks",
        ("block-kind", _, "quote") => "quotes",
        ("block-kind", _, "trail") => "trails",
        ("block-kind", _, "formula") => "formulas",
        ("block-kind", _, "link") => "links",
        ("block-kind", _, "number") => "numbers",
        ("block-kind", _, "date") => "dates",
        _ => return None,
    })
}

/// A clause as words that follow "nodes".
fn phrase(f: &Value, names: Names, not: bool) -> String {
    let node = || target(word(f, "target"), names);
    match word(f, "kind") {
        kind @ ("all" | "any") => {
            let parts: Vec<String> = list(f, "children").iter().filter(|c| !is_empty(c)).map(|c| phrase(c, names, false)).collect();
            let group = if parts.len() == 1 { parts[0].clone() } else { format!("({})", joined(&parts, if kind == "all" { "and" } else { "or" })) };
            if not { format!("not {group}") } else { group }
        }
        "not" => phrase(&f["child"], names, !not),
        "tag" => tag(f, not),
        "property" => property(f, names, not),
        "relation" => {
            let (yes, no) = match word(f, "relation") {
                "child-of" => ("that are children of", "that aren’t children of"),
                "parent-of" => ("that are parents of", "that aren’t parents of"),
                "descendant-of" => ("that are descendants of", "that aren’t descendants of"),
                "ancestor-of" => ("that are ancestors of", "that aren’t ancestors of"),
                "links-to" => ("that link to", "that don’t link to"),
                "linked-from" => ("linked from", "not linked from"),
                "references" => ("that reference", "that don’t reference"),
                "part-of" if f["depth"] == 1 => ("directly part of", "not directly part of"),
                "part-of" => ("part of", "not part of"),
                _ => ("made at", "not made at"),
            };
            format!("{} {}", if not { no } else { yes }, node())
        }
        "time" => time(f, not),
        "text" => format!("{}{} {}", if not { "not containing" } else { "containing" }, if f["exact"] == true { " exactly" } else { "" }, quoted(word(f, "text"))),
        "meaning" => format!("close in meaning to {}", quoted(word(f, "text"))),
        "task" | "block-kind" => format!("{} {}", if not { "that aren’t" } else { "that are" }, noun(f).unwrap_or("nodes")),
        "shape" => match (word(f, "shape"), not) {
            ("children", false) => "with children",
            ("children", true) => "with no children",
            (_, false) => "in more than one place",
            (_, true) => "in one place",
        }
        .into(),
        "origin" => {
            let (yes, no) = match word(f, "from") {
                "elsewhere" => ("not typed in Aleph", "typed in Aleph"),
                "pasted" => ("pasted in", "not pasted in"),
                "phone" => ("made on the phone", "not made on the phone"),
                _ => ("added by an app", "not added by an app"),
            };
            let since = match word(f, "edited") {
                "yes" => " and edited by you since",
                "no" => " and never edited by you",
                _ => "",
            };
            format!("{}{since}", if not { no } else { yes })
        }
        _ => String::new(),
    }
}

fn tag(f: &Value, not: bool) -> String {
    let op = f["op"].as_str().unwrap_or("has-any");
    if let "exists" | "not-exists" = op {
        return if (op == "exists") != not { "with a tag" } else { "with no tag" }.into();
    }
    let tags: Vec<String> = list(f, "tags").iter().filter_map(Value::as_str).map(|t| format!("#{t}")).collect();
    match (&tags[..], not, op == "has-all") {
        ([], ..) => "tagged with a tag not picked yet".into(),
        (t, false, all) => format!("tagged {}", joined(t, if all { "and" } else { "or" })),
        ([one], true, _) => format!("not tagged {one}"),
        (t, true, false) => format!("tagged {}", neither(t)),
        (t, true, true) => format!("not tagged {} {}", if t.len() == 2 { "both" } else { "all of" }, joined(t, "and")),
    }
}

fn said(v: &Value, names: Names) -> String {
    match word(v, "dateConstant") {
        c @ ("today" | "now") => return c.into(),
        "this-day" => return "this day".into(),
        _ => {}
    }
    match (word(v, "refBlockId"), word(v, "type")) {
        ("", "date") => date_words(word(v, "raw")),
        ("", "number" | "boolean") => word(v, "raw").into(),
        ("", _) => quoted(word(v, "raw")),
        (id, _) => target(id, names),
    }
}

fn property(f: &Value, names: Names, not: bool) -> String {
    let whose = format!("whose {}", word(f, "key").replace('_', " "));
    let op = word(f, "op");
    if let "exists" | "not-exists" = op {
        return format!("{whose} is {}", if (op == "exists") != not { "filled in" } else { "empty" });
    }
    let values = list(f, "values");
    let mut shown: Vec<String> = values.iter().map(|v| said(v, names)).collect();
    if shown.is_empty() {
        shown.push("a value not picked yet".into());
    }
    let not = not != (op == "neq");
    let is = if not { "isn’t" } else { "is" };
    let dated = values.first().is_some_and(|v| word(v, "type") == "date");
    let than = match (op, dated) {
        ("has-any", _) if not && shown.len() > 1 => return format!("{whose} is {}", neither(&shown)),
        ("has-any", _) => return format!("{whose} {is} {}", joined(&shown, "or")),
        ("has-all", _) => return format!("{whose} {is} {}", joined(&shown, "and")),
        ("lt", true) => "before ",
        ("lt", false) => "less than ",
        ("lte", true) => "on or before ",
        ("lte", false) => "at most ",
        ("gt", true) => "after ",
        ("gt", false) => "more than ",
        ("gte", true) => "on or after ",
        ("gte", false) => "at least ",
        _ => "",
    };
    format!("{whose} {is} {than}{}", shown[0])
}

fn target(id: &str, names: Names) -> String {
    match id {
        "this" => "this node".into(),
        "this-parent" => "this node’s parent".into(),
        "" => "a node not picked yet".into(),
        id => names(id).map_or_else(|| "a node that’s gone".into(), |n| quoted(&n)),
    }
}

fn time(f: &Value, not: bool) -> String {
    let verb = format!("{}{}", if not { "not " } else { "" }, word(f, "field"));
    let op = word(f, "op");
    if op == "within" {
        let n = f["days"].as_u64().unwrap_or(1);
        return format!("{verb} in the last {n} {}", if n == 1 { "day" } else { "days" });
    }
    let relative = match word(f, "date") {
        "today" => Some("today"),
        "this-day" => Some("this day"),
        _ => None,
    };
    match (relative, word(f, "date")) {
        (Some(r), _) if op == "on" => format!("{verb} {r}"),
        (Some(r), _) => format!("{verb} {op} {r}"),
        (None, "") => format!("{verb} {op} a day not picked yet"),
        (None, d) => format!("{verb} {op} {}", date_words(d)),
    }
}

fn date_words(raw: &str) -> String {
    let Some(at) = dates::read_moment(raw) else { return quoted(raw) };
    let day = dates::day_label(at.date());
    if raw.contains('T') { format!("{day} at {}", at.format("%H:%M")) } else { day }
}

fn quoted(text: &str) -> String {
    format!("“{text}”")
}
