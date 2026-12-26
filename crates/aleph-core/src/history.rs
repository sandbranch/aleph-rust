//! A workspace's history, as Aleph keeps it: each version of the folder's
//! files is a commit in a git repository of the program's own, its message
//! naming the nodes that changed. git never reads or writes the workspace.
//!
//! The folder carries a copy of them, a git bundle a month
//! (`.aleph/history/2026-11.bundle`), each with what the months before lack.
//! Aleph writes the same ones, so a bundle is only ever written over once
//! its versions are in this repository, and goes out again with them.

use crate::{Key, Workspace, org};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{Error, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

const MAIN: &str = "refs/heads/main";
/// A line of versions that parted from the branch: a ref each, named by its last commit.
const KEPT: &str = "refs/kept/";
/// How long a computer that said nothing still counts as running, in ms.
const SILENT: i64 = 120_000;
const LIBRARY: &str = "00000000-0000-0000-0000-000000000002";

pub type Texts = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub commit: String,
    /// Seconds since 1970.
    pub at: i64,
    pub writer: String,
    /// The nodes it changed; `None` for the first version, which holds them all.
    pub blocks: Option<HashSet<String>>,
    pages: HashSet<String>,
}

enum Job {
    Keep { texts: Texts, writer: &'static str, at: i64 },
    /// Writes the month's bundle into the folder.
    Carry,
    /// Says when every job before it is done.
    Settle(Sender<()>),
}

/// Keeps versions on a thread of its own, one after the other.
pub struct History {
    repo: PathBuf,
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl History {
    /// Opens the repository in `repo`, making it when there is none, and reads
    /// in what `folder` carries. An error when there is no git to run.
    pub fn open(repo: &Path, folder: &Path) -> Result<Self> {
        if !repo.join("HEAD").exists() {
            std::fs::create_dir_all(repo)?;
            git(repo, &["init", "--bare", "--quiet", "--template=", "--initial-branch=main"], b"")?;
        }
        git(repo, &["config", "gc.auto", "0"], b"")?;
        let (jobs, asked) = channel();
        let (at, folder) = (repo.to_path_buf(), folder.to_path_buf());
        let thread = std::thread::spawn(move || {
            let mut carried = Carried { repo: at.clone(), folder, bundles: BTreeMap::new() };
            let mut held = None;
            if let Err(e) = carried.read() {
                eprintln!("The folder's copy of the history was not read: {e}");
            }
            let mut carry = |held: &mut Option<HashMap<String, u64>>| match carried.write() {
                // What the last version holds is read again.
                Ok(true) => *held = None,
                Ok(false) => {}
                Err(e) => eprintln!("The folder's copy of the history was not written: {e}"),
            };
            for job in asked {
                match job {
                    Job::Keep { texts, writer, at: when } => {
                        if let Err(e) = keep(&at, &mut held, &texts, writer, when) {
                            // The next version tries again, from what the repository holds.
                            held = None;
                            eprintln!("A version was not kept: {e}");
                        }
                    }
                    Job::Carry => carry(&mut held),
                    Job::Settle(done) => {
                        let _ = done.send(());
                    }
                }
            }
            carry(&mut held);
        });
        Ok(Self { repo: repo.to_path_buf(), jobs: Some(jobs), thread: Some(thread) })
    }

    fn send(&self, job: Job) {
        if let Some(j) = &self.jobs {
            let _ = j.send(job);
        }
    }

    /// Keeps these files as a version, unless the last one is the same.
    pub fn keep(&self, mut texts: Texts, writer: &'static str, at: i64) {
        texts.retain(|path, _| !path.starts_with(".aleph/"));
        self.send(Job::Keep { texts, writer, at });
    }

    /// Writes the versions into the folder's copy, behind what was asked before.
    pub fn carry(&self) {
        self.send(Job::Carry);
    }

    /// Waits for the versions asked for to be kept.
    pub fn settle(&self) {
        let (done, wait) = channel();
        self.send(Job::Settle(done));
        let _ = wait.recv();
    }

    /// The versions that changed a node or what is under it, newest first.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        self.settle();
        if git(&self.repo, &["for-each-ref", "--count=1"], b"")?.is_empty() {
            return Ok(vec![]);
        }
        let format = "--format=%H%x1f%ct%x1f%B%x1e";
        let grep = format!("--grep={id}");
        let mut out = read_log(&git(&self.repo, &["log", "--all", "--date-order", format, "--fixed-strings", &grep], b"")?);
        out.retain(|v| v.blocks.as_ref().is_none_or(|b| b.contains(id)) || v.pages.contains(id));
        for first in read_log(&git(&self.repo, &["log", "--all", "--max-parents=0", format], b"")?) {
            if !out.iter().any(|v| v.commit == first.commit) {
                out.push(first);
            }
        }
        Ok(out)
    }

