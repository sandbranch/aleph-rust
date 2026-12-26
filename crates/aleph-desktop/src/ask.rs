//! One list to pick from, for everything there is to pick: a node, an action,
//! a tag, a field's value, how a list is sorted and what it shows.

use crate::actions::{ACTIONS, Last};
use crate::app::{Aleph, Page};
use crate::chrome::card;
use crate::theme;
use aleph_core::fields::ValuesMode;
use aleph_core::inline::Target;
use aleph_core::line::Atom;
use aleph_core::search::fold;
use aleph_core::shape::{COLORS, LANGUAGES};
use aleph_core::view::{Layout, SortBy, View};
use aleph_core::{Key, Workspace, dates, inline, search};
use eframe::egui::{self, Align2, Color32, FontId, Id, Key as K, Pos2, vec2};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Find,
    /// What can be done with a row.
    Menu,
    Move(Vec<Key>),
    Place(Vec<Key>),
    /// A day to put nodes on as well.
    Day(Vec<Key>),
    /// The node the chosen words should link to.
    Link,
    Tag(Vec<Key>),
    Field(Key),
    /// A field's value on a node, by the field's id.
    Value(Key, String),
    Language(Key),
    Names(Key),
    /// An emoji to stand before its name.
    Icon(Key),
    /// The label of a link in a row, or its address.
    Relink(Key, usize, bool),
    View(Key),
    Sort(Key),
    Group(Key),
    Show(Key),
    /// A rule for a search node, or for a list's filter.
    Rule(Key),
    TagColor(String),
    TagExtends(String),
    TagChildren(String),
    Keep(String),
    TagField(String),
    TagName(String),
    /// The tag to put in its place.
    TagInstead(String),
    /// The node to connect one to.
    Connect(Key),
    /// The tag every year, month or day carries.
    LevelTag(&'static str),
    ClipTag,
    /// What a field's values are.
    Kind(Key),
    /// The versions of the page that is shown as it was.
    Versions,
}

impl Ask {
    fn about(&self) -> &[Key] {
        match self {
            Ask::Move(k) | Ask::Place(k) | Ask::Day(k) | Ask::Tag(k) => k,
            Ask::Field(k) | Ask::Value(k, _) | Ask::Language(k) | Ask::Names(k) | Ask::Icon(k) | Ask::Relink(k, ..) => std::slice::from_ref(k),
            Ask::View(k) | Ask::Sort(k) | Ask::Group(k) | Ask::Show(k) | Ask::Rule(k) | Ask::Connect(k) | Ask::Kind(k) => std::slice::from_ref(k),
            _ => &[],
        }
    }
}

