//! The model's tokenizer: pieces of words, joined from letters as long as two
//! neighbors make a word there is. The words are looked up in the mapped file
//! by halving instead of held as strings.

use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

/// Bytes a number takes in the file.
const WIDE: usize = 3;
/// What a space is written as, and what every word starts with.
const SPACE: char = '▁';

pub struct Words {
    /// The words one after the other, in the order of their bytes.
    text: Range<usize>,
    /// Where each starts there, and the end of the last.
    starts: Range<usize>,
    ids: Range<usize>,
    /// The word of each byte, for a letter that is no word.
    bytes: Vec<u32>,
    /// What a text starts and ends with.
    ends: (u32, u32),
    /// Marks that are one word wherever they stand, as `<eos>` or a run of new
    /// lines, the longest first; and whether a mark takes the spaces before it.
    marks: Vec<(String, u32, bool)>,
}

impl Words {
    pub fn new(t: &Value, text: Range<usize>, starts: Range<usize>, ids: Range<usize>) -> Option<Self> {
        let id = |v: &Value| v.as_u64().and_then(|v| u32::try_from(v).ok());
        let mut marks = t["marks"].as_array()?.iter().map(|m| Some((m[0].as_str()?.to_string(), id(&m[1])?, m[2].as_bool()?))).collect::<Option<Vec<_>>>()?;
        marks.sort_by_key(|m| Reverse(m.0.len()));
        let bytes: Vec<u32> = t["bytes"].as_array()?.iter().map(id).collect::<Option<_>>()?;
        let whole = starts.len() == ids.len() + WIDE && ids.len().is_multiple_of(WIDE) && bytes.len() == 256 && marks.iter().all(|m| !m.0.is_empty());
        whole.then_some(Self { text, starts, ids, bytes, ends: (id(&t["ends"][0])?, id(&t["ends"][1])?), marks })
    }

    /// The id of a word, if it is one.
    fn find(&self, map: &[u8], word: &[u8]) -> Option<u32> {
        let number = |part: &Range<usize>, i: usize| {
            let b = &map[part.start + i * WIDE..][..WIDE];
            u32::from_le_bytes([b[0], b[1], b[2], 0])
        };
        let text = &map[self.text.clone()];
        let (mut low, mut high) = (0, self.ids.len() / WIDE);
        while low < high {
            let middle = (low + high) / 2;
            let here = text.get(number(&self.starts, middle) as usize..number(&self.starts, middle + 1) as usize)?;
            match here.cmp(word) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => return Some(number(&self.ids, middle)),
            }
        }
        None
    }

    /// A word cut in the pieces the model knows. Of all neighbors that make a
    /// word together, those that make the one with the lowest id join first,
    /// the leftmost of them before the others.
    fn piece(&self, map: &[u8], piece: &str, out: &mut Vec<u32>) {
        // Each letter by where it starts: its end, and where the one before it starts.
        let n = piece.len();
        let (mut end, mut before) = (vec![0; n + 1], vec![n; n + 1]);
        let mut last = n;
        for (at, c) in piece.char_indices() {
            end[at] = at + c.len_utf8();
            before[at] = last;
            last = at;
        }
        before[n] = last;
        let mut next = BinaryHeap::new();
        // The word two neighbors make, with where they start, meet and end.
        let pair = |end: &[usize], a: usize| {
            let b = end[a];
            (b < n).then(|| self.find(map, &piece.as_bytes()[a..end[b]]).map(|id| Reverse((id, a, b, end[b])))).flatten()
        };
        next.extend(piece.char_indices().filter_map(|(at, _)| pair(&end, at)));
        while let Some(Reverse((_, a, b, c))) = next.pop() {
            // Either may have joined another since.
            if end[a] != b || end[b] != c {
                continue;
            }
            end[a] = c;
            end[b] = 0;
            before[c] = a;
            next.extend(pair(&end, a));
            if before[a] < n {
                next.extend(pair(&end, before[a]));
            }
        }
        let mut at = 0;
        while at < n {
            let word = &piece.as_bytes()[at..end[at]];
            match self.find(map, word) {
                Some(id) => out.push(id),
                None => out.extend(word.iter().map(|b| self.bytes[usize::from(*b)])),
            }
            at = end[at];
        }
    }

    /// Text between marks: each word with the space before it.
    fn plain(&self, map: &[u8], text: &str, out: &mut Vec<u32>) {
        if text.is_empty() {
            return;
        }
        let mut text = text.replace(' ', "▁");
        if !text.starts_with(SPACE) {
            text.insert(0, SPACE);
        }
        let mut from = 0;
        for (at, _) in text.match_indices(SPACE).skip(1).chain([(text.len(), "")]) {
            self.piece(map, &text[from..at], out);
            from = at;
        }
    }

    pub fn read(&self, map: &[u8], text: &str) -> Vec<u32> {
        let mut first = [false; 256];
        self.marks.iter().for_each(|m| first[usize::from(m.0.as_bytes()[0])] = true);
        let mut out = vec![self.ends.0];
        let (mut from, mut at) = (0, 0);
        while at < text.len() {
            let mark = if first[usize::from(text.as_bytes()[at])] { self.marks.iter().find(|m| text.as_bytes()[at..].starts_with(m.0.as_bytes())) } else { None };
            let Some((mark, id, strips)) = mark else {
                at += 1;
                continue;
            };
            let before = &text[from..at];
            self.plain(map, if *strips { before.trim_end() } else { before }, &mut out);
            out.push(*id);
            at += mark.len();
            from = at;
        }
        self.plain(map, &text[from..], &mut out);
        out.push(self.ends.1);
        out
    }
}