    /// Every file as a version holds it.
    pub fn texts(&self, commit: &str) -> Result<Texts> {
        files_at(&self.repo, commit)
    }
}

impl Drop for History {
    /// What waits is kept, and carried, before the program ends.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn git(repo: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let none = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut c = Command::new("git");
    c.args(args).env("GIT_DIR", repo).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", none).env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    for name in ["GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_COMMON_DIR", "GIT_NAMESPACE"] {
        c.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        c.creation_flags(0x0800_0000);
    }
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdin = child.stdin.take();
    let out = std::thread::scope(|s| {
        // Written beside the reading: git may answer before it has read it all.
        s.spawn(move || stdin.map(|mut i| i.write_all(input)));
        child.wait_with_output()
    })?;
    if out.status.success() { Ok(out.stdout) } else { Err(Error::other(format!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr).trim()))) }
}

fn read_log(out: &[u8]) -> Vec<Version> {
    let read = |entry: &str| {
        let mut parts = entry.trim_start().splitn(3, '\x1f');
        let (commit, at, body) = (parts.next()?, parts.next()?, parts.next()?);
        let field = |name: &str| body.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("");
        let list = |name: &str| field(name).split_whitespace().map(str::to_string).collect();
        let first = body.starts_with("History starts");
        Some(Version { commit: commit.into(), at: at.parse().ok()?, writer: field("Writer: ").into(), blocks: (!first).then(|| list("Blocks: ")), pages: list("Pages: ") })
    };
    String::from_utf8_lossy(out).split('\x1e').filter_map(read).collect()
}

fn files_at(repo: &Path, commit: &str) -> Result<Texts> {
    let tree = String::from_utf8_lossy(&git(repo, &["ls-tree", "-r", "-z", "--end-of-options", commit], b"")?).into_owned();
    let files: Vec<(&str, &str)> = tree.split('\0').filter_map(|e| e.split_once('\t').and_then(|(about, path)| Some((path, about.split(' ').nth(2)?)))).collect();
    let asked: String = files.iter().map(|(_, blob)| format!("{blob}\n")).collect();
    let out = git(repo, &["cat-file", "--batch"], asked.as_bytes())?;
    let mut texts = Texts::new();
    let mut at = 0;
    for (path, _) in files {
        let broken = || Error::other("git gave half a version");
        let eol = at + out[at..].iter().position(|b| *b == b'\n').ok_or_else(broken)?;
        let size: usize = String::from_utf8_lossy(&out[at..eol]).rsplit(' ').next().and_then(|n| n.parse().ok()).ok_or_else(broken)?;
        let text = out.get(eol + 1..eol + 1 + size).ok_or_else(broken)?;
        texts.insert(path.to_string(), String::from_utf8_lossy(text).into_owned());
        at = eol + 2 + size;
    }
    Ok(texts)
}

/// A month's bundle as it was last read in or written.
struct Bundle {
    /// Its refs, `<commit> <ref>` each, in order.
    refs: Vec<String>,
    stamp: Stamp,
    /// Whether the repository holds its versions. One it doesn't is never written over.
    read: bool,
}

type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

fn commit_of(line: &str) -> &str {
    line.split(' ').next().unwrap_or("")
}

/// The folder's copy of the versions.
struct Carried {
    repo: PathBuf,
    folder: PathBuf,
    bundles: BTreeMap<String, Bundle>,
}

impl Carried {
    fn dir(&self) -> PathBuf {
        self.folder.join(".aleph/history")
    }

