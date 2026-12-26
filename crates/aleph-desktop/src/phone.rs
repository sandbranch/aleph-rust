//! The desktop's half of Aleph's iPhone app: the snapshot it reads, written
//! beside the files on a thread of its own, and the captures it leaves, filed
//! into their days. On only for the folders it was turned on for.

use crate::app::Aleph;
use aleph_core::phone::{Capture, Intake};
use aleph_core::{Workspace, snapshot};
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The searches by meaning answered so far: each text, and the nodes it found by id.
type Answers = HashMap<String, Vec<(String, f32)>>;

/// How long the files are left alone before a snapshot is written, and the
/// longest one waits while they keep changing.
#[derive(Clone, Copy)]
pub struct Pace {
    pub quiet: Duration,
    pub longest: Duration,
    pub look: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self { quiet: Duration::from_secs(10), longest: Duration::from_secs(60), look: Duration::from_secs(2) }
    }
}

enum Said {
    Captures(Vec<Capture>),
    Broken(String),
    /// Searches by meaning that nothing has answered yet.
    Asked(Vec<String>),
    Failed(String),
}

pub struct Phone {
    dir: PathBuf,
    saved: Option<Sender<Answers>>,
    said: Receiver<Said>,
    thread: Option<JoinHandle<()>>,
}

impl Phone {
    pub fn start(dir: &Path, pace: Pace, answers: Answers, ctx: &egui::Context) -> Self {
        let (saved, jobs) = channel();
        let (out, said) = channel();
        let (at, ctx) = (dir.to_path_buf(), ctx.clone());
        let thread = std::thread::spawn(move || {
            work(&at, pace, answers, &jobs, &|s| {
                if out.send(s).is_ok() {
                    ctx.request_repaint();
                }
            })
        });
        Self { dir: dir.into(), saved: Some(saved), said, thread: Some(thread) }
    }

