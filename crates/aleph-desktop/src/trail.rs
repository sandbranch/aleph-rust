//! "Connect to…": the ways from one node to another, asked of the outline
//! and, when the model is here, of what is near in meaning. The search is
//! `aleph_core::trails`; this keeps the question that stands and its answer.

use crate::app::{Aleph, Page};
use crate::meaning::Job;
use aleph_core::Key;
use aleph_core::trails::{Asked, Graph, NEAR, Path};
use std::collections::{HashMap, HashSet};

/// A question and what has come of it.
#[derive(Default)]
pub struct Question {
    pub from: String,
    pub to: String,
    pub dismissed: Vec<Vec<Key>>,
    /// The paths, once read.
    pub paths: Option<Vec<Path>>,
    /// What there is to say of the answer.
    pub note: Option<String>,
    /// The paths whose like are unfolded, by their stops.
    pub unfolded: HashSet<Vec<Key>>,
    /// Waits for the nearness of the two sides.
    waiting: Option<(Graph, Vec<Key>, Vec<Key>)>,
}

/// The question a page asks: a Connect page's, or that of a trail asked again.
fn question(app: &Aleph, page: &Page) -> Option<(String, String)> {
    match page {
        Page::Connect(from, to) => Some((from.clone(), to.clone())),
        Page::Node(k) if app.trail_again == Some(*k) && app.ws.get(*k).is_some() => app.ws.trail(*k).map(|t| (t.from, t.to)),
        _ => None,
    }
}

impl Aleph {
    /// Asks what the pages on screen ask, once.
    pub(crate) fn tick_trail(&mut self) {
        let asked = question(self, &self.page).or_else(|| question(self, &self.other.as_ref()?.page));
        let Some((from, to)) = asked else {
            self.trail = None;
            return;
        };
        if self.trail.as_ref().is_none_or(|q| (&q.from, &q.to) != (&from, &to)) {
            self.trail = Some(Question { from, to, ..Default::default() });
        }
        if self.trail.as_ref().is_some_and(|q| q.paths.is_none() && q.waiting.is_none()) {
            self.ask_trail();
        }
    }

    fn ask_trail(&mut self) {
        let Some(q) = &mut self.trail else { return };
        let (Some(from), Some(to)) = (self.ws.find(&q.from), self.ws.find(&q.to)) else {
            (q.paths, q.note) = (Some(vec![]), Some("One of the two nodes is gone.".into()));
            return;
        };
        if from == to {
            (q.paths, q.note) = (Some(vec![]), Some("They are the same node.".into()));
            return;
        }
        let graph = self.ws.trail_graph();
        let index = self.index.as_ref().filter(|i| i.is_there());
        let Some(index) = index else { return self.answer_trail(graph) };
        let side = |k: Key| graph.nearest(k, NEAR.side, |n| n == from || n == to || self.ws.is_suggestible(n));
        let (left, right) = (side(from), side(to));
        let ids = |keys: Vec<Key>| keys.into_iter().filter_map(|k| self.ws.id(k).map(str::to_string)).collect::<Vec<_>>();
        let sides = [&left, &right].map(|s| s.iter().map(|k| (self.ws.id(*k).unwrap_or("").to_string(), self.ws.levels(*k).into_iter().map(ids).collect())).collect());
        let [l, r] = sides;
        index.send(Job::Between([q.from.clone(), q.to.clone()], l, r));
        q.waiting = Some((graph, left, right));
    }

    /// How near the two sides are has come; `scores` is empty when it can't be told.
    pub(crate) fn trail_scores(&mut self, ends: &[String; 2], scores: &[f32]) {
        let Some(q) = self.trail.as_mut().filter(|q| [&q.from, &q.to] == [&ends[0], &ends[1]]) else { return };
        let Some((mut graph, left, right)) = q.waiting.take() else { return };
        if scores.len() == left.len() * right.len() {
            let place = |side: &[Key]| side.iter().enumerate().map(|(i, k)| (*k, i)).collect::<HashMap<Key, usize>>();
            let (l, r) = (place(&left), place(&right));
            // A node may stand on both sides: the pair is asked either way round.
            let score = |a: Key, b: Key| match (l.get(&a), r.get(&b)) {
                (Some(a), Some(b)) => scores[a * right.len() + b],
                _ => scores[l[&b] * right.len() + r[&a]],
            };
            graph.join_near(&left, &right, |a, b| f64::from(score(a, b)), &NEAR);
        }
        self.answer_trail(graph);
    }

    fn answer_trail(&mut self, graph: Graph) {
        // The steps from page to page since the app was opened make a way a little nearer.
        let pages: Vec<Key> = self.back.iter().chain([&self.page]).filter_map(|p| if let Page::Node(k) = p { Some(*k) } else { None }).collect();
        let walked = pages.windows(2).filter(|w| w[0] != w[1]).map(|w| (w[0].min(w[1]), w[0].max(w[1]))).collect();
        let Some(q) = &mut self.trail else { return };
        let (Some(from), Some(to)) = (self.ws.find(&q.from), self.ws.find(&q.to)) else { return };
        let asked = Asked { walked, dismissed: q.dismissed.clone() };
        let tags = |k: Key| {
            let mut t = self.ws.block(k).tags.clone();
            t.sort();
            t
        };
        let mut paths = graph.find(from, to, &asked, tags);
        let hops = aleph_core::trails::MOST_HOPS;
        q.note = None;
        if paths.is_empty() {
            let other = !q.dismissed.is_empty() && graph.joins(from, to, true);
            q.note = Some(if other { format!("No other path joins them within {hops} steps.") } else { format!("Nothing joins them within {hops} steps.") });
        } else if paths.iter().all(Path::is_by_meaning) && !graph.joins(from, to, false) {
            paths.truncate(1);
            q.note = Some("Nothing you wrote joins them. The closest by meaning:".into());
        } else if self.reading > 0 {
            q.note = Some("Nodes are still being read for meaning: some ways may be missing.".into());
        }
        q.paths = Some(paths);
    }

    /// A path of the answer by its stops, those folded under another too.
    fn trail_path(&self, stops: &[Key]) -> Option<Path> {
        self.trail.as_ref()?.paths.iter().flatten().flat_map(|p| std::iter::once(p).chain(&p.alike)).find(|p| p.stops == stops).cloned()
    }

    /// Keeps a path: on today's page, or in place of the rows of the trail asked again.
    pub(crate) fn keep_path(&mut self, stops: &[Key], into: Option<Key>) {
        let Some(path) = self.trail_path(stops) else { return };
        if path.stops.iter().any(|k| self.ws.get(*k).is_none() || self.ws.is_trashed(*k)) {
            return self.say("This path wasn't kept: one of its nodes was deleted.");
        }
        match into {
            Some(trail) => self.ws.replace_trail(trail, &path),
            None => {
                self.ws.keep_trail(&path, aleph_core::dates::today());
                self.say("Kept as a trail on today's page.");
            }
        }
        self.done(None);
        self.refresh();
    }

    pub(crate) fn dismiss_path(&mut self, stops: Vec<Key>) {
        if let Some(q) = &mut self.trail {
            q.dismissed.push(stops);
            (q.paths, q.waiting) = (None, None);
        }
    }

    /// The nodes a question from one finds a path to, kept while they are picked from.
    pub(crate) fn reach(&self, from: Key) -> std::rc::Rc<HashSet<Key>> {
        let mut kept = self.reached.borrow_mut();
        match &*kept {
            Some((k, all)) if *k == from => all.clone(),
            _ => kept.insert((from, std::rc::Rc::new(self.ws.trail_graph().reachable(from)))).1.clone(),
        }
    }
}
