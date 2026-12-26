//! The same tools over HTTP, for scripts on this computer: Aleph's local API,
//! by the same addresses and answers. `GET /tools` lists them, `GET /guide`
//! says how a workspace is organized, and `POST /tools/NAME` runs one.
//! Each asks for the token, so no web page and no other user gets in.

use super::{Desk, GUIDE, list};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// Where Aleph's own answers.
pub const PORT: u16 = 7316;
/// The longest body, and the longest head, a script may send.
const BODY: u64 = 8 << 20;
const HEAD: u64 = 16 << 10;
/// Scripts answered at once.
const MOST: usize = 16;

/// Answers scripts until it is dropped.
pub struct Api {
    pub dir: PathBuf,
    pub at: SocketAddr,
    over: Arc<AtomicBool>,
    listens: Option<std::thread::JoinHandle<()>>,
}

struct Inside {
    token: String,
    desk: mpsc::Sender<Job>,
    busy: AtomicUsize,
}

/// A call, and where its answer goes.
struct Job {
    app: String,
    tool: String,
    given: Value,
    said: mpsc::Sender<Result<String, String>>,
}

/// Runs the calls one at a time: each reads the folder and writes it.
fn work(dir: &Path, jobs: &mpsc::Receiver<Job>) {
    let mut desk: Option<Desk> = None;
    for job in jobs {
        let mut run = || {
            if desk.is_none() {
                desk = Some(Desk::open(dir).map_err(|e| format!("The workspace at {} couldn't be opened: {e}", dir.display()))?);
            }
            desk.as_mut().expect("opened just now").run(&job.app, &job.tool, &job.given)
        };
        // A call that breaks leaves the folder read afresh for the next.
        let said = catch_unwind(AssertUnwindSafe(&mut run)).unwrap_or_else(|_| {
            desk = None;
            Err("This call failed inside Aleph.".into())
        });
        let _ = job.said.send(said);
    }
}

/// A new token, which nobody can guess.
pub fn token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Api {
    /// Port 0 takes any that is free.
    pub fn start(dir: &Path, token: &str, port: u16) -> io::Result<Self> {
        if token.is_empty() {
            return Err(io::Error::other("no token"));
        }
        // This computer alone: nothing off it reaches it.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let at = listener.local_addr()?;
        let over = Arc::new(AtomicBool::new(false));
        let (desk, jobs) = mpsc::channel();
        let folder = dir.to_path_buf();
        std::thread::spawn(move || work(&folder, &jobs));
        let inside = Arc::new(Inside { token: token.to_string(), desk, busy: AtomicUsize::new(0) });
        let ends = over.clone();
        let listens = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if ends.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                if inside.busy.fetch_add(1, Ordering::SeqCst) >= MOST {
                    inside.busy.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let (inside, ends) = (inside.clone(), ends.clone());
                std::thread::spawn(move || {
                    let _ = inside.answer(stream, &ends);
                    inside.busy.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Ok(Self { dir: dir.to_path_buf(), at, over, listens: Some(listens) })
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // The listener waits for a caller, so one calls; then its port is free for the next.
        if TcpStream::connect_timeout(&self.at, Duration::from_millis(500)).is_ok() {
            let _ = self.listens.take().map(std::thread::JoinHandle::join);
        }
    }
}

/// Whether two texts are the same, in a time that doesn't tell how much of them is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// One request as far as it matters here.
#[derive(Default)]
struct Asked {
    method: String,
    path: String,
    token: String,
    app: Option<String>,
    long: u64,
    waits: bool,
}

fn read_head(from: &mut impl BufRead) -> io::Result<Option<Asked>> {
    let mut head = from.take(HEAD);
    let mut line = String::new();
    head.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else { return Ok(None) };
    let mut out = Asked { method: method.into(), path: path.split(['?', '#']).next().unwrap_or("").into(), ..Default::default() };
    loop {
        line.clear();
        if head.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let said = line.trim_end();
        if said.is_empty() {
            return Ok(Some(out));
        }
        let Some((name, value)) = said.split_once(':') else { continue };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "authorization" => out.token = value.split_once(' ').filter(|(kind, _)| kind.eq_ignore_ascii_case("bearer")).map_or("", |v| v.1.trim()).into(),
            "x-aleph-app" => out.app = Some(value.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string()).filter(|a| !a.is_empty()),
            "content-length" => match value.parse() {
                Ok(n) => out.long = n,
                Err(_) => return Ok(None),
            },
            // A body in pieces, as a script that doesn't know its length sends it, isn't read here.
            "transfer-encoding" => return Ok(None),
            "expect" => out.waits = value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
}

impl Inside {
    fn answer(&self, mut stream: TcpStream, ends: &AtomicBool) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut from = BufReader::new(stream.try_clone()?);
        let (status, said) = match read_head(&mut from)? {
            None => ("400 Bad Request", json!({ "error": "This request can't be read. A body needs a Content-Length." })),
            Some(a) if !same(&a.token, &self.token) => ("401 Unauthorized", json!({ "error": "A bearer token from Settings › Connections is needed." })),
            Some(a) => match (a.method.as_str(), a.path.as_str(), a.path.strip_prefix("/tools/")) {
                ("GET", "/tools", _) => ("200 OK", list()),
                ("GET", "/guide", _) => ("200 OK", json!({ "guide": GUIDE })),
                ("POST", _, Some(tool)) if !tool.is_empty() => {
                    if a.long > BODY {
                        ("413 Content Too Large", json!({ "error": "The body is too long." }))
                    } else {
                        if a.waits {
                            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
                        }
                        let mut body = vec![0; a.long as usize];
                        from.read_exact(&mut body)?;
                        // Turned off, or on another folder, while it came in.
                        if ends.load(Ordering::SeqCst) {
                            return Ok(());
                        }
                        match self.run(a.app.as_deref().unwrap_or("A script"), tool, &body) {
                            Ok(text) => ("200 OK", json!({ "text": text })),
                            Err(e) => ("400 Bad Request", json!({ "error": e })),
                        }
                    }
                }
                _ => ("404 Not Found", json!({ "error": "POST /tools/<name>, GET /tools or GET /guide." })),
            },
        };
        let said = said.to_string();
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len())?;
        stream.flush()?;
        // What wasn't read is let in and dropped, or the answer could be lost with it.
        stream.shutdown(std::net::Shutdown::Write)?;
        io::copy(&mut from.take(BODY), &mut io::sink())?;
        Ok(())
    }

    fn run(&self, app: &str, tool: &str, body: &[u8]) -> Result<String, String> {
        let given: Value = if body.trim_ascii().is_empty() { json!({}) } else { serde_json::from_slice(body).map_err(|_| "The body is no JSON.")? };
        if !given.is_object() {
            return Err("The body has to be a JSON object.".into());
        }
        let (said, answer) = mpsc::channel();
        let sent = self.desk.send(Job { app: app.into(), tool: tool.into(), given, said }).is_ok();
        answer.recv().ok().filter(|_| sent).unwrap_or_else(|| Err("Aleph is closing.".into()))
    }
}