    fn ask(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&git(&self.repo, args, b"")?).into_owned())
    }

    /// Refs as git lists them, in order, without HEAD.
    fn refs(&self, args: &[&str]) -> Result<Vec<String>> {
        let mut refs: Vec<String> = self.ask(args)?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.ends_with(" HEAD")).collect();
        refs.sort();
        Ok(refs)
    }

    fn main(&self) -> Result<String> {
        Ok(self.ask(&["for-each-ref", "--format=%(objectname)", MAIN])?.trim().to_string())
    }

    /// Whether the repository's refs reach all of these; not when it lacks one.
    fn reaches(&self, commits: &[&str]) -> bool {
        let args = [&["rev-list", "-n", "1"], commits, &["--not", "--all"]].concat();
        self.ask(&args).is_ok_and(|out| out.trim().is_empty())
    }

    /// Whether `commit` is `tip`, or came before it.
    fn holds(&self, tip: &str, commit: &str) -> Result<bool> {
        Ok(self.ask(&["rev-list", "-n", "1", commit, "--not", tip])?.trim().is_empty())
    }

    /// Reads in what the folder's bundles hold and the repository lacks. A
    /// bundle read before and not changed since is passed over. Says whether
    /// the branch moved.
    fn read(&mut self) -> Result<bool> {
        // Refs an earlier build put the bundles' lines under.
        for line in self.refs(&["for-each-ref", "--format=%(objectname) %(refname)", "refs/folder"])? {
            if let Some((commit, name)) = line.split_once(' ') {
                self.ask(&["update-ref", &format!("{KEPT}{commit}"), commit])?;
                self.ask(&["update-ref", "-d", name])?;
            }
        }
        let is_month = |s: &str| s.len() == 7 && s.char_indices().all(|(i, c)| if i == 4 { c == '-' } else { c.is_ascii_digit() });
        let mut names: Vec<String> = match std::fs::read_dir(self.dir()) {
            Ok(entries) => entries.flatten().filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".bundle")).filter(|n| is_month(n)).map(str::to_string)).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e),
        };
        names.sort();
        self.bundles.retain(|n, _| names.contains(n));
        let before = self.main()?;
        let mut more = false;
        for name in names {
            let path = self.dir().join(format!("{name}.bundle"));
            let now = stamp(&path);
            // One that failed is tried again once another came in, which may hold what it needs.
            if self.bundles.get(&name).is_some_and(|b| b.stamp == now && (b.read || !more)) {
                continue;
            }
            let (refs, read) = match self.read_one(&path) {
                Ok(refs) => (refs, true),
                Err(e) => {
                    eprintln!("{} could not be read, and is left as it is: {e}", path.display());
                    (vec![], false)
                }
            };
            more |= read;
            self.bundles.insert(name, Bundle { refs, stamp: now, read });
        }
        self.follow()?;
        Ok(self.main()? != before)
    }

    fn read_one(&self, path: &Path) -> Result<Vec<String>> {
        let at = path.to_string_lossy();
        let refs = self.refs(&["bundle", "list-heads", &at])?;
        let commits: Vec<&str> = refs.iter().map(|l| commit_of(l)).collect();
        if commits.is_empty() || self.reaches(&commits) {
            return Ok(refs);
        }
        let names = refs.iter().filter_map(|l| l.split_once(' ').map(|x| x.1));
        let args: Vec<&str> = ["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", &at].into_iter().chain(names).collect();
        self.ask(&args)?;
        for c in commits {
            if !self.reaches(&[c]) {
                self.ask(&["update-ref", &format!("{KEPT}{c}"), c])?;
            }
        }
        Ok(refs)
    }

    /// The branch goes on from the folder's newest version, so two programs
    /// that take turns keep one line. What was kept here apart from it stays
    /// beside it.
    fn follow(&self) -> Result<()> {
        let theirs = self.bundles.values().rev().filter(|b| b.read).find_map(|b| b.refs.iter().find(|r| r.ends_with(&format!(" {MAIN}"))));
        if let Some(theirs) = theirs.map(|r| commit_of(r)) {
            let ours = self.main()?;
            if ours.is_empty() || !self.holds(&ours, theirs)? {
                if !ours.is_empty() && !self.holds(theirs, &ours)? {
                    self.ask(&["update-ref", &format!("{KEPT}{ours}"), &ours])?;
                }
                self.ask(&["update-ref", MAIN, theirs])?;
            }
            // A line the branch holds needs no ref of its own.
            for line in self.refs(&["for-each-ref", "--format=%(objectname) %(refname)", "--merged", MAIN, KEPT])? {
                if let Some((commit, name)) = line.split_once(' ') {
                    self.ask(&["update-ref", "-d", name, commit])?;
                }
            }
        }
        Ok(())
    }

    /// Whether another computer writes this folder's files now, as its
    /// `device.json` says: then the bundles are its to write.
    fn another_writes(&self) -> bool {
        let now = chrono::Utc::now().timestamp_millis();
        let writes = |path: PathBuf| {
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            let seen = v["seen"].as_i64().unwrap_or(0);
            Some(v["kind"] != "phone" && seen > 0 && now - seen < SILENT && v["writes"].is_object() && v["writes"]["yielded"].is_null())
        };
        std::fs::read_dir(self.folder.join(".aleph/devices")).is_ok_and(|d| d.flatten().any(|e| writes(e.path().join("device.json")).unwrap_or(false)))
    }

    /// Writes this month's bundle: the lines the months before don't hold,
    /// with the versions since. What another program wrote is read in first.
    /// Says whether the branch moved.
    fn write(&mut self) -> Result<bool> {
        let mut moved = false;
        // A folder that went away is not made again.
        if !self.folder.join("home.org").exists() || self.another_writes() {
            return Ok(moved);
        }
        let name = chrono::Local::now().format("%Y-%m").to_string();
        let path = self.dir().join(format!("{name}.bundle"));
        // A bundle a sync service keeps elsewhere has not been read.
        if self.dir().join(format!(".{name}.bundle.icloud")).exists() {
            return Ok(moved);
        }
        let build = self.repo.with_file_name("history.bundle");
        for _ in 0..3 {
            moved |= self.read()?;
            let month = self.bundles.get(&name);
            if month.is_some_and(|b| !b.read) {
                return Ok(moved);
            }
            let before: BTreeSet<String> = self.bundles.range(..name.clone()).filter(|(_, b)| b.read).flat_map(|(_, b)| b.refs.iter().map(|r| commit_of(r).to_string())).collect();
            let mut args = vec!["for-each-ref", "--format=%(objectname) %(refname)"];
            args.extend(before.iter().flat_map(|c| ["--no-merged", c]));
            let refs = self.refs(&args)?;
            if refs.is_empty() || month.is_some_and(|b| b.refs == refs) {
                return Ok(moved);
            }
            let was = month.and_then(|b| b.stamp);
            // Left by a write that was stopped.
            let _ = std::fs::remove_file(build.with_file_name("history.bundle.lock"));
            let not: Vec<String> = before.iter().map(|c| format!("^{c}")).collect();
            let to = build.to_string_lossy();
            let args: Vec<&str> = ["bundle", "create", "--quiet", &to, "--all"].into_iter().chain(not.iter().map(String::as_str)).collect();
            self.ask(&args)?;
            // Beside the bundle first, since the folder may be on another disk; then over it at once.
            std::fs::create_dir_all(self.dir())?;
            let beside = self.dir().join(format!(".{name}.writing"));
            let put = std::fs::copy(&build, &beside).and_then(|_| {
                // Written by another program meanwhile: read it, and build again.
                let same = stamp(&path) == was;
                if same { std::fs::rename(&beside, &path).map(|()| true) } else { Ok(false) }
            });
            let _ = std::fs::remove_file(&build);
            let _ = std::fs::remove_file(&beside);
            if put? {
                self.bundles.insert(name, Bundle { refs, stamp: stamp(&path), read: true });
                return Ok(moved);
            }
        }
        Ok(moved)
    }
}

