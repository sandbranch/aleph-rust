//! The index by meaning: a thread that holds the model, reads each node that
//! changed, and says what is nearest to a text or to a page. The model is
//! opened when there is something to read and closed when a minute passes with
//! nothing, so it costs no memory at rest.

use aleph_core::tools::Nearest;
use aleph_core::{Key, Workspace};
use aleph_meaning::Model;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The model's file, in the program's data folder unless another is named.
pub fn model_in(data: &Path) -> PathBuf {
    std::env::var_os("ALEPH_MODEL").map_or_else(|| data.join(NAME), PathBuf::from)
}

/// Where a workspace's vectors are kept.
pub fn vectors_of(data: &Path, dir: &Path) -> PathBuf {
    let mut h = DefaultHasher::new();
    dir.hash(&mut h);
    // What another model said is no use to this one.
    let _ = std::fs::remove_file(data.join(format!("meaning/{:016x}", h.finish())));
    NAME.hash(&mut h);
    data.join(format!("meaning/{:016x}", h.finish()))
}

pub fn hash_of(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Search by meaning for an app, with the window open or not: over the vectors
/// the window keeps, and what they lack read now.
pub struct Aside {
    pub model: PathBuf,
    pub kept: PathBuf,
}

/// How long an app waits for nodes to be read before it is told how far it is.
const PATIENCE: Duration = Duration::from_secs(20);

impl Nearest for Aside {
    fn nearest(&mut self, ws: &Workspace, text: &str) -> Result<Vec<(Key, f32)>, String> {
        if !self.model.exists() {
            return Err(format!("Search by meaning isn't ready: it needs a model of {} MB, which the person gets in Aleph, from a search node with a rule by meaning. Until then, search the words with search.", SIZE / 1_000_000));
        }
        let start = Instant::now();
        let mut held = read_kept(&self.kept).unwrap_or_default();
        let defs = ws.definitions();
        let all: Vec<(String, u64, String)> = ws.keys().filter_map(|k| Some((ws.id(k)?.to_string(), ws.meaning_text(k, &defs)?))).map(|(id, t)| (id, hash_of(&t), t)).collect();
        let ids: std::collections::HashSet<&str> = all.iter().map(|t| t.0.as_str()).collect();
        held.retain(|id, _| ids.contains(id.as_str()));
        let mut left: Vec<&(String, u64, String)> = all.iter().filter(|t| held.get(&t.0).is_none_or(|s| s.hash != t.1)).collect();
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 4).clamp(1, 4));
        let mut model = Model::open(&self.model, threads).map_err(|e| format!("The model for meaning couldn't be opened: {e}."))?;
        let changed = !left.is_empty();
        while !left.is_empty() && start.elapsed() < PATIENCE {
            let now = left.split_off(left.len().saturating_sub(16));
            for (t, v) in now.iter().zip(model.embed(&now.iter().map(|t| t.2.as_str()).collect::<Vec<_>>())?) {
                held.insert(t.0.clone(), Small::new(t.1, &v));
            }
        }
        if changed {
            // Lost, it is only made again.
            let _ = keep(&self.kept, &held);
        }
        if !left.is_empty() {
            return Err(format!("Aleph is still reading the workspace for meaning: {} of {} nodes so far. Ask again to go on, or search the words with search.", all.len() - left.len(), all.len()));
        }
        let v = model.embed(&[text])?.remove(0);
        Ok(nearest(&held, &v, None).into_iter().filter_map(|(id, s)| Some((ws.find(&id)?, s))).collect())
    }
}

/// Where the packed model is had from, and what it has to be.
const FROM: &str = "https://github.com/sandbranch/aleph-rust/releases/download/model-3/bekko-a25m-w4.emb";
pub const SIZE: u64 = 40_867_608;
/// Its name in the data folder, and those of the ones fetched before it.
pub const NAME: &str = "bekko-a25m-w4.emb";
const BEFORE: [&str; 2] = ["granite-97m-w8e4.emb", "granite-97m-w4c.emb"];
const HASH: &str = "b3099c32e40ecc494dc3361bb523ea92d83f9b0b85fa2cd53d26b6a0e8ffb045";

pub enum Job {
    /// A node's text, new or changed.
    Text { id: String, hash: u64, text: String },
    /// Every node there is: the others are forgotten.
    Only(Vec<String>),
    /// What is nearest to a text.
    Ask(String),
    /// What is nearest to a page: its id, and those under it a level a list.
    Near(String, Vec<Vec<String>>),
    /// How near each node of one side is to each of the other: their ids, with those under them a level a list.
    Between([String; 2], Vec<Side>, Vec<Side>),
    /// Fetch the model first.
    Fetch,
}

/// A node and what is under it, by id.
type Side = (String, Vec<Vec<String>>);

pub enum Said {
    /// A row of numbers for each node of the first side; none when they couldn't be told.
    Between([String; 2], Vec<f32>),
    Found(String, Vec<(String, f32)>),
    Near(String, Vec<(String, f32)>),
    /// Texts still to read.
    Left(usize),
    Fetched(u64),
    Ready,
    Failed(String),
}