    /// Ends it once the last changes are written.
    pub fn finish(mut self) {
        self.saved = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn work(dir: &Path, pace: Pace, mut answers: Answers, jobs: &Receiver<Answers>, say: &dyn Fn(Said)) {
    let mut intake = Intake::default();
    // The first and the last change no snapshot holds yet.
    let mut waits: Option<(Instant, Instant)> = None;
    let write = |answers: &Answers| match write(dir, answers, false) {
        Ok(asked) if !asked.is_empty() => say(Said::Asked(asked)),
        Ok(_) => {}
        Err(e) => say(Said::Failed(e.to_string())),
    };
    match self::write(dir, &answers, true) {
        Ok(asked) if !asked.is_empty() => say(Said::Asked(asked)),
        Ok(_) => {}
        Err(e) => say(Said::Failed(e.to_string())),
    }
    let mut looked: Option<Instant> = None;
    loop {
        if looked.is_none_or(|l| l.elapsed() >= pace.look) {
            looked = Some(Instant::now());
            let (found, broken) = intake.read(dir);
            if !found.is_empty() {
                say(Said::Captures(found));
            }
            broken.into_iter().for_each(|b| say(Said::Broken(b)));
        }
        if waits.is_some_and(|(first, last)| last.elapsed() >= pace.quiet || first.elapsed() >= pace.longest) {
            waits = None;
            write(&answers);
        }
        match jobs.recv_timeout(pace.look.min(pace.quiet)) {
            Ok(a) => {
                answers = a;
                let now = Instant::now();
                waits = Some((waits.map_or(now, |w| w.0), now));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if waits.is_some() {
                    write(&answers);
                }
                return;
            }
        }
    }
}

/// Writes the snapshot of the files as they are on the disk, and gives the
/// searches by meaning it has no answer for. `if_old`: only when the one there
/// is of other files.
fn write(dir: &Path, answers: &Answers, if_old: bool) -> std::io::Result<Vec<String>> {
    let ws = Workspace::open(dir)?;
    if if_old && snapshot::made_from(dir).is_some_and(|h| h == snapshot::hash_of(&ws.texts())) {
        return Ok(vec![]);
    }
    let found = answers.iter().map(|(text, near)| (text.clone(), near.iter().filter_map(|(id, s)| Some((ws.find(id)?, *s))).collect())).collect();
    ws.answers.borrow_mut().found = found;
    snapshot::write(&ws)?;
    let asked = std::mem::take(&mut ws.answers.borrow_mut().asked);
    Ok(asked.into_iter().filter(|t| !answers.contains_key(t)).collect())
}

impl Aleph {
    pub fn for_phone(&self) -> bool {
        self.phone_folders.contains(&self.ws.dir)
    }

    pub fn set_for_phone(&mut self, on: bool) {
        let dir = self.ws.dir.clone();
        self.phone_folders.retain(|d| *d != dir);
        if on {
            self.phone_folders.push(dir);
        }
        self.keep_settings();
    }

    fn answers_by_id(&self) -> Answers {
        let a = self.ws.answers.borrow();
        a.found.iter().map(|(t, near)| (t.clone(), near.iter().filter_map(|(k, s)| Some((self.ws.id(*k)?.to_string(), *s))).collect())).collect()
    }

    /// The files changed, or what a search finds in them did.
    pub(crate) fn tell_phone(&self) {
        if let Some(to) = self.phone.as_ref().filter(|p| p.dir == self.ws.dir).and_then(|p| p.saved.as_ref()) {
            let _ = to.send(self.answers_by_id());
        }
    }

    pub(crate) fn end_phone(&mut self) {
        if let Some(p) = self.phone.take() {
            p.finish();
        }
    }

    pub(crate) fn tick_phone(&mut self, ctx: &egui::Context) {
        if self.phone.as_ref().is_some_and(|p| p.dir != self.ws.dir || !self.for_phone()) {
            // Dropped, it writes what waits and ends by itself.
            self.phone = None;
        }
        if self.phone.is_none() && self.for_phone() {
            self.phone = Some(Phone::start(&self.ws.dir, self.phone_pace, self.answers_by_id(), ctx));
        }
        let Some(p) = &self.phone else { return };
        let said: Vec<Said> = p.said.try_iter().collect();
        for s in said {
            match s {
                Said::Captures(all) => self.file_from_phone(&all),
                Said::Broken(name) => self.say(&format!("{name} in “{}” can’t be read as a note from the phone. It stays where it is.", aleph_core::phone::FOLDER)),
                Said::Asked(texts) => self.ws.answers.borrow_mut().asked.extend(texts),
                Said::Failed(why) => self.say(&format!("The phone’s copy of this workspace couldn’t be written: {why}")),
            }
        }
    }

    /// Files captures in their days, saves, and lets go of the files whose
    /// rows are on the disk. One that isn't yet comes again with the next look.
    fn file_from_phone(&mut self, all: &[Capture]) {
        if self.ws.is_dirty() {
            self.save();
        }
        // An edit made outside is read first.
        if self.ws.is_dirty() || self.ws.changed_outside() {
            return;
        }
        let all: Vec<&Capture> = all.iter().filter(|c| c.path.exists()).collect();
        self.keep_version("aleph");
        let days: Vec<_> = all.iter().filter(|c| self.ws.file_from_phone(c).is_some()).map(|c| c.day).collect();
        if !days.is_empty() {
            self.ws.settle_built(None);
            self.ws.commit_apart();
            self.save();
            self.keep_version("aleph");
            self.refresh();
        }
        for c in all {
            if self.ws.holds_on_disk(c)
                && let Err(e) = std::fs::remove_file(&c.path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                self.say(&format!("A note from the phone is filed, but its file couldn’t be deleted: {e}"));
            }
        }
        match days[..] {
            [] => {}
            [day] => self.say(&format!("A note from your phone is in {}.", aleph_core::dates::day_label(day))),
            _ => self.say(&format!("{} notes from your phone are in their days.", days.len())),
        }
    }
}