pub struct Asking {
    pub what: Ask,
    pub query: String,
    pub pick: usize,
    pub at: Option<Pos2>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Go(Page),
    Node(Key),
    Run(&'static str),
    Version(usize),
    Ask(Ask),
    Put(Vec<Key>, Key, bool),
    Tag(Vec<Key>, String, bool),
    Day(Vec<Key>, chrono::NaiveDate),
    Link(Key),
    LinkNew(String),
    /// A field to give a node; made when no definition has the name.
    Field(Key, String),
    /// A date field's value, to change on a calendar.
    Date(Key, String, String),
    Value { node: Key, field: String, value: Typed, on: bool },
    Language(Key, String),
    Relink(Key, usize, bool, String),
    Name(Key, String, bool),
    View(Key, View),
    Filter(Key, Value),
    Setting(Key, &'static str, Option<String>),
    TagField(String, String),
    TagTask(String),
    TagName(String, String),
    TagInstead(String, String),
    TagText(String),
    /// Two nodes to connect.
    Trail(Key, Key),
    TrailKeep(Vec<Key>, Option<Key>),
    TrailAway(Vec<Key>),
    TrailFold(Vec<Key>),
    TrailAgain(Key),
    /// A row that says a node's name, to link to it.
    LinkMention(Key, Key),
    LevelTag(&'static str, Option<String>),
    ClipTag(Option<String>),
    Keep(String, crate::keep::Parts),
    Template(String),
    Restore(Key),
    Gone(Key),
    EmptyTrash,
    FetchModel,
}

/// A value picked: one there already, or one that has to be made first.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Is(String),
    Day(chrono::NaiveDate),
    Option(String),
    Node(Key),
    NewNode(String),
}

struct Choice {
    name: String,
    hint: String,
    on: bool,
    act: Act,
}

fn choose(name: impl Into<String>, hint: impl Into<String>, act: Act) -> Choice {
    Choice { name: name.into(), hint: hint.into(), on: false, act }
}

/// A filter as one list of rules: whether any is enough, and the rules.
pub fn rules(filter: Option<&Value>) -> (bool, Vec<Value>) {
    let Some(f) = filter else { return (false, vec![]) };
    match f["kind"].as_str() {
        Some(k @ ("all" | "any")) => (k == "any", f["children"].as_array().cloned().unwrap_or_default()),
        _ => (false, vec![f.clone()]),
    }
}

pub fn filter_with(any: bool, rules: Vec<Value>) -> Value {
    if rules.is_empty() { Value::Null } else { json!({ "kind": if any { "any" } else { "all" }, "children": rules }) }
}

/// A rule in words.
pub fn say_rule(ws: &Workspace, f: &Value) -> String {
    let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
    let titled = |id: &str| match id {
        "this" => "this".to_string(),
        "this-parent" => "the one above this".to_string(),
        id => ws.find(id).map_or_else(|| "a node that is gone".into(), |k| ws.title(k)),
    };
    let when = |d: String| match d.as_str() {
        "today" => "today".to_string(),
        "this-day" => "this day".into(),
        d => dates::read_moment(d).map_or(d.to_string(), |m| dates::day_label(m.date())),
    };
    match s("kind").as_str() {
        "text" => format!("says “{}”", s("text")),
        "tag" => {
            let tags = f["tags"].as_array().map(|t| t.iter().filter_map(Value::as_str).map(|t| format!("#{t}")).collect::<Vec<_>>()).unwrap_or_default();
            match s("op").as_str() {
                "exists" => "has a tag".into(),
                "not-exists" => "has no tag".into(),
                "has-all" => tags.join(" and "),
                _ => tags.join(" or "),
            }
        }
        "task" => match s("state").as_str() {
            "todo" => "not done".into(),
            "done" => "done".into(),
            _ => "is a task".into(),
        },
        "shape" => if s("shape") == "children" { "has rows" } else { "in several places" }.into(),
        "block-kind" => format!("is a {}", s("is")),
        "time" => match s("op").as_str() {
            "within" => format!("{} in the last {} days", s("field"), f["days"]),
            op => format!("{} {op} {}", s("field"), when(s("date"))),
        },
        "relation" => format!("{} {}", s("relation").replace('-', " "), titled(&s("target"))),
        "property" => {
            let values: Vec<String> = f["values"].as_array().into_iter().flatten().map(|v| v["refBlockId"].as_str().map_or_else(|| v["raw"].as_str().or(v["dateConstant"].as_str()).unwrap_or("").to_string(), titled)).collect();
            match s("op").as_str() {
                "exists" => format!("{} is set", s("key")),
                "not-exists" => format!("{} is empty", s("key")),
                "neq" => format!("{} isn't {}", s("key"), values.join(" or ")),
                "lt" => format!("{} under {}", s("key"), values.join(", ")),
                "gt" => format!("{} over {}", s("key"), values.join(", ")),
                _ => format!("{} is {}", s("key"), values.join(" or ")),
            }
        }
        "not" => format!("not: {}", say_rule(ws, &f["child"])),
        "all" | "any" => {
            let (any, list) = rules(Some(f));
            format!("({})", list.iter().map(|r| say_rule(ws, r)).collect::<Vec<_>>().join(if any { " or " } else { " and " }))
        }
        "meaning" => format!("is about “{}”", s("text")),
        k => k.to_string(),
    }
}

impl Aleph {
    pub fn ask(&mut self, what: Ask) {
        let at = if what == Ask::Find { None } else { self.asking_at.take().or(self.caret_at) };
        // A date is picked on a calendar.
        if let Ask::Value(node, id) = &what
            && self.ws.definition(id).is_some_and(|d| d.kind == "date")
        {
            let old = self.ws.definition(id).filter(|d| !d.multi).and_then(|_| self.ws.own_fields(*node).into_iter().find(|f| f.def.as_ref() == Some(id))?.values.into_iter().find(|v| !v.is_empty()));
            self.asking = None;
            return self.pick_date(*node, id, old, at.unwrap_or(eframe::egui::pos2(460.0, 160.0)));
        }
        self.reached.take();
        self.asking = Some(Asking { what, query: String::new(), pick: 0, at });
    }

    /// A node's filter: a search node's own query, or its list's.
    pub fn filter(&self, key: Key) -> Option<Value> {
        let b = self.ws.block(key);
        if b.is_search() { b.query.as_deref().and_then(search::filter_of) } else { self.ws.view(key).filter }
    }

    fn choices(&self, what: &Ask, typed: &str) -> Vec<Choice> {
        let ws = &self.ws;
        let typed = typed.trim();
        let low = fold(typed);
        let mut out: Vec<Choice> = vec![];
        // Those that hold what is typed stay; what makes something new is added after.
        let narrow = |list: Vec<Choice>| list.into_iter().filter(|c| low.split_whitespace().all(|w| fold(&c.name).contains(w))).collect::<Vec<_>>();
        let marked = |c: Choice, on: bool| Choice { on, ..c };
        match what {
            Ask::Find => {
                out.extend(search::find(ws, typed, 9).into_iter().map(|k| choose(self.named(k), ws.path_to(k).last().map_or(String::new(), |p| self.crumb(*p)), Act::Node(k))));
                // Tags too, with their sign or without.
                let name = low.strip_prefix('#').unwrap_or(&low).replace('_', " ");
                if !name.is_empty() {
                    let mut tags: Vec<String> = self.all_tags().into_iter().filter(|t| fold(&t.replace('_', " ")).contains(&name)).collect();
                    tags.sort_by_key(|t| !fold(&t.replace('_', " ")).starts_with(&name));
                    out.extend(tags.into_iter().take(4).map(|t| choose(format!("#{}", t.replace('_', " ")), "Tag", Act::Go(Page::Tag(t)))));
                }
                if let Some(d) = dates::read_typed(typed) {
                    out.push(choose(dates::day_label(d), "Day", Act::Go(Page::Day(d))));
                }
                out.extend(narrow(ACTIONS.iter().filter(|a| a.id != "app.palette" && (!a.row || (!typed.is_empty() && !self.targets().is_empty()))).map(|a| choose(a.name, self.keys_named(a.id), Act::Run(a.id))).collect()));
            }
            Ask::Menu => {
                let Some(r) = self.targets().first().cloned() else { return out };
                out = narrow(self.row_actions(&r).into_iter().map(|a| choose(a.name, crate::actions::keys_here(a.keys), Act::Run(a.id))).collect());
            }
            Ask::Day(keys) => {
                let day = |n: String, d: chrono::NaiveDate| choose(n, dates::day_label(d), Act::Day(keys.clone(), d));
                let today = dates::today();
                let next = |n: u64| today + chrono::Days::new(n);
                match dates::read_typed(typed).filter(|d| *d >= today) {
                    Some(d) => out.push(choose(dates::day_label(d), "", Act::Day(keys.clone(), d))),
                    None => {
                        out = [("Today", 0), ("Tomorrow", 1)].map(|(n, d)| day(n.into(), next(d))).into();
                        out.extend((2..7).map(|n| day(next(n).format("%A").to_string(), next(n))));
                        out.extend([("In a week", 7), ("In two weeks", 14), ("In a month", 30)].map(|(n, d)| day(n.into(), next(d))));
                        out = narrow(out);
                    }
                }
            }
            Ask::Link => {
                let near = if typed.is_empty() { ws.library().into_iter().take(8).collect() } else { search::find(ws, typed, 12) };
                out.extend(near.into_iter().filter(|k| !ws.is_file(*k)).map(|k| choose(self.named(k), ws.path_to(k).last().map_or(String::new(), |p| self.crumb(*p)), Act::Link(k))));
                if !typed.is_empty() {
                    out.push(choose(format!("New node “{typed}”"), "", Act::LinkNew(typed.into())));
                }
            }
            Ask::Move(keys) | Ask::Place(keys) => {
                let place = matches!(what, Ask::Place(_));
                let put = |k: Key| Act::Put(keys.clone(), k, place);
                if fold("Notebook").contains(&low) {
                    out.push(choose("Notebook", "", put(ws.home())));
                }
                let today = dates::today();
                if fold("Today").contains(&low)
                    && let Some(d) = ws.day(today)
                {
                    out.push(choose("Today", dates::day_label(today), put(d)));
                }
                let near = if typed.is_empty() { ws.library().into_iter().take(8).collect() } else { search::find(ws, typed, 12) };
                out.extend(near.into_iter().filter(|k| !keys.iter().any(|m| ws.shown(*m) == *k)).map(|k| choose(self.named(k), ws.path_to(k).last().map_or(String::new(), |p| self.crumb(*p)), put(k))));
            }
            Ask::Tag(keys) => {
                let has = |t: &str| keys.iter().all(|k| ws.block(*k).tags.iter().any(|x| x == t));
                let mut all = narrow(self.all_tags().into_iter().map(|t| marked(choose(format!("#{}", t.replace('_', " ")), "", Act::Tag(keys.clone(), t.clone(), !has(&t))), has(&t))).collect());
                all.sort_by_key(|c| !c.on);
                out = all;
                let name = Workspace::tag_name(typed);
                if !name.is_empty() && !self.all_tags().contains(&name) {
                    out.push(choose(format!("New tag #{name}"), "", Act::Tag(keys.clone(), name, true)));
                }
            }
            Ask::Field(node) => {
                let defs = ws.definitions();
                out = narrow(defs.iter().map(|d| choose(&d.name, kind_name(&d.kind, d.values), Act::Ask(Ask::Value(*node, d.id.clone())))).collect());
                if !typed.is_empty() && !defs.iter().any(|d| fold(&d.name) == low) {
                    out.push(choose(format!("New field “{typed}”"), "", Act::Field(*node, typed.into())));
                }
            }
            Ask::Value(node, id) => {
                let held: Vec<String> = ws.own_fields(*node).into_iter().filter(|f| f.def.as_deref().unwrap_or(&f.name) == id).flat_map(|f| f.values).collect();
                let act = |value: Typed, on: bool| Act::Value { node: *node, field: id.clone(), value, on };
                let def = ws.definition(id);
                let options = def.as_ref().map(|d| ws.options(d)).unwrap_or_default();
                let named = |v: &str| inline::node_ids(v).next().and_then(|i| ws.find(&i));
                for o in &options {
                    let has = held.iter().any(|v| named(v) == Some(*o));
                    out.push(marked(choose(ws.title(*o), "", act(Typed::Node(*o), !has)), has));
                }
                out.extend(held.iter().filter(|v| !v.is_empty() && !named(v).is_some_and(|k| options.contains(&k))).map(|v| marked(choose(ws.value_label(v), "", act(Typed::Is(v.clone()), false)), true)));
                out = narrow(out);
                let known = out.iter().any(|c| fold(&c.name) == low);
                let Some(d) = def else {
                    if !typed.is_empty() && !known {
                        out.push(choose(typed, "", act(Typed::Is(typed.into()), true)));
                    }
                    return out;
                };
                let date = dates::read_typed(typed);
                match (d.kind.as_str(), d.values) {
                    _ if known => {}
                    ("date", _) => {
                        let today = dates::today();
                        let near = [("Today", today), ("Tomorrow", today + chrono::Days::new(1)), ("In a week", today + chrono::Days::new(7))];
                        match date {
                            Some(d) => out.push(choose(dates::day_label(d), "", act(Typed::Day(d), true))),
                            None => out.extend(narrow(near.map(|(n, d)| choose(n, dates::day_label(d), act(Typed::Day(d), true))).into())),
                        }
                    }
                    ("number", _) => {
                        if typed.parse::<f64>().is_ok() {
                            out.push(choose(typed, "", act(Typed::Is(typed.into()), true)));
                        }
                    }
                    (_, ValuesMode::Fixed) if !typed.is_empty() => out.push(choose(format!("New option “{typed}”"), "", act(Typed::Option(typed.into()), true))),
                    (_, ValuesMode::Fixed) => {}
                    (_, mode) if !typed.is_empty() => {
                        if mode == ValuesMode::Freeform {
                            out.push(choose(format!("“{typed}”"), "Text", act(Typed::Is(typed.into()), true)));
                        }
                        if let Some(d) = date {
                            out.push(choose(dates::day_label(d), "Day", act(Typed::Day(d), true)));
                        }
                        out.extend(search::find(ws, typed, 6).into_iter().map(|k| choose(self.named(k), ws.path_to(k).last().map_or(String::new(), |p| self.crumb(*p)), act(Typed::Node(k), true))));
                        out.push(choose(format!("New node “{typed}”"), "", act(Typed::NewNode(typed.into()), true)));
                    }
                    _ => {}
                }
            }
            Ask::Language(k) => {
                let now = ws.block(*k).code_header.as_deref().and_then(|h| h.split_whitespace().next()).unwrap_or("");
                out = narrow(LANGUAGES.iter().map(|(org, name)| marked(choose(*name, "", Act::Language(*k, (*org).into())), *org == now)).collect());
                if out.is_empty() && !typed.contains(char::is_whitespace) {
                    out.push(choose(typed, "", Act::Language(*k, typed.into())));
                }
            }
            Ask::Icon(k) => {
                let now = ws.setting(*k, "ICON");
                let icon = |e: &str| Act::Setting(*k, "ICON", Some(e.into()));
                if now.is_some() && typed.is_empty() {
                    out.push(choose("Remove", "", Act::Setting(*k, "ICON", None)));
                }
                // One typed or pasted is itself.
                if let Some(e) = emojis::get(typed) {
                    out.push(choose(e.name(), e.as_str(), icon(e.as_str())));
                }
                let fits = |e: &emojis::Emoji| low.split_whitespace().all(|w| e.name().contains(w) || e.shortcodes().any(|s| s.contains(w)));
                let mut all: Vec<&emojis::Emoji> = emojis::iter().filter(|e| fits(e) && crate::emoji::is_drawn(e.as_str())).collect();
                all.sort_by_key(|e| !low.is_empty() && !e.name().starts_with(&low));
                out.extend(all.into_iter().map(|e| marked(choose(e.name(), e.as_str(), icon(e.as_str())), now.as_deref() == Some(e.as_str()))));
            }
            Ask::Relink(k, at, address) => {
                let say = match (typed, address) {
                    ("", true) => return out,
                    ("", false) => "Show what it leads to".to_string(),
                    (t, true) => format!("Lead to {t}"),
                    (t, false) => format!("Show “{t}”"),
                };
                out.push(choose(say, "", Act::Relink(*k, *at, *address, typed.into())));
            }
            Ask::Versions => out = narrow(self.versions_to_pick().into_iter().map(|(name, hint, on, act)| Choice { name, hint, on, act }).collect()),
            Ask::Names(k) => {
                out = narrow(ws.other_names(*k).into_iter().map(|n| marked(choose(&n, "", Act::Name(*k, n.clone(), false)), true)).collect());
                if !typed.is_empty() && !out.iter().any(|c| fold(&c.name) == low) {
                    out.push(choose(format!("Also called “{typed}”"), "", Act::Name(*k, typed.into(), true)));
                }
            }
            Ask::View(k) => {
                let v = ws.view(*k);
                let set = |f: &dyn Fn(&mut View)| {
                    let mut v = v.clone();
                    f(&mut v);
                    Act::View(*k, v)
                };
                for (name, l) in [("Outline", Layout::Outline), ("Document", Layout::Document), ("Tabs", Layout::Tabs), ("Cards", Layout::Cards)] {
                    out.push(marked(choose(name, "Layout", set(&|v| v.layout = l)), v.layout == l));
                }
                out.push(choose("Sort by…", v.sort.as_ref().map_or(String::new(), |s| self.sort_name(&s.0, s.1)), Act::Ask(Ask::Sort(*k))));
                out.push(choose("Group by…", v.group.as_ref().and_then(|g| ws.definition(g)).map_or(String::new(), |d| d.name), Act::Ask(Ask::Group(*k))));
                out.push(choose("Filter…", if v.filter.is_some() { "On" } else { "" }, Act::Ask(Ask::Rule(*k))));
                out.push(choose("Fields on the rows…", "", Act::Ask(Ask::Show(*k))));
                out.push(marked(choose("Hide what is done", "", set(&|v| v.hide_done = !v.hide_done)), v.hide_done));
                out.push(marked(choose("Show where each row is", "", set(&|v| v.show_path = !v.show_path)), v.show_path));
                if v != View::default() {
                    out.push(choose("Back to a plain list", "", Act::View(*k, View::default())));
                }
                out = narrow(out);
            }
            Ask::Sort(k) => {
                let v = ws.view(*k);
                let mut by = vec![("Text".to_string(), SortBy::Text), ("Created".into(), SortBy::Created), ("Edited".into(), SortBy::Edited)];
                by.extend(ws.definitions().into_iter().map(|d| (d.name, SortBy::Field(d.id))));
                out.push(marked(choose("As you order it", "", Act::View(*k, View { sort: None, ..v.clone() })), v.sort.is_none()));
                for (name, b) in by {
                    let now = v.sort.as_ref().filter(|s| s.0 == b).map(|s| s.1);
                    // Picked again, it turns around.
                    let desc = now.is_some_and(|d| !d);
                    let hint = now.map_or("", |d| if d { "Last first" } else { "First first" });
                    out.push(marked(choose(name, hint, Act::View(*k, View { sort: Some((b, desc)), ..v.clone() })), now.is_some()));
                }
                out = narrow(out);
            }
            Ask::Group(k) => {
                let v = ws.view(*k);
                out.push(marked(choose("No groups", "", Act::View(*k, View { group: None, ..v.clone() })), v.group.is_none()));
                out.extend(ws.definitions().into_iter().map(|d| marked(choose(&d.name, "", Act::View(*k, View { group: Some(d.id.clone()), ..v.clone() })), v.group.as_ref() == Some(&d.id))));
                out = narrow(out);
            }
            Ask::Show(k) => {
                let v = ws.view(*k);
                let shown = v.shown_fields();
                out = narrow(
                    ws.definitions()
                        .into_iter()
                        .map(|d| {
                            let on = shown.contains(&d.id);
                            let mut list = shown.clone();
                            if on { list.retain(|i| *i != d.id) } else { list.push(d.id.clone()) }
                            marked(choose(d.name, "", Act::View(*k, View { show: Some(list), ..v.clone() })), on)
                        })
                        .collect(),
                );
            }
            Ask::Rule(k) => out = self.rule_choices(*k, typed, &low),
            Ask::TagColor(t) => {
                let Some(k) = ws.tag_node(t) else { return out };
                let now = ws.tag_color(t);
                out = narrow(COLORS.iter().map(|c| marked(choose(*c, "", Act::Setting(k, "COLOR", Some((*c).into()))), now.as_deref() == Some(c))).collect());
            }
            Ask::ClipTag => {
                let now = ws.clip_tag().map(|k| ws.block(k).content.clone());
                out.push(marked(choose("None", "", Act::ClipTag(None)), now.is_none()));
                out.extend(self.all_tags().into_iter().map(|x| marked(choose(format!("#{x}"), "", Act::ClipTag(Some(x.clone()))), now.as_ref() == Some(&x))));
                out = narrow(out);
            }
            Ask::LevelTag(l) => {
                let now = ws.calendar_tag(l);
                out.push(marked(choose("None", "", Act::LevelTag(l, None)), now.is_none()));
                out.extend(self.all_tags().into_iter().map(|x| marked(choose(format!("#{x}"), "", Act::LevelTag(l, Some(x.clone()))), now == Some(x.as_str()))));
                out = narrow(out);
            }
            Ask::TagExtends(t) => {
                let Some(k) = ws.tag_node(t) else { return out };
                let now = ws.setting(k, "EXTENDS");
                out.push(marked(choose("Nothing", "", Act::Setting(k, "EXTENDS", None)), now.is_none()));
                // One that comes from this tag can't be what it extends.
                let under = ws.extended_by(t);
                out.extend(self.all_tags().into_iter().filter(|x| !under.contains(x)).map(|x| marked(choose(format!("#{x}"), "", Act::Setting(k, "EXTENDS", Some(x.clone()))), now.as_ref() == Some(&x))));
                out = narrow(out);
            }
            Ask::Keep(url) => {
                let one = |name: &str, hint: &str, article, copy, archive| choose(name, hint, Act::Keep(url.clone(), crate::keep::Parts { article, copy, archive }));
                out = narrow(vec![
                    one("The article and a copy", "In the Library", true, true, false),
                    one("The article", "As rows", true, false, false),
                    one("A copy", "One file in this folder", false, true, false),
                    one("All, and the Wayback Machine", "Sends the address there", true, true, true),
                ]);
            }
            Ask::TagChildren(t) => {
                let Some(k) = ws.tag_node(t) else { return out };
                let now = ws.setting(k, "CHILDREN");
                out.push(marked(choose("None", "", Act::Setting(k, "CHILDREN", None)), now.is_none()));
                out.extend(self.all_tags().into_iter().map(|x| marked(choose(format!("#{x}"), "", Act::Setting(k, "CHILDREN", Some(x.clone()))), now.as_ref() == Some(&x))));
                out = narrow(out);
            }
            Ask::TagField(t) => {
                let own = ws.own_tag_fields(t);
                let defs = ws.definitions();
                out = narrow(defs.iter().map(|d| marked(choose(&d.name, kind_name(&d.kind, d.values), Act::TagField(t.clone(), d.id.clone())), own.contains(&d.id))).collect());
                out.sort_by_key(|c| !c.on);
                if !typed.is_empty() && !defs.iter().any(|d| fold(&d.name) == low) {
                    out.push(choose(format!("New field “{typed}”"), "", Act::TagField(t.clone(), format!("new:{typed}"))));
                }
            }
            Ask::TagName(t) => {
                if !typed.is_empty() {
                    out.push(choose(format!("Rename to #{}", Workspace::tag_name(typed)), "", Act::TagName(t.clone(), typed.into())));
                }
            }
            Ask::TagInstead(t) => {
                out = narrow(self.all_tags().into_iter().filter(|x| x != t).map(|x| choose(format!("#{x}"), "", Act::TagInstead(t.clone(), x))).collect());
                let name = Workspace::tag_name(typed);
                if !name.is_empty() && ws.tag_node(&name).is_none() {
                    out.push(choose(format!("New tag #{name}"), "", Act::TagInstead(t.clone(), name)));
                }
            }
            Ask::Connect(from) => {
                let reach = self.reach(*from);
                let near = if typed.is_empty() {
                    let mut all: Vec<Key> = reach.iter().copied().filter(|k| self.ws.get(*k).is_some()).collect();
                    ws.newest_first(&mut all);
                    all
                } else {
                    search::find(ws, typed, usize::MAX).into_iter().filter(|k| reach.contains(k)).collect()
                };
                out = near.into_iter().take(10).map(|k| choose(self.named(k), ws.path_to(k).last().map_or(String::new(), |p| self.crumb(*p)), Act::Trail(*from, k))).collect();
            }
            Ask::Kind(k) => {
                let kind = ws.setting(*k, "TYPE").unwrap_or_else(|| "free".into());
                let mode = ws.setting(*k, "VALUES");
                let is = |a: &str, b: Option<&str>| kind == a && mode.as_deref() == b;
                for (name, t, m) in [("Anything", "free", None), ("A list of options", "free", Some("fixed")), ("Nodes", "free", Some("nodes")), ("Numbers", "number", None), ("Dates", "date", None)] {
                    let act = Act::Setting(*k, "TYPE", Some(format!("{t} {}", m.unwrap_or(""))));
                    out.push(marked(choose(name, "", act), is(t, m)));
                }
            }
        }
        out
    }

    fn rule_choices(&self, k: Key, typed: &str, low: &str) -> Vec<Choice> {
        let ws = &self.ws;
        let (any, now) = rules(self.filter(k).as_ref());
        let mut list: Vec<Value> = vec![];
        if !typed.is_empty() {
            list.push(json!({ "kind": "text", "text": typed, "exact": false }));
            list.push(json!({ "kind": "meaning", "text": typed, "count": 25 }));
        }
        list.extend([
            json!({ "kind": "task", "state": "todo" }),
            json!({ "kind": "task", "state": "done" }),
            json!({ "kind": "task", "state": "any" }),
            json!({ "kind": "time", "field": "created", "op": "on", "date": "today" }),
            json!({ "kind": "time", "field": "edited", "op": "within", "days": 7 }),
            json!({ "kind": "time", "field": "created", "op": "within", "days": 30 }),
            json!({ "kind": "tag", "op": "exists", "tags": [] }),
            json!({ "kind": "tag", "op": "not-exists", "tags": [] }),
            json!({ "kind": "shape", "shape": "children" }),
            json!({ "kind": "shape", "shape": "multi-placed" }),
            json!({ "kind": "block-kind", "is": "code" }),
            json!({ "kind": "block-kind", "is": "link" }),
            json!({ "kind": "relation", "relation": "references", "target": "this" }),
        ]);
        list.extend(self.all_tags().into_iter().map(|t| json!({ "kind": "tag", "op": "has-any", "tags": [t] })));
        for d in ws.definitions() {
            let field = |op: &str, values: Value| json!({ "kind": "property", "key": d.name, "propertyId": d.id, "op": op, "values": values });
            list.push(field("exists", json!([])));
            list.push(field("not-exists", json!([])));
            for o in ws.options(&d) {
                let v = json!([{ "type": "free", "raw": "", "refBlockId": ws.id(o) }]);
                list.push(field("eq", v.clone()));
                list.push(field("neq", v));
            }
            if d.kind == "number" && typed.parse::<f64>().is_ok() {
                for op in ["eq", "lt", "gt"] {
                    list.push(field(op, json!([{ "type": "number", "raw": typed }])));
                }
            }
        }
        if typed.chars().count() > 1 {
            let nodes: Vec<Key> = search::find(ws, typed, 4);
            for id in nodes.iter().filter_map(|n| ws.id(*n)) {
                list.extend(["references", "child-of", "descendant-of"].map(|r| json!({ "kind": "relation", "relation": r, "target": id })));
            }
        }
        let names: Vec<Choice> = list
            .into_iter()
            .map(|r| {
                let mut all = now.clone();
                let on = all.contains(&r);
                if on { all.retain(|x| *x != r) } else { all.push(r.clone()) }
                Choice { name: say_rule(ws, &r), hint: String::new(), on, act: Act::Filter(k, filter_with(any, all)) }
            })
            .collect();
        names.into_iter().filter(|c| low.split_whitespace().all(|w| fold(&c.name).contains(w))).collect()
    }

    pub fn sort_name(&self, by: &SortBy, desc: bool) -> String {
        let name = match by {
            SortBy::Text => "text".into(),
            SortBy::Created => "created".into(),
            SortBy::Edited => "edited".into(),
            SortBy::Field(id) => self.ws.definition(id).map_or("a field that is gone".into(), |d| d.name),
        };
        if desc { format!("{name}, last first") } else { name }
    }

    pub fn all_tags(&self) -> Vec<String> {
        let mut out: Vec<String> = self.ws.tags().map(|t| t.0.to_string()).collect();
        if let Some(root) = self.ws.root("tags.org") {
            out.extend(self.ws.node(root).children.iter().map(|k| self.ws.block(*k).content.clone()).filter(|t| !t.is_empty()));
        }
        out.sort_by_key(|t| search::collate(t));
        out.dedup();
        out
    }

    pub fn ask_box(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.asking.take() else { return };
        // What it is about may have gone meanwhile: an empty row that was left, or one undone.
        let gone = |k: &Key| self.ws.get(*k).is_none();
        if a.what.about().iter().any(gone) || self.menu.as_ref().is_some_and(|r| gone(&r.key) || gone(&r.node)) {
            self.menu = None;
            return;
        }
        let t = self.theme.clone();
        let list = self.choices(&a.what, &a.query);
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            let mut hit = |k: K| i.consume_key(egui::Modifiers::NONE, k);
            (hit(K::ArrowUp), hit(K::ArrowDown), hit(K::Enter), hit(K::Escape))
        });
        let icons = matches!(a.what, Ask::Icon(_));
        if icons && !list.is_empty() {
            let (left, right) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, K::ArrowLeft), i.consume_key(egui::Modifiers::NONE, K::ArrowRight)));
            let by = (usize::from(down) * ACROSS + usize::from(right)) as isize - (usize::from(up) * ACROSS + usize::from(left)) as isize;
            a.pick = a.pick.checked_add_signed(by).filter(|p| *p < list.len()).unwrap_or(a.pick.min(list.len() - 1));
        } else if !list.is_empty() {
            a.pick = (a.pick.min(list.len() - 1) + list.len() + usize::from(down) - usize::from(up)) % list.len();
        }
        let mut chosen = enter.then(|| list.get(a.pick).map(|c| c.act.clone())).flatten();
        let (hint, wide) = match &a.what {
            Ask::Find => ("Find a node, or an action", 560.0),
            Ask::Menu => ("What to do", 280.0),
            Ask::Move(_) => ("Move to", 380.0),
            Ask::Place(_) => ("Place also in", 380.0),
            Ask::Day(_) => ("Bring back on", 300.0),
            Ask::Link => ("Link to", 380.0),
            Ask::Tag(_) => ("Tag", 280.0),
            Ask::Field(_) => ("Field", 300.0),
            Ask::Value(..) => ("Value", 320.0),
            Ask::Language(_) => ("Language", 240.0),
            Ask::Names(_) => ("Another name", 300.0),
            Ask::Icon(_) => ("Find an icon", 326.0),
            Ask::Relink(_, _, false) => ("What the link shows", 340.0),
            Ask::Relink(..) => ("Where the link leads", 420.0),
            Ask::Versions => ("Every version", 460.0),
            Ask::View(_) => ("View", 300.0),
            Ask::Sort(_) => ("Sort by", 280.0),
            Ask::Group(_) => ("Group by", 280.0),
            Ask::Show(_) => ("Fields to show", 280.0),
            Ask::Rule(_) => ("Rule, or words it says", 360.0),
            Ask::TagColor(_) => ("Color", 220.0),
            Ask::TagExtends(_) => ("Extends", 260.0),
            Ask::Keep(_) => ("Keep this page", 420.0),
            Ask::TagChildren(_) => ("Tag its nodes’ children take", 280.0),
            Ask::LevelTag("year") => ("Tag for every year", 260.0),
            Ask::LevelTag("month") => ("Tag for every month", 260.0),
            Ask::LevelTag(_) => ("Tag for every day", 260.0),
            Ask::ClipTag => ("Tag for clippings", 260.0),
            Ask::TagField(_) => ("Field", 300.0),
            Ask::TagName(_) => ("New name", 300.0),
            Ask::TagInstead(_) => ("Replace with", 300.0),
            Ask::Kind(_) => ("Values", 260.0),
            Ask::Connect(_) => ("Connect to", 380.0),
        };
        let area = egui::Area::new(Id::new("ask")).order(egui::Order::Foreground).constrain(true);
        let area = match a.at {
            Some(p) => area.fixed_pos(p + vec2(0.0, 4.0)),
            None => {
                let dim = Color32::from_rgba_unmultiplied(21, 22, 30, if t.dark { 130 } else { 60 });
                ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("scrim"))).rect_filled(ctx.content_rect(), crate::shell::corners(ctx, true, true), dim);
                area.anchor(Align2::CENTER_TOP, vec2(0.0, (ctx.content_rect().height() * 0.12).max(40.0)))
            }
        };
        let shown = area.show(ctx, |ui| {
            let big = a.at.is_none();
            let frame = if big { card(&t).corner_radius(14.0).inner_margin(egui::Margin { left: 6, right: 6, top: 0, bottom: 6 }) } else { card(&t) };
            frame.show(ui, |ui| {
                ui.set_width(if big { wide - 14.0 } else { wide });
                ui.spacing_mut().item_spacing.y = if big { 0.0 } else { 1.0 };
                // The big one is a bar: its sign, the words, and a rule over what is found.
                let pad = if big { egui::Margin { left: 42, right: 12, top: 17, bottom: 17 } } else { egui::Margin::same(7) };
                let field = egui::TextEdit::singleline(&mut a.query).hint_text(egui::RichText::new(hint).size(if big { 18.0 } else { theme::BODY })).font(FontId::proportional(if big { 18.0 } else { theme::BODY })).frame(egui::Frame::new().inner_margin(pad)).desired_width(f32::INFINITY);
                let r = ui.add(field);
                if big {
                    let bar = r.rect;
                    crate::icons::paint(ui.painter(), crate::icons::SEARCH_16, egui::pos2(bar.left() + 22.0, bar.center().y), 18.0, t.faint);
                    ui.painter().hline(bar.x_range().expand(6.0), bar.bottom(), egui::Stroke::new(1.0, t.rule));
                    ui.add_space(4.0);
                }
                r.request_focus();
                if r.changed() {
                    a.pick = 0;
                }
                if icons {
                    if let Some(i) = icon_grid(ui, &t, &list, a.pick, up || down) {
                        chosen = Some(list[i].act.clone());
                    }
                    return;
                }
                if list.is_empty() && !a.query.trim().is_empty() {
                    let none = if matches!(a.what, Ask::Connect(_)) { "Nothing it reaches has this name." } else { "Nothing found." };
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(egui::RichText::new(none).size(13.0).color(t.muted)).selectable(false));
                    });
                    return;
                }
                egui::ScrollArea::vertical().max_height(if big { ctx.content_rect().height() * 0.5 } else { 360.0 }).show(ui, |ui| {
                    let mut group = "";
                    for (i, c) in list.iter().enumerate() {
                        let its = if big { group_of(&c.act) } else { "" };
                        if its != group {
                            group = its;
                            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), if i == 0 { 26.0 } else { 32.0 }), egui::Sense::hover());
                            ui.painter().text(rect.left_bottom() + vec2(10.0, -12.0), Align2::LEFT_CENTER, its, theme::semibold(12.0), t.muted);
                        }
                        let name = if c.on { format!("✔ {}", c.name) } else { c.name.clone() };
                        let r = crate::chrome::line(ui, &t, &name, &c.hint, i == a.pick, if big { 38.5 } else { 32.0 });
                        if i == a.pick && (up || down) {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            chosen = Some(c.act.clone());
                        }
                    }
                });
            })
        });
        let away = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p))) && !std::mem::take(&mut self.asked_now);
        self.asked_now = false;
        match chosen {
            Some(act) => {
                self.asking_at = a.at;
                // What is ticked on and off stays open for the next one.
                let again = matches!(&act, Act::Tag(..) | Act::Filter(..) | Act::TagField(..) | Act::Name(..)) || matches!((&act, &a.what), (Act::View(..), Ask::Show(_) | Ask::Sort(_)));
                let more = matches!(&act, Act::Value { node, field, .. } if self.ws.definition(field).is_some_and(|d| d.multi && d.values != ValuesMode::Freeform) && self.ws.get(*node).is_some());
                let stay = again && a.query.is_empty() || more;
                self.act_on(act, ctx);
                if self.asking.is_none() && stay {
                    a.query.clear();
                    self.asking = Some(a);
                } else {
                    self.asking_at = None;
                }
            }
            None if !escape && !away => self.asking = Some(a),
            None => self.menu = None,
        }
    }

    pub fn act_on(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Go(p) => return self.go(p),
            Act::Node(k) => return self.go_node(k),
            Act::Run(id) => return self.run(id, ctx),
            Act::Version(i) => return self.to_version(i),
            Act::FetchModel => return self.fetch_model(),
            Act::Ask(a) => return self.ask(a),
            _ => {}
        }
        self.ws.end_typing();
        match act {
            Act::Link(_) | Act::LinkNew(_) => {
                let to = match act {
                    Act::Link(k) => k,
                    Act::LinkNew(name) => self.ws.new_page(&name),
                    _ => return,
                };
                let id = self.ws.ensure_id(to);
                let did = self.edit.as_mut().map(|e| (e.row.uid, e.line.link_to(&format!("id:{id}"))));
                match did {
                    Some((_, true)) => self.typed(),
                    Some((uid, false)) => self.ring(uid),
                    None => {}
                }
                return self.ws.end_typing();
            }
            Act::Day(keys, day) => {
                self.last = Some(Last::Day(day));
                if self.bring_back(&keys, day) > 0 {
                    self.say(&format!("Placed on {}.", dates::day_label(day)));
                } else if let Some(r) = self.targets().first() {
                    self.ring(r.uid);
                }
            }
            Act::Put(keys, to, place) => {
                if !place {
                    self.last = Some(Last::Move(self.ws.ensure_id(to)));
                }
                for k in keys {
                    if place { self.ws.place_also(k, to, usize::MAX).is_some() } else { self.ws.move_to(k, to, usize::MAX) };
                }
                self.say(&format!("{} “{}”.", if place { "Placed in" } else { "Moved to" }, self.ws.title(to)));
            }
            Act::Tag(keys, tag, on) => {
                self.last = Some(Last::Tag(tag.clone(), on));
                for k in keys {
                    if on { self.ws.add_tag(k, &tag) } else { self.ws.remove_tag(k, &tag) }
                }
            }
            Act::Field(node, name) => {
                let id = self.ws.ensure_field(&name, "free");
                self.ask(Ask::Value(node, id));
            }
            Act::Value { node, field, value, on } => self.pick_value(node, &field, value, on),
            Act::Date(node, field, old) => {
                let at = self.asking_at.take().unwrap_or_default();
                return self.pick_date(node, &field, Some(old), at);
            }
            Act::Language(k, l) => self.ws.set_language(k, &l),
            Act::Relink(k, at, address, text) => {
                let mut line = self.line_of(k, crate::app::Part::Text);
                let own = match line.atoms().get(at) {
                    Some(Atom::Pill { target: Target::Node(id), .. }) => self.ws.find(id).map(|k| self.ws.title(k)),
                    Some(Atom::Pill { target: Target::Web(w), .. }) => Some(w.clone()),
                    _ => None,
                };
                if address {
                    line.relink(at, None, Some(&text));
                } else {
                    line.relink(at, Some(if text.is_empty() { own.as_deref().unwrap_or("") } else { &text }), None);
                }
                self.ws.set_text(k, &line.raw());
                self.read_line();
            }
            Act::Name(k, name, on) => {
                let mut names = self.ws.other_names(k);
                names.retain(|n| *n != name);
                if on {
                    names.push(name);
                }
                self.ws.set_other_names(k, &names);
            }
            Act::View(k, v) => {
                self.ws.ensure_id(k);
                self.ws.set_view(k, &v);
            }
            Act::Filter(k, f) => {
                if self.ws.block(k).is_search() {
                    self.ws.set_filter(k, &f);
                } else {
                    let v = View { filter: Some(f).filter(|f| !f.is_null()), ..self.ws.view(k) };
                    self.ws.set_view(k, &v);
                }
            }
            Act::Setting(k, "TYPE", Some(v)) => {
                let (kind, mode) = v.split_once(' ').unwrap_or((&v, ""));
                self.ws.set_setting(k, "TYPE", Some(kind));
                self.ws.set_setting(k, "VALUES", (!mode.is_empty()).then_some(mode));
            }
            Act::Setting(k, name, v) => self.ws.set_setting(k, name, v.as_deref()),
            Act::TagField(tag, field) => {
                let id = match field.strip_prefix("new:") {
                    Some(name) => self.ws.ensure_field(name, "free"),
                    None => field,
                };
                self.ws.toggle_tag_field(&tag, &id);
            }
            Act::TagTask(tag) => self.ws.toggle_tag_task(&tag),
            Act::TagName(tag, name) => {
                if self.ws.rename_tag(&tag, &name) {
                    self.page = Page::Tag(Workspace::tag_name(&name));
                } else {
                    self.say("Another tag has that name already. Replace… joins the two.");
                }
            }
            Act::TagInstead(tag, next) => {
                if self.ws.replace_tag(&tag, &next) {
                    self.page = Page::Tag(Workspace::tag_name(&next));
                }
            }
            Act::Trail(from, to) => {
                let [from, to] = [from, to].map(|k| self.ws.ensure_id(k));
                self.done(None);
                let page = Page::Connect(from, to);
                if matches!(self.page, Page::Connect(..)) { self.go(page) } else { self.open_to_side(page) }
                return;
            }
            Act::TrailKeep(stops, into) => return self.keep_path(&stops, into),
            Act::TrailAway(stops) => return self.dismiss_path(stops),
            Act::TrailFold(stops) => {
                if let Some(q) = &mut self.trail
                    && !q.unfolded.remove(&stops)
                {
                    q.unfolded.insert(stops);
                }
                return;
            }
            Act::TrailAgain(k) => {
                self.trail_again = (self.trail_again != Some(k)).then_some(k);
                return;
            }
            Act::TagText(tag) => self.ws.toggle_built(&tag),
            Act::LinkMention(row, to) => {
                self.ws.link_mention(row, to);
            }
            Act::Keep(url, parts) => self.keep_page(&url, parts, ctx),
            Act::ClipTag(tag) => self.ws.set_clip_tag(tag.as_deref()),
            Act::LevelTag(level, tag) => {
                let id = tag.map(|t| {
                    let k = self.ws.ensure_tag(&t);
                    self.ws.ensure_id(k)
                });
                self.done(None);
                let wrote = self.ws.settings.set_calendar_tag(level, id.as_deref());
                self.set_kept(wrote);
                self.settle_level();
                self.refresh();
            }
            Act::Template(tag) => {
                let k = self.ws.tag_template(&tag);
                self.done(None);
                return self.go(Page::Node(k));
            }
            Act::Restore(k) => self.ws.restore(k),
            Act::Gone(k) => self.ws.delete_for_good(k),
            Act::EmptyTrash => self.ws.trash().into_iter().for_each(|k| self.ws.delete_for_good(k)),
            _ => {}
        }
        self.done(None);
        self.refresh();
    }

    fn pick_value(&mut self, node: Key, field: &str, value: Typed, on: bool) {
        let def = self.ws.definition(field);
        let raw = match value {
            Typed::Is(v) => v,
            Typed::Day(d) => dates::org_date(d),
            Typed::Option(name) => match &def {
                Some(d) => self.ws.option_value(d, &name),
                None => name,
            },
            Typed::Node(k) => self.ws.link_to(k),
            Typed::NewNode(name) => {
                let k = self.ws.new_page(&name);
                self.ws.link_to(k)
            }
        };
        let id = |v: &str| inline::node_ids(v).next();
        let mut held: Vec<String> = self.ws.own_fields(node).into_iter().filter(|f| f.def.as_deref().unwrap_or(&f.name) == field).flat_map(|f| f.values).filter(|v| !v.is_empty()).collect();
        held.retain(|v| *v != raw && (id(v).is_none() || id(v) != id(&raw)));
        if on {
            if def.is_some_and(|d| !d.multi) {
                held.clear();
            }
            held.push(raw);
        }
        self.ws.set_field(node, field, &held);
        self.last = (!held.is_empty()).then(|| Last::Field(field.to_string(), held));
    }
}