/// A vector in a byte a number: its own scale, then 384 of them.
struct Small {
    hash: u64,
    scale: f32,
    v: Box<[i8]>,
}

impl Small {
    fn new(hash: u64, v: &[f32]) -> Self {
        let scale = v.iter().fold(0f32, |a, x| a.max(x.abs())).max(f32::MIN_POSITIVE) / 127.0;
        Self { hash, scale, v: v.iter().map(|x| (x / scale).round() as i8).collect() }
    }

    fn near(&self, to: &[f32]) -> f32 {
        self.scale * self.v.iter().zip(to).map(|(a, b)| f32::from(*a) * b).sum::<f32>()
    }
}

pub struct Index {
    /// Gone only while it closes.
    jobs: Option<Sender<Job>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    said: Receiver<Said>,
    pub model: PathBuf,
    /// What each node's text was when it was last sent.
    pub sent: HashMap<String, u64>,
}

impl Index {
    /// `model` is the packed model's path, there or not yet; `kept` the file the vectors stay in between runs.
    pub fn start(model: PathBuf, kept: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, todo) = channel();
        let (tell, said) = channel();
        let held = read_kept(&kept).unwrap_or_default();
        let sent = held.iter().map(|(id, s)| (id.clone(), s.hash)).collect();
        let at = model.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let say = |s: Said| {
                let there = tell.send(s).is_ok();
                wake();
                there && !stopped.load(Ordering::Relaxed)
            };
            work(&at, &kept, held, &todo, &say);
        });
        Self { jobs: Some(jobs), stop, thread: Some(thread), said, model, sent }
    }

    pub fn is_there(&self) -> bool {
        self.model.exists()
    }

    pub fn send(&self, job: Job) {
        // The thread ends only with this.
        if let Some(j) = &self.jobs {
            let _ = j.send(job);
        }
    }

    pub fn said(&self) -> Vec<Said> {
        self.said.try_iter().collect()
    }
}

