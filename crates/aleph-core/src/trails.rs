//! "Connect X to Y": the cheapest ways between two nodes through what is
//! written, a few that differ. What joins two nodes is a field, a link in a
//! text, or a place in the outline; nearness in meaning can join them too.
//! The rules, the costs and the order are Aleph's (`trail-*.ts`).

use crate::{Key, Workspace, dates, inline};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::rc::Rc;

/// The most steps a path takes, and the most paths an answer lists.
pub const MOST_HOPS: usize = 6;
const RESULTS: usize = 5;
/// A stop passes no path along a relation it has with more nodes than this.
const FAN_OUT: usize = 20;
/// A step walked lately costs this much of what it would.
const WALKED: f64 = 0.8;
/// How much more the steps of a path found cost in the next search.
const AGAIN: f64 = 3.0;
/// A path is another way when it has this many stops of its own.
const NEW_STOPS: usize = 2;
const SEARCHES: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Clone,
    Field,
    Link,
    Meaning,
    Parent,
}

impl Kind {
    fn cost(self) -> f64 {
        match self {
            Self::Field => 0.5,
            Self::Link | Self::Clone => 1.0,
            Self::Parent => 3.0,
            Self::Meaning => 1.5,
        }
    }
}

/// How nodes near in meaning join.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    /// How many nodes each side holds.
    pub side: usize,
    pub least: f64,
    pub each: usize,
    pub scale: f64,
}

/// Aleph's rule, for a model that calls other things near: two nodes only just
/// near are as far apart as in Aleph, 1.2 more than two that say the same.
pub const NEAR: Near = Near { side: 300, least: LEAST, each: 3, scale: 10.0 * (1.0 - 0.88) / (1.0 - LEAST) };
const LEAST: f64 = crate::meaning::NEAR as f64;

#[derive(Clone, Debug)]
pub struct Edge {
    pub to: Key,
    pub kind: Kind,
    pub reason: Rc<str>,
    pub cost: f64,
    pub score: Option<f64>,
}

/// One step of a path, into its stop.
#[derive(Clone, Debug, PartialEq)]
pub struct Hop {
    pub kind: Kind,
    pub reason: Rc<str>,
    pub score: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub stops: Vec<Key>,
    pub hops: Vec<Hop>,
    pub cost: f64,
    /// The paths that go the same way, folded under it.
    pub alike: Vec<Path>,
}

#[derive(Default)]
pub struct Graph {
    pub edges: HashMap<Key, Vec<Edge>>,
    pub meaning: HashMap<Key, Vec<Edge>>,
    /// What each node is placed under.
    pub parents: HashMap<Key, Vec<Key>>,
    pub degree: HashMap<Key, usize>,
    pub crowded: HashSet<(Key, Rc<str>)>,
    /// Never a stop in the middle: files, days, tags, and what Aleph keeps fields in.
    pub closed: HashSet<Key>,
    /// What order equal costs are taken in.
    pub ids: HashMap<Key, String>,
}

fn pair(a: Key, b: Key) -> (Key, Key) {
    if a < b { (a, b) } else { (b, a) }
}

/// What a stop in the middle adds, so that a busy one costs more.
fn hub(degree: usize) -> f64 {
    1.0 + (1.0 + degree as f64).ln()
}

fn crowd(crowded: &mut HashSet<(Key, Rc<str>)>, key: Key, hops: &[Edge]) {
    let mut count: HashMap<&Rc<str>, usize> = HashMap::new();
    hops.iter().for_each(|e| *count.entry(&e.reason).or_default() += 1);
    crowded.extend(count.into_iter().filter(|c| c.1 > FAN_OUT).map(|c| (key, c.0.clone())));
}

/// A search's place in line: the cheapest first, then by id, then the fewest steps.
struct Label<'a>(f64, &'a str, usize, Key);

impl PartialEq for Label<'_> {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Label<'_> {}
impl PartialOrd for Label<'_> {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Label<'_> {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then_with(|| o.1.cmp(self.1)).then_with(|| o.2.cmp(&self.2))
    }
}

struct Step {
    from: Key,
    hop: Hop,
    plain: f64,
}

