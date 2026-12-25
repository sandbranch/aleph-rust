//! One line being edited.
//!
//! The text is a list of atoms, and a link is one of them. The caret stands
//! between atoms, so it can't enter a link, land half way into one, or be
//! drawn on the wrong side of one: there is no such position to be in.

use crate::inline::{Target, link_at};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Atom {
    Char(char),
    Pill { raw: String, label: String, target: Target },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    atoms: Vec<Atom>,
    /// The caret, as a count of atoms before it.
    pub caret: usize,
    /// The selection's other end; the caret's own place when nothing is selected.
    pub anchor: usize,
}

impl Line {
    pub fn new(raw: &str) -> Self {
        Self { atoms: atoms_of(raw), caret: 0, anchor: 0 }
    }

    pub fn atoms(&self) -> &[Atom] {
        &self.atoms
    }

    pub fn len(&self) -> usize {
        self.atoms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    pub fn raw(&self) -> String {
        raw_of(&self.atoms)
    }

    pub fn place(&mut self, at: usize, extend: bool) {
        self.caret = at.min(self.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.len();
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected_raw(&self) -> String {
        raw_of(&self.atoms[self.selection()])
    }

    /// The line cut at the caret, a selection dropped first.
    pub fn split(mut self) -> (String, String) {
        self.delete_selection();
        (raw_of(&self.atoms[..self.caret]), raw_of(&self.atoms[self.caret..]))
    }

    /// The places the caret can stop at: between a user's characters, so an
    /// emoji or a letter with its accent is one step, and around a link.
    fn stops(&self) -> Vec<usize> {
        let mut stops = vec![0];
        let mut run = String::new();
        let mut at = 0;
        let flush = |run: &mut String, at: &mut usize, stops: &mut Vec<usize>| {
            for g in run.graphemes(true) {
                *at += g.chars().count();
                stops.push(*at);
            }
            run.clear();
        };
        for atom in &self.atoms {
            match atom {
                Atom::Char(c) => run.push(*c),
                Atom::Pill { .. } => {
                    flush(&mut run, &mut at, &mut stops);
                    at += 1;
                    stops.push(at);
                }
            }
        }
        flush(&mut run, &mut at, &mut stops);
        stops
    }

    fn step(&self, from: usize, forward: bool, by_word: bool) -> usize {
        if by_word {
            let word = |i: usize| match &self.atoms[i] {
                Atom::Char(c) => c.is_alphanumeric() || *c == '_',
                Atom::Pill { .. } => false,
            };
            let pill = |i: usize| matches!(self.atoms[i], Atom::Pill { .. });
            let mut i = from;
            if forward {
                while i < self.len() && !word(i) && !pill(i) {
                    i += 1;
                }
                if i < self.len() && pill(i) {
                    return i + 1;
                }
                while i < self.len() && word(i) {
                    i += 1;
                }
            } else {
                while i > 0 && !word(i - 1) && !pill(i - 1) {
                    i -= 1;
                }
                if i > 0 && pill(i - 1) {
                    return i - 1;
                }
                while i > 0 && word(i - 1) {
                    i -= 1;
                }
            }
            return i;
        }
        let stops = self.stops();
        if forward {
            stops.into_iter().find(|s| *s > from).unwrap_or(self.len())
        } else {
            stops.into_iter().rev().find(|s| *s < from).unwrap_or(0)
        }
    }

    pub fn move_by(&mut self, forward: bool, by_word: bool, extend: bool) {
        if !extend && self.caret != self.anchor && !by_word {
            let s = self.selection();
            return self.place(if forward { s.end } else { s.start }, false);
        }
        self.place(self.step(self.caret, forward, by_word), extend);
    }

    pub fn delete_selection(&mut self) -> bool {
        let s = self.selection();
        self.atoms.drain(s.clone());
        self.place(s.start, false);
        !s.is_empty()
    }

    /// Backspace or Delete: a selection, or one step. A link goes whole.
    pub fn delete(&mut self, forward: bool, by_word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        self.anchor = self.step(self.caret, forward, by_word);
        self.delete_selection()
    }

    /// Types or pastes `raw`, any link in it a link at once.
    pub fn insert(&mut self, raw: &str) {
        self.delete_selection();
        let new = atoms_of(raw);
        let n = new.len();
        self.atoms.splice(self.caret..self.caret, new);
        self.place(self.caret + n, false);
    }

    /// Wraps the selection in a marker, or takes the marker off.
    pub fn toggle_mark(&mut self, mark: &str) {
        let s = self.selection();
        if s.is_empty() {
            return;
        }
        let m: Vec<Atom> = mark.chars().map(Atom::Char).collect();
        let n = m.len();
        let around = s.start >= n
            && s.end + n <= self.len()
            && self.atoms[s.start - n..s.start] == m[..]
            && self.atoms[s.end..s.end + n] == m[..];
        let start = if around {
            self.atoms.drain(s.end..s.end + n);
            self.atoms.drain(s.start - n..s.start);
            s.start - n
        } else {
            self.atoms.splice(s.end..s.end, m.clone());
            self.atoms.splice(s.start..s.start, m);
            s.start + n
        };
        self.anchor = start;
        self.caret = start + s.len();
    }

    /// What is typed after the last `trigger` before the caret, when a word
    /// starts with it: where the trigger stands, and the text after it.
    pub fn trigger(&self, trigger: char) -> Option<(usize, String)> {
        let mut typed = String::new();
        for i in (0..self.caret).rev() {
            let Atom::Char(c) = self.atoms[i] else { return None };
            if c == trigger {
                let starts = i == 0 || !matches!(self.atoms[i - 1], Atom::Char(p) if p.is_alphanumeric());
                return (starts && !typed.starts_with(char::is_whitespace) && typed.chars().count() < 60)
                    .then(|| (i, typed.chars().rev().collect::<String>()))
                    .filter(|(_, t)| !t.starts_with(char::is_whitespace));
            }
            typed.push(c);
        }
        None
    }

    /// The word being typed at the caret, for a formula's functions.
    pub fn word(&self) -> Option<(usize, String)> {
        let word = |a: &Atom| matches!(a, Atom::Char(c) if c.is_alphabetic());
        let from = (0..self.caret).rev().take_while(|i| word(&self.atoms[*i])).last()?;
        let after = self.atoms.get(self.caret).is_some_and(|a| word(a) || *a == Atom::Char('('));
        let said = self.atoms[from..self.caret].iter().filter_map(|a| if let Atom::Char(c) = a { Some(*c) } else { None }).collect();
        (!after).then_some((from, said))
    }

    /// Replaces from atom `from` to the caret.
    pub fn replace_back_to(&mut self, from: usize, raw: &str) {
        self.anchor = from;
        self.insert(raw);
    }
}

fn atoms_of(raw: &str) -> Vec<Atom> {
    let mut out = vec![];
    let mut i = 0;
    while i < raw.len() {
        if let Some(l) = link_at(raw, i) {
            out.push(Atom::Pill { raw: raw[i..l.end].to_string(), label: l.label, target: l.target });
            i = l.end;
            continue;
        }
        let c = raw[i..].chars().next().unwrap_or(' ');
        out.push(Atom::Char(c));
        i += c.len_utf8();
    }
    out
}

fn raw_of(atoms: &[Atom]) -> String {
    let mut out = String::new();
    for a in atoms {
        match a {
            Atom::Char(c) => out.push(*c),
            Atom::Pill { raw, .. } => out.push_str(raw),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "Met [[id:a][Ana]] today";

    #[test]
    fn the_caret_steps_over_a_link() {
        let mut l = Line::new(RAW);
        l.place(4, false);
        l.move_by(true, false, false);
        assert_eq!(l.caret, 5);
        l.move_by(false, false, false);
        assert_eq!(l.caret, 4);
        l.insert("with ");
        assert_eq!(l.raw(), "Met with [[id:a][Ana]] today");
    }

    #[test]
    fn typing_at_either_side_of_a_link_stays_outside_it() {
        let mut l = Line::new("[[id:a][Ana]]");
        l.insert("x");
        l.place(l.len(), false);
        l.insert("y");
        assert_eq!(l.raw(), "x[[id:a][Ana]]y");
    }

    #[test]
    fn a_link_is_deleted_whole() {
        let mut l = Line::new(RAW);
        l.place(5, false);
        l.delete(false, false);
        assert_eq!(l.raw(), "Met  today");
    }

    #[test]
    fn one_step_is_one_character_to_a_person() {
        let mut l = Line::new("a👩‍👩‍👧e\u{301}b");
        l.move_by(true, false, false);
        l.move_by(true, false, false);
        l.move_by(true, false, false);
        l.insert("|");
        assert_eq!(l.raw(), "a👩‍👩‍👧e\u{301}|b");
        l.delete(false, false);
        l.delete(false, false);
        assert_eq!(l.raw(), "a👩‍👩‍👧b");
    }

    #[test]
    fn triggers_need_a_word_start() {
        let at = |s: &str| {
            let mut l = Line::new(s);
            l.place(l.len(), false);
            l.trigger('@')
        };
        assert_eq!(at("call @an"), Some((5, "an".into())));
        assert_eq!(at("call @Ana Li"), Some((5, "Ana Li".into())));
        assert_eq!(at("me@home"), None);
        assert_eq!(at("at @ noon"), None);
    }

    #[test]
    fn marks_toggle() {
        let mut l = Line::new("so good");
        l.place(3, false);
        l.place(7, true);
        l.toggle_mark("*");
        assert_eq!(l.raw(), "so *good*");
        l.toggle_mark("*");
        assert_eq!((l.raw().as_str(), l.selected_raw().as_str()), ("so good", "good"));
    }
}
