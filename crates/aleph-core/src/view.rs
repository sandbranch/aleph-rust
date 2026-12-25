//! How a list shows its rows: sorted, grouped, filtered and laid out. Kept in
//! the drawer of the node whose list it is, in Aleph's words
//! (`packages/shared/src/types/view.ts`); the file keeps the rows' own order.

use crate::formula::Value as Worked;
use crate::formula::eval::Arg;
use crate::doc::{Key, Workspace};
use crate::fields::{FieldDef, slug};
use crate::org::Task;
use crate::search::{self, Test};
use crate::{dates, inline};
use serde_json::Value;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SortBy {
    Text,
    Created,
    Edited,
    /// A field, by its definition's id.
    Field(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Outline,
    Document,
    Tabs,
    Cards,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// What it sorts by, and whether the last comes first.
    pub sort: Option<(SortBy, bool)>,
    pub group: Option<String>,
    pub hide_done: bool,
    /// The query a row, or one under it, has to match.
    pub filter: Option<Value>,
    /// The fields each row shows; `None` for the field it sorts by.
    pub show: Option<Vec<String>>,
    pub show_path: bool,
    pub layout: Layout,
}

impl View {
    pub fn shown_fields(&self) -> Vec<String> {
        match (&self.show, &self.sort) {
            (Some(s), _) => s.clone(),
            (None, Some((SortBy::Field(id), _))) => vec![id.clone()],
            _ => vec![],
        }
    }
}

/// A list's rows as its view gives them: each group's label and its rows, one
/// group with no label when it isn't grouped.
pub type Groups = Vec<(Option<String>, Vec<Key>)>;

impl Workspace {
    /// The drawer key that names a definition (`propertyDrawerKey`).
    pub fn field_key(&self, id: &str, defs: &[FieldDef]) -> String {
        let bare = || format!("prop@{id}");
        let Some(name) = defs.iter().find(|d| d.id == id).and_then(|d| slug(&d.name)) else { return bare() };
        let alike: Vec<&str> = defs.iter().filter(|d| d.id != id && slug(&d.name).as_deref() == Some(&name)).map(|d| d.id.as_str()).collect();
        if alike.is_empty() && !crate::org::is_reserved(&name.to_uppercase()) {
            return name;
        }
        let shared = alike.iter().map(|o| id.bytes().zip(o.bytes()).take_while(|(a, b)| a == b).count() + 1).max().unwrap_or(0);
        format!("{name}@{}", &id[..shared.max(8).min(id.len())])
    }

    pub fn view(&self, key: Key) -> View {
        let set = |name: &str| self.setting(key, name);
        let (sort, group, show) = (set("SORT"), set("GROUP"), set("SHOW"));
        let defs = if sort.is_some() || group.is_some() || show.is_some() { self.definitions() } else { vec![] };
        let field = |k: &str| self.resolve_key(k, &defs).map(|d| d.id.clone());
        let named = |s: &str| s.trim().strip_prefix("field ").and_then(|k| field(k.trim()));
        View {
            sort: sort.and_then(|s| {
                let mut w = s.split_whitespace();
                let by = match w.next()?.to_lowercase().as_str() {
                    "text" => SortBy::Text,
                    "created" => SortBy::Created,
                    "edited" => SortBy::Edited,
                    "field" => SortBy::Field(field(w.next()?)?),
                    _ => return None,
                };
                Some((by, w.next().is_some_and(|d| d.eq_ignore_ascii_case("desc"))))
            }),
            group: group.and_then(|g| named(&g)),
            hide_done: set("FILTER").is_some_and(|f| f.trim() == "hide-done"),
            filter: set("FILTER_QUERY").and_then(|q| search::filter_of(&q)),
            show_path: show.as_ref().is_some_and(|s| s.split(',').any(|p| p.trim() == "path")),
            show: show.map(|s| s.split(',').filter_map(named).collect()),
            layout: match set("LAYOUT").unwrap_or_default().trim().to_lowercase().as_str() {
                "document" => Layout::Document,
                "tabs" => Layout::Tabs,
                "cards" => Layout::Cards,
                _ => Layout::Outline,
            },
        }
    }

    pub fn set_view(&mut self, key: Key, view: &View) {
        let defs = self.definitions();
        let field = |id: &String| format!("field {}", self.field_key(id, &defs));
        let sort = view.sort.as_ref().map(|(by, desc)| {
            let by = match by {
                SortBy::Text => "text".to_string(),
                SortBy::Created => "created".to_string(),
                SortBy::Edited => "edited".to_string(),
                SortBy::Field(id) => field(id),
            };
            format!("{by} {}", if *desc { "desc" } else { "asc" })
        });
        let default = View { show: None, ..view.clone() }.shown_fields();
        let plain = !view.show_path && if view.layout == Layout::Cards { view.show.is_none() } else { view.shown_fields() == default };
        let show = (!plain).then(|| view.show_path.then(|| "path".to_string()).into_iter().chain(view.shown_fields().iter().map(field)).collect::<Vec<_>>().join(", "));
        let layout = match view.layout {
            Layout::Outline => None,
            Layout::Document => Some("document"),
            Layout::Tabs => Some("tabs"),
            Layout::Cards => Some("cards"),
        };
        let lines = [
            ("SORT", sort),
            ("GROUP", view.group.as_ref().map(field)),
            ("FILTER", view.hide_done.then(|| "hide-done".to_string())),
            ("FILTER_QUERY", view.filter.as_ref().map(|f| serde_json::json!({ "filter": f }).to_string())),
            ("SHOW", show),
            ("LAYOUT", layout.map(str::to_string)),
        ];
        for (name, value) in lines {
            self.set_setting(key, name, value.as_deref());
        }
    }

    /// A list's rows as its view orders them. `rows` are the list's own, or
    /// what a search node found.
    pub fn in_view(&self, list: Key, rows: Vec<Key>, view: &View) -> Result<Groups, String> {
        let test = view.filter.as_ref().map(|f| Test::new(self, Some(list), f)).transpose()?;
        let mut rows: Vec<Key> = rows
            .into_iter()
            .filter(|r| {
                let node = self.shown(*r);
                (!view.hide_done || self.block(node).task != Some(Task::Done))
                    && test.as_ref().is_none_or(|t| self.subtree(node).into_iter().any(|k| t.holds(self.shown(k))))
            })
            .collect();
        if view.sort.is_none() && view.group.is_none() {
            return Ok(vec![(None, rows)]);
        }
        let defs = self.definitions();
        let first = |row: Key, id: &str| {
            // What a formula sets is sorted by what it comes to.
            match self.set_value(self.shown(row), id) {
                Some(Arg::One { value: Worked::Empty, .. }) => return None,
                Some(Arg::One { value: Worked::Number(n), .. }) => return Some(n.to_string()),
                Some(v) => return Some(v.show()),
                None => {}
            }
            self.own_fields_in(self.shown(row), &defs).into_iter().find(|f| f.def.as_deref() == Some(id)).and_then(|f| f.values.into_iter().next())
        };
        if let Some((by, desc)) = &view.sort {
            match by {
                SortBy::Text => self.sort_by(&mut rows, *desc, |r| Some(self.sort_text(r)).filter(|t| !t.is_empty()).map(|t| search::collate(&t)), Ord::cmp),
                SortBy::Created => self.sort_by(&mut rows, *desc, |r| search::created(self, self.shown(r)), Ord::cmp),
                SortBy::Edited => self.sort_by(&mut rows, *desc, |r| search::edited(self, self.shown(r)), Ord::cmp),
                SortBy::Field(id) => {
                    let options = self.option_ids(id, &defs);
                    self.sort_by(&mut rows, *desc, |r| first(r, id), |a, b| self.value_order(a, b, &options));
                }
            }
        }
        let Some(id) = &view.group else { return Ok(vec![(None, rows)]) };
        let options = self.option_ids(id, &defs);
        let name = defs.iter().find(|d| d.id == *id).map_or("value", |d| d.name.as_str());
        let mut groups: Vec<(Option<String>, Vec<Key>)> = vec![];
        for r in rows {
            let value = first(r, id);
            match groups.iter_mut().find(|g| g.0 == value) {
                Some(g) => g.1.push(r),
                None => groups.push((value, vec![r])),
            }
        }
        groups.sort_by(|a, b| last_when_none(&a.0, &b.0, |a, b| self.value_order(a, b, &options)));
        Ok(groups.into_iter().map(|(v, r)| (Some(v.map_or_else(|| format!("No {name}"), |v| self.value_label(&v))), r)).collect())
    }

    /// What a row is sorted by: its text, a file's link by its address as Aleph does.
    fn sort_text(&self, row: Key) -> String {
        let b = self.block(self.shown(row));
        if b.content.starts_with("[[") && !b.content.starts_with("[[id:") && !b.is_code() { b.content.clone() } else { self.title(row) }
    }

    fn sort_by<T>(&self, rows: &mut [Key], desc: bool, of: impl Fn(Key) -> Option<T>, cmp: impl Fn(&T, &T) -> Ordering) {
        let mut keyed: Vec<(Option<T>, Key)> = rows.iter().map(|r| (of(*r), *r)).collect();
        keyed.sort_by(|a, b| last_when_none(&a.0, &b.0, |a, b| if desc { cmp(b, a) } else { cmp(a, b) }));
        for (slot, (_, k)) in rows.iter_mut().zip(keyed) {
            *slot = k;
        }
    }

    fn option_ids(&self, field: &str, defs: &[FieldDef]) -> Vec<String> {
        defs.iter().find(|d| d.id == field).map(|d| self.options(d).into_iter().filter_map(|k| self.id(k).map(str::to_string)).collect()).unwrap_or_default()
    }

    /// Options in their list's order, numbers as numbers, the rest as text.
    fn value_order(&self, a: &str, b: &str, options: &[String]) -> Ordering {
        let rank = |v: &str| inline::node_ids(v).next().and_then(|id| options.iter().position(|o| *o == id));
        if let (Some(a), Some(b)) = (rank(a), rank(b)) {
            return a.cmp(&b);
        }
        let text = |v: &str| dates::read_org_date(v).map_or_else(|| self.value_label(v), |d| d.0);
        let (a, b) = (text(a), text(b));
        match (a.parse::<f64>(), b.parse::<f64>()) {
            (Ok(a), Ok(b)) => a.total_cmp(&b),
            _ => search::collate(&a).cmp(&search::collate(&b)),
        }
    }

    /// A value as a person reads it: a node's own name, a date said in words.
    pub fn value_label(&self, value: &str) -> String {
        if let Some(d) = dates::org_date_label(value) {
            return d;
        }
        let whole = value.starts_with("[[id:") && value.matches("[[").count() == 1 && value.ends_with("]]");
        match inline::node_ids(value).next().and_then(|id| self.find(&id)).filter(|_| whole) {
            Some(k) => self.title(k),
            None => inline::plain(value),
        }
    }
}

fn last_when_none<T>(a: &Option<T>, b: &Option<T>, cmp: impl Fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => cmp(a, b),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (None, None) => Ordering::Equal,
    }
}