/// What a question leaves out or prefers.
#[derive(Default)]
pub struct Asked {
    /// The steps walked lately, the lower key first.
    pub walked: HashSet<(Key, Key)>,
    /// The paths sent away, by their stops.
    pub dismissed: Vec<Vec<Key>>,
}

impl Graph {
    fn id(&self, k: Key) -> &str {
        self.ids.get(&k).map_or("", String::as_str)
    }

    fn hub(&self, k: Key) -> f64 {
        hub(self.degree.get(&k).copied().unwrap_or(0))
    }

    /// Each step out of a node. The start of a question takes any of its own; a stop none of a crowded relation.
    fn hops(&self, node: Key, start: bool, meaning: bool) -> impl Iterator<Item = &Edge> {
        let near = self.meaning.get(&node).filter(|_| meaning);
        self.edges.get(&node).into_iter().chain(near).flatten().filter(move |e| start || self.crowded.is_empty() || !self.crowded.contains(&(node, e.reason.clone())))
    }

    /// The cheapest path within the most steps.
    fn cheapest(&self, from: Key, to: Key, penalty: &HashMap<(Key, Key), f64>, walked: &HashSet<(Key, Key)>, meaning: bool) -> Option<Path> {
        if from == to {
            return None;
        }
        let stop = |k: Key| if k == from || k == to { 0.0 } else { self.hub(k) };
        let mut best: HashMap<(Key, usize), f64> = HashMap::from([((from, 0), 0.0)]);
        let mut came: HashMap<(Key, usize), Step> = HashMap::new();
        // One settled at fewer steps was cheaper too.
        let mut settled: HashMap<Key, usize> = HashMap::new();
        let mut heap = BinaryHeap::from([Label(0.0, self.id(from), 0, from)]);
        while let Some(Label(so_far, _, hops, node)) = heap.pop() {
            if best.get(&(node, hops)).is_some_and(|b| so_far > *b) || settled.get(&node).is_some_and(|s| *s <= hops) {
                continue;
            }
            settled.insert(node, hops);
            if node == to {
                return Some(Self::path(&mut came, from, to, hops));
            }
            if hops == MOST_HOPS || (node != from && self.closed.contains(&node)) {
                continue;
            }
            for e in self.hops(node, node == from, meaning) {
                let next = e.to;
                if next == from || (next != to && self.closed.contains(&next)) || settled.get(&next).is_some_and(|s| *s <= hops + 1) {
                    continue;
                }
                let both = pair(node, next);
                let plain = e.cost * if walked.contains(&both) { WALKED } else { 1.0 } + (stop(node) + stop(next)) / 2.0;
                let cost = so_far + plain * penalty.get(&both).copied().unwrap_or(1.0);
                let at = (next, hops + 1);
                if let Some(old) = best.get(&at)
                    && (cost > *old || (cost == *old && self.id(node) >= self.id(came[&at].from)))
                {
                    continue;
                }
                best.insert(at, cost);
                came.insert(at, Step { from: node, hop: Hop { kind: e.kind, reason: e.reason.clone(), score: e.score }, plain });
                heap.push(Label(cost, self.id(next), hops + 1, next));
            }
        }
        None
    }

    fn path(came: &mut HashMap<(Key, usize), Step>, from: Key, to: Key, hops: usize) -> Path {
        let mut out = Path { stops: vec![to], hops: vec![], cost: 0.0, alike: vec![] };
        let (mut node, mut at) = (to, hops);
        while node != from || at != 0 {
            let step = came.remove(&(node, at)).expect("a step is kept for each label");
            out.hops.push(step.hop);
            out.cost += step.plain;
            node = step.from;
            at -= 1;
            out.stops.push(node);
        }
        out.stops.reverse();
        out.hops.reverse();
        out
    }