fn hash_of(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// What each node of a file says: a hash of its own lines and of the list of
/// its rows, and the node it is under. A heading without an id is its parent's.
fn scan(path: &str, text: &str) -> HashMap<String, (u64, String)> {
    let top = if path.starts_with("library/") { LIBRARY } else { "" };
    let mut out: HashMap<String, (DefaultHasher, String)> = HashMap::new();
    let mut open: Vec<(usize, String)> = vec![];
    let lines: Vec<&str> = org::lines(text).collect();
    let id_from = |i: usize| {
        let mut rest = lines[i..].iter().skip_while(|l| ["CLOSED:", "SCHEDULED:", "DEADLINE:"].iter().any(|p| l.starts_with(p)));
        let drawer = rest.next().is_some_and(|l| l.trim() == ":PROPERTIES:");
        drawer.then(|| rest.map_while(|l| Some(l.trim()).filter(|l| *l != ":END:")).find_map(|l| l.strip_prefix(":ID:"))).flatten().map(|s| s.trim().to_string())
    };
    let mut at = id_from(0).unwrap_or_else(|| top.to_string());
    open.push((0, at.clone()));
    out.insert(at.clone(), (DefaultHasher::new(), if at == top { String::new() } else { top.into() }));
    for (i, line) in lines.iter().enumerate() {
        let level = org::heading_level(line);
        if level > 0 {
            open.retain(|(l, _)| *l < level);
            let up = open.last().map_or_else(|| top.to_string(), |(_, id)| id.clone());
            let id = lines.get(i + 1).and_then(|_| id_from(i + 1));
            if let Some((h, _)) = out.get_mut(&up) {
                id.as_deref().unwrap_or(line).hash(h);
            }
            at = id.unwrap_or_else(|| up.clone());
            open.push((level, at.clone()));
            if at != up {
                out.entry(at.clone()).or_insert_with(|| (DefaultHasher::new(), up));
            }
        }
        if let Some((h, _)) = out.get_mut(&at) {
            line.trim_start_matches('*').hash(h);
        }
    }
    out.into_iter().map(|(id, (h, up))| (id, (h.finish(), up))).collect()
}

/// The nodes that differ between two texts of a file, and every node above them.
fn changed(path: &str, before: &str, after: &str, blocks: &mut BTreeSet<String>, pages: &mut BTreeSet<String>) {
    let (a, b) = (scan(path, before), scan(path, after));
    for id in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        if a.get(id).map(|x| x.0) == b.get(id).map(|x| x.0) {
            continue;
        }
        if !id.is_empty() {
            blocks.insert(id.clone());
        }
        for side in [&a, &b] {
            let mut up = side.get(id).map(|x| x.1.clone());
            while let Some(u) = up.filter(|u| !u.is_empty()) {
                up = side.get(&u).map(|x| x.1.clone());
                pages.insert(u);
            }
        }
    }
}