/// Icons in a row of the picker.
const ACROSS: usize = 9;

/// The icons to pick from; the one pressed.
fn icon_grid(ui: &mut egui::Ui, t: &crate::theme::Theme, list: &[Choice], pick: usize, moved: bool) -> Option<usize> {
    let mut pressed = None;
    let side = 34.0;
    let mut area = egui::ScrollArea::vertical().max_height(side * 8.0);
    if moved {
        area = area.vertical_scroll_offset(((pick / ACROSS) as f32 - 4.0).max(0.0) * side);
    }
    area.show_rows(ui, side, list.len().div_ceil(ACROSS), |ui, rows| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        for row in rows {
            ui.horizontal(|ui| {
                for (i, c) in list.iter().enumerate().skip(row * ACROSS).take(ACROSS) {
                    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Icon {}", c.name)));
                    if i == pick || c.on || r.hovered() {
                        ui.painter().rect_filled(rect.shrink(1.0), 6.0, if i == pick { t.accent.gamma_multiply(0.16) } else { t.hover });
                    }
                    if c.hint.is_empty() {
                        // Takes the icon away.
                        let s = egui::Stroke::new(1.4, t.muted);
                        ui.painter().circle_stroke(rect.center(), 8.0, s);
                        ui.painter().line_segment([rect.center() + vec2(-5.6, 5.6), rect.center() + vec2(5.6, -5.6)], s);
                    } else {
                        crate::emoji::one(ui.painter(), &c.hint, rect.center(), 22.0, t.ink);
                    }
                    if r.clicked() {
                        pressed = Some(i);
                    }
                    r.on_hover_text(&c.name);
                }
            });
        }
    });
    pressed
}

/// The heading a choice of the find box stands under.
fn group_of(act: &Act) -> &'static str {
    match act {
        Act::Run(id) => match id.split('.').next() {
            Some("row" | "outline") => "Row",
            Some("text") => "Text",
            Some("page") => "Page",
            Some("go") => "Go to",
            _ => "Aleph",
        },
        Act::Go(Page::Tag(_)) => "Tags",
        Act::Go(Page::Day(_)) => "Days",
        _ => "Nodes",
    }
}

pub fn kind_name(kind: &str, mode: ValuesMode) -> &'static str {
    match (kind, mode) {
        ("number", _) => "Number",
        ("date", _) => "Date",
        (_, ValuesMode::Fixed) => "Options",
        (_, ValuesMode::Nodes) => "Nodes",
        _ => "",
    }
}