    /// The nodes nearest one through what is written; only those `keep` takes are counted.
    pub fn nearest(&self, from: Key, limit: usize, keep: impl Fn(Key) -> bool) -> Vec<Key> {
        let mut out = vec![];
        let mut best: HashMap<Key, f64> = HashMap::from([(from, 0.0)]);
        let mut done: HashSet<Key> = HashSet::new();
        let mut heap = BinaryHeap::from([Label(0.0, self.id(from), 0, from)]);
        while out.len() < limit
            && let Some(Label(so_far, _, hops, node)) = heap.pop()
        {
            if !done.insert(node) {
                continue;
            }
            if keep(node) {
                out.push(node);
            }
            if hops + 1 >= MOST_HOPS {
                continue;
            }
            let here = if node == from { 0.0 } else { self.hub(node) };
            for e in self.hops(node, node == from, false) {
                if done.contains(&e.to) || self.closed.contains(&e.to) {
                    continue;
                }
                let cost = so_far + e.cost + (here + self.hub(e.to)) / 2.0;
                if best.get(&e.to).is_some_and(|b| *b <= cost) {
                    continue;
                }
                best.insert(e.to, cost);
                heap.push(Label(cost, self.id(e.to), hops + 1, e.to));
            }
        }
        out
    }

    /// Every node a question from this one finds a path to by what is written, but for what it holds itself.
    pub fn reachable(&self, from: Key) -> HashSet<Key> {
        let mut seen = HashSet::from([from]);
        let mut level = vec![from];
        for _ in 0..MOST_HOPS {
            let mut next = vec![];
            for node in level {
                if node != from && self.closed.contains(&node) {
                    continue;
                }
                next.extend(self.hops(node, node == from, false).map(|e| e.to).filter(|k| seen.insert(*k)));
            }
            level = next;
        }
        seen.remove(&from);
        let held = |k: &Key| self.parents.get(k).is_some_and(|p| p.contains(&from));
        seen.retain(|k| !self.closed.contains(k) && !held(k));
        seen
    }

    /// Joins nodes on either side of a question that are near in meaning and that nothing joins yet.
    pub fn join_near(&mut self, left: &[Key], right: &[Key], score: impl Fn(Key, Key) -> f64, near: &Near) {
        let mut above: HashMap<Key, HashSet<Key>> = HashMap::new();
        for k in left.iter().chain(right) {
            let mut set = HashSet::new();
            let mut open = vec![*k];
            while let Some(k) = open.pop() {
                open.extend(self.parents.get(&k).into_iter().flatten().filter(|p| set.insert(**p)));
            }
            above.insert(*k, set);
        }
        let none = vec![];
        let tied = |a: Key, b: Key| {
            let (pa, pb) = (self.parents.get(&a).unwrap_or(&none), self.parents.get(&b).unwrap_or(&none));
            self.edges.get(&a).is_some_and(|e| e.iter().any(|e| e.to == b)) || pa.iter().any(|p| pb.contains(p)) || above[&a].contains(&b) || above[&b].contains(&a)
        };
        let mut found: Vec<(Key, Key, f64)> = vec![];
        let mut seen = HashSet::new();
        for (from, to) in [(left, right), (right, left)] {
            for a in from {
                let mut near_it: Vec<(Key, f64)> = to.iter().filter(|b| *b != a).map(|b| (*b, score(*a, *b))).filter(|s| s.1 >= near.least).collect();
                near_it.sort_by(|p, q| q.1.total_cmp(&p.1).then_with(|| self.id(p.0).cmp(self.id(q.0))));
                for (b, s) in near_it.into_iter().filter(|(b, _)| !tied(*a, *b)).take(near.each) {
                    if seen.insert(pair(*a, b)) {
                        found.push((*a, b, s));
                    }
                }
            }
        }
        let reason: Rc<str> = "close in meaning".into();
        for (a, b, s) in found {
            for (from, to) in [(a, b), (b, a)] {
                let cost = Kind::Meaning.cost() + near.scale * (1.0 - s);
                self.meaning.entry(from).or_default().push(Edge { to, kind: Kind::Meaning, reason: reason.clone(), cost, score: Some(s) });
            }
        }
        for (k, list) in &mut self.meaning {
            list.sort_by(|p, q| p.cost.total_cmp(&q.cost).then_with(|| self.ids.get(&p.to).cmp(&self.ids.get(&q.to))));
            crowd(&mut self.crowded, *k, list);
        }
    }

    /// Whether anything joins two nodes, by what is written alone or by meaning too.
    pub fn joins(&self, from: Key, to: Key, meaning: bool) -> bool {
        self.cheapest(from, to, &HashMap::new(), &HashSet::new(), meaning).is_some()
    }