fn keep(repo: &Path, held: &mut Option<HashMap<String, u64>>, texts: &Texts, writer: &str, at: i64) -> Result<()> {
    let first = git(repo, &["rev-parse", "--verify", "--quiet", MAIN], b"").is_err();
    let last = match held.take() {
        Some(h) => h,
        None if first => HashMap::new(),
        None => files_at(repo, MAIN)?.iter().map(|(p, t)| (p.clone(), hash_of(t))).collect(),
    };
    let now: HashMap<String, u64> = texts.iter().map(|(p, t)| (p.clone(), hash_of(t))).collect();
    let paths: BTreeSet<&String> = now.iter().filter(|(p, h)| last.get(*p) != Some(h)).map(|(p, _)| p).chain(last.keys().filter(|p| !now.contains_key(*p))).collect();
    if paths.is_empty() {
        *held = Some(now);
        return Ok(());
    }
    let (mut blocks, mut pages) = (BTreeSet::new(), BTreeSet::new());
    if !first {
        for p in &paths {
            let before = if last.contains_key(*p) { String::from_utf8_lossy(&git(repo, &["cat-file", "blob", &format!("{MAIN}:{p}")], b"")?).into_owned() } else { String::new() };
            changed(p, &before, texts.get(*p).map_or("", String::as_str), &mut blocks, &mut pages);
        }
    }
    let outside = if writer == "outside" { " outside Aleph" } else { "" };
    let mut said = match (first, blocks.len()) {
        (true, _) => "History starts".to_string(),
        (_, 0) => format!("The files changed{outside}"),
        (_, 1) => format!("1 node changed{outside}"),
        (_, n) => format!("{n} nodes changed{outside}"),
    };
    said += &format!("\n\nWriter: {writer}\nBuild: aleph-rust {}\n", env!("CARGO_PKG_VERSION"));
    for (name, ids) in [("Blocks", &blocks), ("Pages", &pages)] {
        if !ids.is_empty() {
            said += &format!("{name}: {}\n", ids.iter().map(String::as_str).collect::<Vec<_>>().join(" "));
        }
    }
    let mut stream = format!("commit {MAIN}\ncommitter Aleph <history@aleph.local> {at} +0000\ndata {}\n{said}", said.len()).into_bytes();
    if !first {
        stream.extend(format!("from {MAIN}^0\n").bytes());
    }
    for p in paths {
        match texts.get(p) {
            Some(t) => {
                stream.extend(format!("M 100644 inline {p}\ndata {}\n", t.len()).bytes());
                stream.extend(t.bytes());
                stream.push(b'\n');
            }
            None => stream.extend(format!("D {p}\n").bytes()),
        }
    }
    git(repo, &["fast-import", "--quiet", "--date-format=raw"], &stream)?;
    *held = Some(now);
    Ok(())
}

