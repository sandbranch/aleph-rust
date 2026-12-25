//! The model's tokenizer: byte-level BPE, its merges looked up in the mapped
//! file by halving instead of held as strings.

use fancy_regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::ops::Range;

/// Bytes a number takes in the file.
const WIDE: usize = 5;

pub struct Words {
    split: Regex,
    bytes: Vec<Option<u32>>,
    whole: HashMap<Vec<u8>, u32>,
    /// What a text starts and ends with.
    ends: (u32, u32),
    /// Marks that are one word wherever they stand, as `<|endoftext|>`.
    special: Vec<(String, u32)>,
    pairs: Range<usize>,
    merged: Range<usize>,
}

fn number(data: &[u8], i: usize) -> u64 {
    let mut b = [0; 8];
    b[..WIDE].copy_from_slice(&data[i * WIDE..][..WIDE]);
    u64::from_le_bytes(b)
}

impl Words {
    pub fn new(t: &Value, pairs: Range<usize>, merged: Range<usize>) -> Option<Self> {
        let id = |v: &Value| v.as_u64().map(|v| v as u32);
        let hex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect::<Option<Vec<u8>>>();
        Some(Self {
            split: Regex::new(t["split"].as_str()?).ok()?,
            bytes: t["bytes"].as_array()?.iter().map(id).collect(),
            whole: t["whole"].as_array()?.iter().map(|w| Some((hex(w[0].as_str()?)?, id(&w[1])?))).collect::<Option<_>>()?,
            ends: (id(&t["ends"][0])?, id(&t["ends"][1])?),
            special: t["special"].as_array()?.iter().map(|w| Some((w[0].as_str()?.to_string(), id(&w[1])?))).collect::<Option<_>>()?,
            pairs,
            merged,
        })
    }

    /// The word two make, and how early that pair is merged.
    fn merge(&self, map: &[u8], a: u32, b: u32) -> Option<(u64, u32)> {
        let key = u64::from(a) << 18 | u64::from(b);
        let pairs = &map[self.pairs.clone()];
        let (mut low, mut high) = (0, pairs.len() / WIDE);
        while low < high {
            let middle = (low + high) / 2;
            match number(pairs, middle).cmp(&key) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => {
                    let v = number(&map[self.merged.clone()], middle);
                    return Some((v >> 18, (v & 0x3ffff) as u32));
                }
            }
        }
        None
    }

    fn piece(&self, map: &[u8], piece: &[u8], out: &mut Vec<u32>) {
        if let Some(w) = self.whole.get(piece) {
            return out.push(*w);
        }
        let mut now: Vec<u32> = piece.iter().filter_map(|b| self.bytes[usize::from(*b)]).collect();
        let mut next: Vec<Option<(u64, u32)>> = now.windows(2).map(|w| self.merge(map, w[0], w[1])).collect();
        while let Some((i, (_, word))) = next.iter().enumerate().filter_map(|(i, m)| Some((i, (*m)?))).min_by_key(|(i, m)| (m.0, *i)) {
            now[i] = word;
            now.remove(i + 1);
            next.remove(i);
            if i > 0 {
                next[i - 1] = self.merge(map, now[i - 1], word);
            }
            if i < next.len() {
                next[i] = self.merge(map, word, now[i + 1]);
            }
        }
        out.extend(now);
    }

    pub fn read(&self, map: &[u8], text: &str) -> Vec<u32> {
        let mut out = vec![self.ends.0];
        let mut rest = text;
        while !rest.is_empty() {
            // The first mark in what is left, the longest of those that start there.
            let mark = self.special.iter().filter_map(|(s, id)| Some((rest.find(s.as_str())?, s, *id))).min_by_key(|(at, s, _)| (*at, usize::MAX - s.len()));
            let plain = &rest[..mark.map_or(rest.len(), |m| m.0)];
            let mut at = 0;
            for m in self.split.find_iter(plain).flatten() {
                // What no rule takes stands between two that do.
                if m.start() > at {
                    self.piece(map, &plain.as_bytes()[at..m.start()], &mut out);
                }
                self.piece(map, m.as_str().as_bytes(), &mut out);
                at = m.end();
            }
            if at < plain.len() {
                self.piece(map, &plain.as_bytes()[at..], &mut out);
            }
            let Some((start, s, id)) = mark else { break };
            out.push(id);
            rest = &rest[start + s.len()..];
        }
        out.push(self.ends.1);
        out
    }
}