    /// The paths for a question, the cheapest first, each a way of its own.
    pub fn find(&self, from: Key, to: Key, asked: &Asked, tags: impl Fn(Key) -> Vec<String>) -> Vec<Path> {
        let mut found: Vec<(Path, bool)> = vec![];
        let mut penalty: HashMap<(Key, Key), f64> = HashMap::new();
        let away = |p: &Path| asked.dismissed.contains(&p.stops);
        let listed = |f: &[(Path, bool)]| f.iter().filter(|p| p.1).count();
        for _ in 0..(SEARCHES * (RESULTS + asked.dismissed.len())).div_ceil(RESULTS) {
            if listed(&found) == RESULTS {
                break;
            }
            let Some(path) = self.cheapest(from, to, &penalty, &asked.walked, true) else { break };
            for w in path.stops.windows(2) {
                *penalty.entry(pair(w[0], w[1])).or_insert(1.0) *= AGAIN;
            }
            if found.iter().any(|(f, _)| f.is_close(&path) || f.alike.iter().any(|a| a.is_close(&path))) {
                continue;
            }
            let away = away(&path);
            match found.iter_mut().find(|(f, _)| f.takes(&path, &tags)) {
                Some((into, _)) if !away => into.alike.push(path),
                Some(_) => {}
                None => found.push((path, !away)),
            }
        }
        let mut out: Vec<Path> = found.into_iter().filter(|p| p.1).map(|p| p.0).collect();
        out.iter_mut().for_each(|p| p.alike.sort_by(|a, b| a.cost.total_cmp(&b.cost)));
        out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        out
    }
}

impl Path {
    /// How many of its steps go by meaning.
    pub fn by_meaning(&self) -> usize {
        self.hops.iter().filter(|h| h.kind == Kind::Meaning).count()
    }

    pub fn is_by_meaning(&self) -> bool {
        self.by_meaning() > 0
    }

    fn middle(&self) -> &[Key] {
        &self.stops[1..self.stops.len() - 1]
    }

    /// Whether another has too few stops of its own to be another way.
    fn is_close(&self, other: &Path) -> bool {
        let mine = other.middle();
        if mine.is_empty() {
            return self.middle().is_empty();
        }
        mine.iter().filter(|k| !self.middle().contains(k)).count() < NEW_STOPS.min(mine.len())
    }

    /// Whether another goes the same way though its stops are new: each stands
    /// where this one's does, with the same tags, joined alike to the same two.
    fn takes(&self, other: &Path, tags: &impl Fn(Key) -> Vec<String>) -> bool {
        let mine = other.middle();
        let hop = |p: &Path, i: usize| p.hops.get(i).map(|h| (h.kind, h.reason.clone()));
        let in_place = |i: usize| {
            if i + 1 >= self.stops.len() || self.stops[i - 1] != other.stops[i - 1] || self.stops.get(i + 1) != other.stops.get(i + 1) {
                return false;
            }
            let of = tags(other.stops[i]);
            !of.is_empty() && of == tags(self.stops[i]) && hop(self, i - 1) == hop(other, i - 1) && hop(self, i) == hop(other, i)
        };
        !mine.is_empty() && mine.iter().enumerate().filter(|(n, k)| !self.middle().contains(k) && !in_place(n + 1)).count() < NEW_STOPS.min(mine.len())
    }
}