/// The runtime mustn't be at work while the program ends, so closing waits for
/// the few texts being read.
impl Drop for Index {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn work(path: &Path, kept: &Path, mut held: HashMap<String, Small>, todo: &Receiver<Job>, say: &dyn Fn(Said) -> bool) {
    let mut model: Option<Model> = None;
    let mut texts: Vec<(String, u64, String)> = vec![];
    let mut asked: Vec<Job> = vec![];
    let mut changed = false;
    loop {
        // With nothing to read it waits, and lets the model go after a minute.
        let idle = asked.is_empty() && (texts.is_empty() || !path.exists());
        let first = if idle {
            match todo.recv_timeout(Duration::from_secs(60)) {
                Ok(j) => Some(j),
                Err(RecvTimeoutError::Timeout) => {
                    model = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            None
        };
        for job in first.into_iter().chain(todo.try_iter()) {
            match job {
                Job::Text { id, hash, text } => {
                    texts.retain(|t| t.0 != id);
                    texts.push((id, hash, text));
                }
                Job::Only(ids) => {
                    let ids: std::collections::HashSet<String> = ids.into_iter().collect();
                    let n = held.len();
                    held.retain(|id, _| ids.contains(id));
                    texts.retain(|t| ids.contains(&t.0));
                    changed |= n != held.len();
                }
                Job::Fetch => match fetch(path, say) {
                    Ok(()) => drop(say(Said::Ready)),
                    Err(e) => drop(say(Said::Failed(format!("The model couldn't be fetched: {e}")))),
                },
                ask => asked.push(ask),
            }
        }
        if !path.exists() {
            asked.clear();
            continue;
        }
        if model.is_none() && (!asked.is_empty() || !texts.is_empty()) {
            let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 4).clamp(1, 4));
            match Model::open(path, threads) {
                Ok(m) => model = Some(m),
                Err(e) => {
                    say(Said::Failed(format!("The model for meaning couldn't be opened: {e}")));
                    asked.clear();
                    texts.clear();
                    continue;
                }
            }
        }
        let Some(m) = &mut model else { continue };
        for job in asked.drain(..) {
            let answer = match job {
                Job::Ask(text) => {
                    let Ok(v) = m.embed(&[&text]) else { continue };
                    Said::Found(text, nearest(&held, &v[0], None))
                }
                Job::Near(id, levels) => {
                    let near = page(&held, &id, &levels).map_or(vec![], |v| nearest(&held, &v, Some(&id)));
                    Said::Near(id, near)
                }
                Job::Between(ends, left, right) => {
                    let read = |side: Vec<Side>| side.into_iter().map(|(id, levels)| page(&held, &id, &levels)).collect::<Vec<_>>();
                    let (left, right) = (read(left), read(right));
                    let near = |a: &Option<Vec<f32>>, b: &Option<Vec<f32>>| a.as_ref().zip(b.as_ref()).map_or(0.0, |(a, b)| a.iter().zip(b).map(|(x, y)| x * y).sum());
                    Said::Between(ends, left.iter().flat_map(|a| right.iter().map(move |b| near(a, b))).collect())
                }
                _ => continue,
            };
            if !say(answer) {
                return;
            }
        }
        // A few at a time, the latest asked first, so a question never waits long.
        let now = texts.split_off(texts.len().saturating_sub(16));
        if now.is_empty() {
            continue;
        }
        match m.embed(&now.iter().map(|t| t.2.as_str()).collect::<Vec<_>>()) {
            Ok(vectors) => {
                for ((id, hash, _), v) in now.into_iter().zip(vectors) {
                    held.insert(id, Small::new(hash, &v));
                }
                changed = true;
            }
            Err(e) => drop(say(Said::Failed(format!("Some rows couldn't be read for meaning: {e}")))),
        }
        let on = say(Said::Left(texts.len()));
        if (texts.is_empty() || !on) && std::mem::take(&mut changed) {
            // Lost, it is only made again.
            let _ = keep(kept, &held);
        }
        if !on {
            return;
        }
    }
}

/// A page's vector: its own, and half of what is under it, half again each level.
fn page(held: &HashMap<String, Small>, id: &str, levels: &[Vec<String>]) -> Option<Vec<f32>> {
    let own = held.get(id)?;
    let mut out: Vec<f32> = own.v.iter().map(|x| f32::from(*x) * own.scale).collect();
    let mut weight = 1.0;
    for level in levels {
        weight *= 0.5;
        let there: Vec<&Small> = level.iter().filter_map(|id| held.get(id)).collect();
        for s in &there {
            for (o, x) in out.iter_mut().zip(&s.v) {
                *o += weight / there.len() as f32 * f32::from(*x) * s.scale;
            }
        }
    }
    let length = out.iter().map(|x| x * x).sum::<f32>().sqrt().max(f32::MIN_POSITIVE);
    out.iter_mut().for_each(|x| *x /= length);
    Some(out)
}

fn nearest(held: &HashMap<String, Small>, to: &[f32], but: Option<&str>) -> Vec<(String, f32)> {
    let mut all: Vec<(&String, f32)> = held.iter().filter(|(id, _)| Some(id.as_str()) != but).map(|(id, s)| (id, s.near(to))).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    all.truncate(1000);
    all.into_iter().map(|(id, s)| (id.clone(), s)).collect()
}

fn keep(path: &Path, held: &HashMap<String, Small>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = b"ALEPHV1\n".to_vec();
    for (id, s) in held {
        out.extend((id.len() as u16).to_le_bytes());
        out.extend(id.as_bytes());
        out.extend(s.hash.to_le_bytes());
        out.extend(s.scale.to_le_bytes());
        out.extend((s.v.len() as u16).to_le_bytes());
        out.extend(s.v.iter().map(|x| *x as u8));
    }
    let new = path.with_extension("new");
    std::fs::write(&new, out)?;
    std::fs::rename(new, path)
}

fn read_kept(path: &Path) -> Option<HashMap<String, Small>> {
    let all = std::fs::read(path).ok()?;
    let mut rest = all.strip_prefix(b"ALEPHV1\n")?;
    let mut take = |n: usize| {
        let (a, b) = rest.split_at_checked(n)?;
        rest = b;
        Some(a)
    };
    let mut out = HashMap::new();
    while let Some(n) = take(2) {
        let id = String::from_utf8(take(usize::from(u16::from_le_bytes(n.try_into().ok()?)))?.to_vec()).ok()?;
        let hash = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let scale = f32::from_le_bytes(take(4)?.try_into().ok()?);
        let n = usize::from(u16::from_le_bytes(take(2)?.try_into().ok()?));
        out.insert(id, Small { hash, scale, v: take(n)?.iter().map(|x| *x as i8).collect() });
    }
    Some(out)
}

fn fetch(path: &Path, say: &dyn Fn(Said) -> bool) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| text(&e))?;
    }
    let mut from = ureq::get(FROM).call().map_err(|e| text(&e))?.into_body().into_reader();
    let new = path.with_extension("part");
    let mut to = std::fs::File::create(&new).map_err(|e| text(&e))?;
    let (mut got, mut told, mut hash) = (0u64, 0u64, Sha256::new());
    let mut some = vec![0; 1 << 16];
    loop {
        let n = from.read(&mut some).map_err(|e| text(&e))?;
        if n == 0 {
            break;
        }
        to.write_all(&some[..n]).map_err(|e| text(&e))?;
        hash.update(&some[..n]);
        got += n as u64;
        if got - told > 1_000_000 {
            told = got;
            if !say(Said::Fetched(got)) {
                return Err("it was stopped".into());
            }
        }
    }
    drop(to);
    if format!("{:x}", hash.finalize()) != HASH {
        let _ = std::fs::remove_file(&new);
        return Err("what came isn't the model".into());
    }
    std::fs::rename(&new, path).map_err(|e| text(&e))?;
    for old in BEFORE {
        let _ = std::fs::remove_file(path.with_file_name(old));
    }
    Ok(())
}