/// The nodes a version's line speaks of, as a page's list of versions says it.
pub fn version_line(ws: &Workspace, v: &Version, id: &str) -> String {
    let Some(blocks) = &v.blocks else { return "History starts".into() };
    let own = blocks.contains(id);
    let under = ws.find(id).map_or(0, |k| ws.subtree(k).into_iter().filter(|c| *c != k && ws.id(*c).is_some_and(|i| blocks.contains(i))).count());
    let said = match (own, under) {
        (true, 0) => "This node".to_string(),
        (true, n) => format!("This node and {n} under it"),
        (false, 0) => "Nodes under it then".into(),
        (false, 1) => "1 node under it".into(),
        (false, n) => format!("{n} nodes under it"),
    };
    said + match v.writer.as_str() {
        "outside" => ", outside Aleph",
        "phone" => ", on the phone",
        _ => "",
    }
}

/// Restore, as Aleph promises it: a node goes back to a version, and what it
/// changes stays inside the node. A row removed since comes back, a row added
/// since stays, and a row that also lives elsewhere is never touched: where
/// the version held it otherwise, a copy of the version's takes its place.
impl Workspace {
    /// Whether the node was there to restore. One step of undo.
    pub fn restore_version(&mut self, past: &Workspace, id: &str) -> bool {
        let (Some(now), Some(then)) = (self.find(id), past.find(id)) else { return false };
        let page: HashSet<_> = self.subtree(now).into_iter().collect();
        let mut seen = HashSet::new();
        self.own_lines(past, then, now);
        self.walk(past, then, now, &page, &mut seen);
        self.commit(None);
        true
    }

    fn own_lines(&mut self, past: &Workspace, then: Key, now: Key) {
        if self.lines(now) != past.lines(then) {
            let (head, body) = past.lines(then);
            let (head, body) = (head.to_string(), body.to_string());
            self.rewrite(now, Some(head), body);
        }
    }

    /// Whether it stands, or is some field's value, outside the page.
    fn lives_elsewhere(&self, key: Key, page: &HashSet<Key>) -> bool {
        let link = self.id(key).map(|i| format!("[[id:{i}]"));
        let held = |k: &Key| link.as_ref().is_some_and(|l| self.lines(*k).1.contains(l.as_str()) && self.block(*k).placement.is_none() && self.own_fields(*k).iter().any(|f| f.values.iter().any(|v| v.contains(l.as_str()))));
        !page.contains(&key) && !self.in_library(key) || self.places(key).iter().any(|k| !page.contains(k)) || self.mentions(key).iter().any(|k| !page.contains(k) && held(k))
    }