impl Workspace {
    /// Everything that joins two nodes, as it stands now.
    pub fn trail_graph(&self) -> Graph {
        let mut g = Graph::default();
        let defs = self.definitions();
        let is_trail = |k: Key| self.block(k).kind.as_deref() == Some("trail");
        // A trail kept is an answer kept, no way of its own.
        let kept = |k: Key| is_trail(k) || self.node(k).parent.is_some_and(is_trail) && self.places(k).iter().all(|p| self.node(*p).parent.is_some_and(is_trail));
        let is_line = |k: Key| self.shown(k) != k || (self.block(k).placement.is_some() && self.node(k).children.is_empty());
        let nodes: HashSet<Key> = self.keys().filter(|k| !is_line(*k) && !self.is_own(*k) && !kept(*k)).collect();
        // A row that is only a link stands for what it links to.
        let stands: HashMap<Key, Key> = nodes
            .iter()
            .filter_map(|k| {
                let text = self.block(*k).content.trim();
                let l = inline::link_at(text, 0).filter(|l| l.end == text.len())?;
                let inline::Target::Node(id) = l.target else { return None };
                Some((*k, self.find(&id).filter(|t| nodes.contains(t) && t != k)?))
            })
            .collect();
        // The Library is one node, in a file a month.
        let months: Vec<Key> = self.roots().into_iter().filter(|r| r.0.starts_with("library/")).map(|r| r.1).collect();
        let of = |k: Key| if months.contains(&k) { months[0] } else { stands.get(&k).copied().unwrap_or(k) };

        let mut near: HashMap<Key, HashSet<Key>> = HashMap::new();
        let mut join = |from: Key, to: Key, kind: Kind, there: &str, back: &str| {
            if from == to {
                return;
            }
            for (a, b, reason) in [(from, to, there), (to, from, back)] {
                g.edges.entry(a).or_default().push(Edge { to: b, kind, reason: reason.into(), cost: kind.cost(), score: None });
                near.entry(a).or_default().insert(b);
            }
        };
        let mut all: Vec<Key> = nodes.iter().copied().collect();
        all.sort();
        for k in &all {
            // In the order of their keys, which is what tells two fields with one value apart.
            let mut fields = self.own_fields_in(*k, &defs);
            fields.sort_by_key(|f| crate::fields::slug(&f.name));
            for f in fields {
                let d = defs.iter().find(|d| f.def.as_ref() == Some(&d.id));
                if d.is_some_and(|d| d.values == crate::fields::ValuesMode::Fixed) {
                    continue;
                }
                let back = d.and_then(|d| self.heading_for(*k, d)).unwrap_or_else(|| format!("is the {} of", f.name));
                for v in &f.values {
                    let v = v.trim();
                    if let Some(l) = inline::link_at(v, 0).filter(|l| l.end == v.len())
                        && let inline::Target::Node(id) = l.target
                        && let Some(to) = self.find(&id).filter(|t| nodes.contains(t))
                    {
                        join(of(*k), of(to), Kind::Field, &f.name, &back);
                    }
                }
            }
            if !stands.contains_key(k) {
                let mut seen = HashSet::new();
                for id in inline::node_ids(&self.block(*k).content).filter(|i| seen.insert(i.clone())) {
                    if let Some(to) = self.find(&id).filter(|t| nodes.contains(t)) {
                        join(*k, of(to), Kind::Link, "mentions", "mentioned in");
                    }
                }
            }
        }
        // Every line that places a node: those of a tag's fields and of Favorites too, and a bare link's row.
        let mut placed: HashMap<Key, Vec<Key>> = HashMap::new();
        for line in self.keys().filter(|k| is_line(*k) && !self.in_properties(*k)) {
            if let Some(k) = self.block(line).placement.as_deref().and_then(|id| self.find(id)) {
                placed.entry(k).or_default().push(line);
            }
        }
        let bare = |k: Key| stands.contains_key(&k) && self.node(k).children.is_empty() && self.block(k).note.is_empty();
        for k in all.iter().filter(|k| bare(**k)) {
            placed.entry(of(*k)).or_default().push(*k);
        }
        // The first place is where it was put: before the Library's, and Favorites' last.
        for k in all.iter().filter(|k| !bare(**k)) {
            let mut places: Vec<Key> = std::iter::once(*k).chain(placed.remove(k).unwrap_or_default()).collect();
            places.sort_by_key(|p| match self.path_of(self.root_of(*p)) {
                Some("favorites.org") => 2,
                _ if *p == *k && self.in_library(*k) => 1,
                _ => 0,
            });
            let mut first = true;
            for p in places {
                let Some(parent) = self.node(p).parent.filter(|p| nodes.contains(p)).map(of) else { continue };
                g.parents.entry(of(*k)).or_default().push(parent);
                if first && !stands.contains_key(k) {
                    join(*k, parent, Kind::Parent, "under", "holds");
                } else {
                    join(of(*k), parent, Kind::Clone, "also under", "also holds");
                }
                first = false;
            }
        }

        let is_root = |k: Key, path: &str| self.node(k).parent.is_some_and(|p| self.path_of(p) == Some(path));
        g.closed = all.iter().copied().filter(|k| self.is_file(*k) || dates::read_day(&self.block(*k).content).is_some() || is_root(*k, "tags.org") || self.block(*k).kind.as_deref().is_some_and(|k| matches!(k, "fields" | "template" | "options"))).collect();
        g.ids = all.iter().map(|k| (*k, self.id(*k).unwrap_or("").to_string())).collect();
        g.degree = near.into_iter().map(|(k, s)| (k, s.len())).collect();
        for (k, list) in &mut g.edges {
            list.sort_by(|a, b| a.cost.total_cmp(&b.cost).then_with(|| g.ids[&a.to].cmp(&g.ids[&b.to])).then(a.kind.cmp(&b.kind)));
            crowd(&mut g.crowded, *k, list);
        }
        g
    }

