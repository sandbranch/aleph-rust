//! The embedding model: a text in, a vector of 384 numbers out, two texts
//! about the same thing close together in whatever languages they are.
//!
//! The model is one file (`tools/slim_model.py` packs it) mapped into memory:
//! its table of words, more than half of it, and its tokenizer are read where
//! they lie, so only the pages a text needs are ever loaded.

mod words;

use half::f16;
use memmap2::Mmap;
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::{AutoDevicePolicy, GraphOptimizationLevel};
use ort::value::Tensor;
use serde_json::Value;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Mutex;
use words::Words;

/// The longest text read, in words of the model; Aleph's own limit.
const LONGEST: usize = 2048;
/// How much is run at once: texts times the longest one's words.
const BATCH: usize = 512;

/// Some words of the table, all cut in pieces of one size.
struct Tier {
    from: usize,
    words: usize,
    /// How many numbers a piece has.
    piece: usize,
    /// Where its codes start in the file, and the 256 stand-ins of each piece.
    codes: usize,
    books: usize,
}

pub struct Model {
    map: Mmap,
    words: Words,
    tiers: Vec<Tier>,
    scales: Range<usize>,
    width: usize,
    session: Session,
}

fn bad(what: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

impl Model {
    /// Opens a packed model. `threads` is how many a run may take.
    pub fn open(path: &Path, threads: usize) -> io::Result<Self> {
        let file = std::fs::File::open(path)?;
        // SAFETY: the file is the program's own, written once and never changed in place.
        let map = unsafe { Mmap::map(&file)? };
        let short = || bad("the model file is cut short");
        if map.get(..8) != Some(b"ALEPHEMB") {
            return Err(bad("this isn't a packed model"));
        }
        let n = u32::from_le_bytes(map.get(8..12).ok_or_else(short)?.try_into().map_err(bad)?) as usize;
        let head: Value = serde_json::from_slice(map.get(12..12 + n).ok_or_else(short)?).map_err(bad)?;
        let part = |name: &str| {
            let at = |i: usize| head["parts"][name][i].as_u64().map(|v| v as usize);
            let r = at(0)?..at(0)?.checked_add(at(1)?)?;
            (r.end <= map.len()).then_some(r)
        };
        let part = |name: &str| part(name).ok_or_else(short);
        let words = Words::new(&head["tokenizer"], part("words")?, part("starts")?, part("ids")?).ok_or_else(|| bad("the model's words can't be read"))?;
        let session = session(&map[part("graph")?], threads).map_err(|e| bad(format!("the model can't be started: {e}")))?;
        // The runtime has its own copy of the graph now; the file's pages can go.
        #[cfg(unix)]
        {
            let r = part("graph")?;
            // SAFETY: a read-only map of a file: a page dropped is read again when asked for.
            let _ = unsafe { map.unchecked_advise_range(memmap2::UncheckedAdvice::DontNeed, r.start.next_multiple_of(4096), r.len().saturating_sub(8192)) };
        }
        let size = |v: &Value| v.as_u64().filter(|v| *v > 0).map(|v| v as usize).ok_or_else(short);
        let width = size(&head["width"])?;
        let (table, books, scales) = (part("table")?, part("books")?, part("scales")?);
        let (mut tiers, mut from, mut codes, mut book) = (vec![], 0, table.start, books.start);
        for t in head["tiers"].as_array().ok_or_else(short)? {
            let (words, piece) = (size(&t[0])?, size(&t[1])?);
            tiers.push(Tier { from, words, piece, codes, books: book });
            from += words;
            codes += words * (width / piece);
            book += width * 256 * 2;
        }
        if codes > table.end || book > books.end || from * 2 > scales.len() {
            return Err(short());
        }
        Ok(Self { words, tiers, scales, width, session, map })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    /// The model's words in a text, its start and end with them.
    pub fn words(&self, text: &str) -> Vec<u32> {
        self.words.read(&self.map, text)
    }

    /// One word's row of the table: its pieces looked up in their books, at the word's own scale.
    fn row(&self, word: u32, out: &mut Vec<f32>) {
        let word = word as usize;
        let half = |at: usize| f16::from_le_bytes([self.map[at], self.map[at + 1]]).to_f32();
        let scale = half(self.scales.start + word * 2);
        let Some(t) = self.tiers.iter().find(|t| word < t.from + t.words) else { return out.resize(out.len() + self.width, 0.0) };
        let pieces = self.width / t.piece;
        let codes = &self.map[t.codes + (word - t.from) * pieces..][..pieces];
        for (j, code) in codes.iter().enumerate() {
            let at = t.books + (j * 256 + usize::from(*code)) * t.piece * 2;
            out.extend((0..t.piece).map(|i| half(at + i * 2) * scale));
        }
    }

    /// The vector of each text, of length one.
    pub fn embed(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, String> {
        let read: Vec<Vec<u32>> = texts
            .iter()
            .map(|t| {
                let mut w = self.words(t);
                if w.len() > LONGEST {
                    // Cut to length, the text's end mark kept.
                    let end = w[w.len() - 1];
                    w.truncate(LONGEST - 1);
                    w.push(end);
                }
                w
            })
            .collect();
        // Those of a length together, so little is run for nothing.
        let mut order: Vec<usize> = (0..texts.len()).collect();
        order.sort_by_key(|i| read[*i].len());
        let mut out = vec![vec![]; texts.len()];
        let mut rest = order.as_slice();
        while !rest.is_empty() {
            let mut n = 1;
            while n < rest.len() && read[rest[n]].len() * (n + 1) <= BATCH {
                n += 1;
            }
            let (now, later) = rest.split_at(n);
            let vectors = self.run(&now.iter().map(|i| read[*i].as_slice()).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
            for (i, v) in now.iter().zip(vectors) {
                out[*i] = v;
            }
            rest = later;
        }
        Ok(out)
    }

    fn run(&mut self, batch: &[&[u32]]) -> ort::Result<Vec<Vec<f32>>> {
        let long = batch.iter().map(|b| b.len()).max().unwrap_or(0);
        let (mut ids, mut mask, mut vectors) = (vec![], vec![], Vec::with_capacity(batch.len() * long * self.width));
        for words in batch {
            for i in 0..long {
                let word = words.get(i).copied();
                ids.push(i64::from(word.unwrap_or(0)));
                mask.push(i64::from(word.is_some()));
                self.row(word.unwrap_or(0), &mut vectors);
            }
        }
        let shape = [batch.len(), long];
        let out = self.session.run(ort::inputs![
            "input_ids" => Tensor::from_array((shape, ids))?,
            "attention_mask" => Tensor::from_array((shape, mask))?,
            "vectors" => Tensor::from_array(([batch.len(), long, self.width], vectors))?,
        ])?;
        let (_, data) = out["last_hidden_state"].try_extract_tensor::<f32>()?;
        // A text's vector is the mean of its words'.
        Ok(batch
            .iter()
            .enumerate()
            .map(|(b, words)| {
                let mut v = vec![0f32; self.width];
                for word in data[b * long * self.width..].chunks_exact(self.width).take(words.len()) {
                    v.iter_mut().zip(word).for_each(|(v, x)| *v += x);
                }
                let length = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(f32::MIN_POSITIVE);
                v.iter_mut().for_each(|x| *x /= length);
                v
            })
            .collect())
    }
}

fn session(graph: &[u8], threads: usize) -> ort::Result<Session> {
    // A program may have one, which every model in it shares.
    static ENV: Mutex<Option<Environment>> = Mutex::new(None);
    let env = {
        let mut kept = ENV.lock().unwrap_or_else(|e| e.into_inner());
        match &*kept {
            Some(e) => e.clone(),
            None => kept.insert(ort::init().with_name("aleph").with_telemetry(false).build()?).clone(),
        }
    };
    Session::builder(&env)?
        // Left to itself it takes CoreML on a Mac, which fails on this model.
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        // What the memory of one run is kept for the next one is given back instead.
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])?
        .with_memory_pattern(false)?
        .with_optimization_level(GraphOptimizationLevel::All)?
        .with_intra_threads(threads)?
        .with_intra_op_spinning(false)?
        .commit_from_memory(graph)
}