    fn same_as(&self, past: &Workspace, then: Key, now: Key) -> bool {
        let (a, b) = (&past.node(then).children, &self.node(now).children);
        past.lines(then) == self.lines(now) && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| self.same_as(past, *a, *b))
    }

    /// The version's rows under a node, made again; `fresh` gives them new ids.
    fn copy_from(&mut self, past: &Workspace, then: Key, parent: Key, at: usize, fresh: bool) -> Key {
        let (head, body) = past.lines(then);
        let body = match past.id(then) {
            Some(id) if fresh => body.replacen(id, &crate::dates::new_block_id(), 1),
            _ => body.to_string(),
        };
        let head = head.to_string();
        let key = self.insert_bare(parent, at, "", "");
        self.rewrite(key, Some(head), body);
        for (i, c) in past.node(then).children.clone().into_iter().enumerate() {
            self.copy_from(past, c, key, i, fresh);
        }
        key
    }

    fn walk(&mut self, past: &Workspace, then: Key, now: Key, page: &HashSet<Key>, seen: &mut HashSet<Key>) {
        if !seen.insert(now) {
            return;
        }
        let mut want: Vec<Key> = vec![];
        for v in past.node(then).children.clone() {
            let rows = self.node(now).children.clone();
            let free = |k: &Key, want: &[Key]| !want.contains(k);
            let b = past.block(v);
            // A line that names a node comes back while the node is there to show.
            if let Some(target) = b.placement.clone() {
                let here = rows.iter().copied().find(|k| free(k, &want) && self.id(self.shown(*k)) == Some(&target));
                match here {
                    Some(k) => want.push(k),
                    None if self.find(&target).is_some_and(|k| !self.is_trashed(k)) => want.push(self.copy_from(past, v, now, usize::MAX, false)),
                    None => {}
                }
                continue;
            }
            let Some(id) = past.id(v).map(str::to_string) else {
                let here = rows.iter().copied().find(|k| free(k, &want) && self.same_as(past, v, *k));
                let k = here.unwrap_or_else(|| self.copy_from(past, v, now, usize::MAX, false));
                want.push(k);
                continue;
            };
            // One in the Trash comes out of it, with its rows.
            let binned = || self.trash().into_iter().flat_map(|k| self.subtree(k)).find(|k| self.id(*k) == Some(&id));
            let Some(live) = self.find(&id).or_else(binned) else {
                // Made again without its rows: each of them may still be somewhere.
                let (head, body) = past.lines(v);
                let (head, body) = (head.to_string(), body.to_string());
                let k = self.insert_bare(now, usize::MAX, "", "");
                self.rewrite(k, Some(head), body);
                want.push(k);
                self.walk(past, v, k, page, seen);
                continue;
            };
            let here = rows.iter().copied().find(|k| self.shown(*k) == live);
            if !self.is_trashed(live) && self.lives_elsewhere(live, page) {
                if let Some(k) = here.filter(|_| self.same_as(past, v, live)) {
                    want.push(k);
                    continue;
                }
                if let Some(k) = here {
                    // Its heading goes to another of its places before this one goes.
                    if k == live {
                        self.hand_over(live);
                    }
                    if self.get(k).is_some_and(|n| n.parent == Some(now)) {
                        self.remove(k);
                    }
                }
                want.push(self.copy_from(past, v, now, usize::MAX, true));
                continue;
            }
            let row = here.unwrap_or(live);
            if here.is_none() {
                self.move_to(live, now, usize::MAX);
            }
            self.own_lines(past, v, live);
            want.push(row);
            self.walk(past, v, live, page, seen);
        }
        // Rows added since stay, after the row they follow now.
        let mut after = 0;
        for k in self.node(now).children.clone() {
            match want.iter().position(|w| *w == k) {
                Some(i) => after = i + 1,
                None => {
                    want.insert(after, k);
                    after += 1;
                }
            }
        }
        for (i, k) in want.into_iter().enumerate() {
            if self.node(now).children.get(i) != Some(&k) {
                self.move_to(k, now, i);
            }
        }
    }

    /// Puts a node's heading where a line names it elsewhere, the line gone.
    fn hand_over(&mut self, key: Key) {
        let parent = self.node(key).parent;
        let line = self.places(key).into_iter().find(|k| self.node(*k).parent != parent && !self.path_to(*k).contains(&key));
        match line.and_then(|l| Some((l, self.place(l)?))) {
            Some((line, (to, at))) => {
                self.move_to(key, to, at);
                self.remove(line);
            }
            // Only a field holds it: its page is the Library's.
            None => {
                let month = self.library_month(key);
                self.move_to(key, month, usize::MAX);
            }
        }
    }
}