    /// Whether a heading belongs to what Aleph keeps fields in, and is no node.
    fn is_own(&self, key: Key) -> bool {
        self.in_properties(key) && self.id(key).is_none_or(|i| !self.is_value(i)) || self.block(key).kind.as_deref() == Some("properties") && self.id(key).is_none()
    }

    /// A path as it is kept, a row for each stop: the step into it, an arrow and its link.
    pub fn trail_rows(&self, path: &Path) -> Vec<String> {
        let label = |k: Key| {
            let text = &self.block(k).content;
            let name = if dates::read_day(text).is_some() { text.clone() } else { self.title(k) };
            inline::node_link(self.id(k).unwrap_or(""), &name)
        };
        let steps = std::iter::once("from".to_string()).chain(path.hops.iter().map(|h| h.score.map_or_else(|| h.reason.to_string(), |s| format!("{} {s:.2}", h.reason))));
        steps.zip(&path.stops).map(|(s, k)| format!("{s} → {}", label(*k))).collect()
    }
}

/// A trail kept: its question, and its path as its rows have it.
#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    pub from: String,
    pub to: String,
    pub stops: Vec<Key>,
}

impl Workspace {
    /// A node's question and path, when it is a trail that names both its ends.
    pub fn trail(&self, key: Key) -> Option<Trail> {
        if self.block(key).kind.as_deref() != Some("trail") {
            return None;
        }
        let end = |name: &str| self.setting(key, name).and_then(|v| inline::node_ids(&v).next());
        let stops = self.rows(key).filter_map(|k| self.find(&inline::node_ids(&self.block(k).content).next()?)).collect();
        Some(Trail { from: end("FROM")?, to: end("TO")?, stops })
    }

    /// The trail that keeps a path of a question.
    pub fn kept_trail(&self, from: &str, to: &str, stops: &[Key]) -> Option<Key> {
        self.keys().filter(|k| self.block(*k).kind.as_deref() == Some("trail")).find(|k| self.trail(*k).is_some_and(|t| t.from == from && t.to == to && t.stops == stops))
    }

    /// Keeps a path as a node, last on a day: "X → Y", its question in its drawer, a row for each stop.
    pub fn keep_trail(&mut self, path: &Path, date: chrono::NaiveDate) -> Key {
        path.stops.iter().for_each(|k| drop(self.ensure_id(*k)));
        let ends = [path.stops[0], path.stops[path.stops.len() - 1]].map(|k| self.link_to(k));
        let names = ends.clone().map(|l| inline::plain(&l));
        let day = self.ensure_day(date);
        let trail = self.insert(day, usize::MAX, &format!("{} → {}", names[0], names[1]));
        self.set_setting(trail, "KIND", Some("trail"));
        self.set_setting(trail, "FROM", Some(&ends[0]));
        self.set_setting(trail, "TO", Some(&ends[1]));
        for row in self.trail_rows(path) {
            self.insert(trail, usize::MAX, &row);
        }
        trail
    }

    /// Puts another path in a trail's rows. The rows that were go to the Trash.
    pub fn replace_trail(&mut self, trail: Key, path: &Path) {
        path.stops.iter().for_each(|k| drop(self.ensure_id(*k)));
        for k in self.rows(trail).collect::<Vec<_>>() {
            self.delete(k);
        }
        for row in self.trail_rows(path) {
            self.insert(trail, usize::MAX, &row);
        }
    }
}
