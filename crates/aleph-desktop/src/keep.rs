//! Keeping a web page: its article read into rows, and a copy of it in one
//! file that runs nothing. After Aleph's `keep-page.ts`, which reads the page
//! as a browser drew it. Here it is read as its site sends it: what its own
//! scripts would add isn't in it, and neither are the pop-ups they draw.

use crate::app::Aleph;
use crate::web::{Got, agent, fetch, named};
use aleph_core::kept::{Article, Keep};
use dom_smoothie::Readability;
use dom_smoothie::dom_query::{Document, NodeRef};
use eframe::egui;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use url::Url;

const PAGE: u64 = 20_000_000;
/// The most a stylesheet or a picture of the copy may weigh.
const PART: u64 = 25_000_000;
const AT_ONCE: usize = 6;
/// The copy's first line of defense: nothing in it runs, from any address.
const POLICY: &str = "script-src 'none'; object-src 'none'; frame-src 'none'; worker-src 'none'";
const GONE: &str = r#"script, noscript, base, iframe, frame, frameset, object, embed, applet, portal, picture > source, meta[http-equiv="refresh" i], meta[http-equiv="content-security-policy" i]"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub article: bool,
    pub copy: bool,
    /// Its address sent to the Wayback Machine, which keeps it for anyone.
    pub archive: bool,
}

struct Kept {
    keep: Keep,
    html: Option<String>,
    failed: Vec<String>,
    /// The folder it was asked from.
    dir: std::path::PathBuf,
}

pub struct Keeping {
    to: Sender<Kept>,
    from: Receiver<Kept>,
    busy: usize,
}

impl Default for Keeping {
    fn default() -> Self {
        let (to, from) = channel();
        Self { to, from, busy: 0 }
    }
}

/// The article of a page: Readability's, its headings by level and the rest paragraphs.
pub fn read_article(html: &str, url: &str) -> Article {
    fn text(n: &NodeRef) -> String {
        n.text().split_whitespace().collect::<Vec<_>>().join(" ")
    }
    fn walk(n: &NodeRef, out: &mut Vec<(u8, String)>) {
        for child in n.element_children() {
            let tag = child.node_name().unwrap_or_default().to_lowercase();
            let level = match tag.as_bytes() {
                [b'h', d @ b'1'..=b'6'] => Some(d - b'0'),
                _ if ["p", "li", "blockquote", "pre", "figcaption", "dd", "dt"].contains(&tag.as_str()) => Some(0),
                _ => None,
            };
            match level {
                Some(l) => out.extend(Some((l, text(&child))).filter(|b| !b.1.is_empty())),
                None => walk(&child, out),
            }
        }
    }
    let named = |t: &str| Some(t.trim().to_string()).filter(|t| !t.is_empty());
    let own = || Document::from(html).select("title").first().text().split_whitespace().collect::<Vec<_>>().join(" ");
    let read = Readability::new(html, Some(url), None).and_then(|mut r| r.parse());
    match read {
        Ok(a) => {
            let mut blocks = vec![];
            walk(&Document::fragment(a.content).root(), &mut blocks);
            Article { title: named(&a.title).or_else(|| named(&own())).unwrap_or_else(|| url.into()), blocks }
        }
        Err(_) => Article { title: named(&own()).unwrap_or_else(|| url.into()), blocks: vec![] },
    }
}

/// The picture a page would show: its address, or the largest of its set, or the one its script would fill in.
fn chosen(img: &NodeRef) -> Option<String> {
    let has = |name: &str| img.attr(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let largest = |set: String| {
        let size = |c: &str| c.split_whitespace().nth(1).and_then(|s| s.trim_end_matches(['w', 'x']).parse::<f32>().ok()).unwrap_or(1.0);
        let all: Vec<&str> = set.split(", ").map(str::trim).filter(|c| !c.is_empty()).collect();
        all.iter().max_by(|a, b| size(a).total_cmp(&size(b))).and_then(|c| c.split_whitespace().next()).map(str::to_string)
    };
    let src = has("src");
    let stand_in = src.as_ref().is_none_or(|s| s.starts_with("data:"));
    let lazy = || has("data-src").or_else(|| has("data-srcset").and_then(largest)).or_else(|| has("srcset").and_then(largest));
    if stand_in { lazy().or(src) } else { src }
}

/// Reads many addresses, a few at a time, the answers in their order.
fn read_all(all: &[Option<Url>], accept: &str) -> Vec<Option<Got>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<Got>>> = all.iter().map(|_| Default::default()).collect();
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(all.len()) {
            s.spawn(|| {
                let agent = agent(Duration::from_secs(20));
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(url) = all.get(i) else { return };
                    let got = url.as_ref().and_then(|u| fetch(&agent, u, PART, accept).ok());
                    if let Ok(mut to) = out[i].lock() {
                        *to = got;
                    }
                }
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap_or_default()).collect()
}

fn attribute(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;")
}

/// The page as one file: its stylesheets and pictures inside it, and nothing that could run.
pub fn fold(html: &str, page: &Url) -> String {
    use base64::Engine;
    let doc = Document::from(html);
    // Its own base decides what its addresses mean, before it goes.
    let base = doc.select("base[href]").first().attr("href").and_then(|h| page.join(&h).ok()).unwrap_or_else(|| page.clone());
    doc.select(GONE).remove();
    for n in doc.select("*").nodes() {
        for a in n.attrs() {
            let name = a.name.local.to_lowercase();
            let runs = a.value.chars().filter(|c| !c.is_whitespace() && !c.is_control()).take(11).collect::<String>().to_lowercase() == "javascript:";
            if name.starts_with("on") || name == "srcdoc" || runs {
                n.remove_attr(&a.name.local);
            }
        }
    }
    let at = |v: &str| named(v, &base).filter(|u| named(u.as_str(), page).is_some());
    let sheets = doc.select(r#"link[rel~="stylesheet" i]"#);
    let addresses: Vec<Option<Url>> = sheets.nodes().iter().map(|l| l.attr("href").and_then(|h| at(&h))).collect();
    for (link, got) in sheets.nodes().iter().zip(read_all(&addresses, "text/css,*/*;q=0.1")) {
        if let Some(g) = got {
            let media = link.attr("media").map_or(String::new(), |m| format!(" media=\"{}\"", attribute(&m)));
            // A stylesheet's text can't close its own element.
            let css = g.text().replace("</", "<\\/");
            link.before_html(format!("<style{media}>{css}</style>"));
        }
        link.remove_from_parent();
    }
    let images = doc.select("img");
    let sources: Vec<Option<String>> = images.nodes().iter().map(chosen).collect();
    let addresses: Vec<Option<Url>> = sources.iter().map(|s| s.as_ref().filter(|s| !s.starts_with("data:")).and_then(|s| at(s))).collect();
    for (((img, src), url), got) in images.nodes().iter().zip(sources).zip(&addresses).zip(read_all(&addresses, "image/*")) {
        img.remove_attrs(&["src", "srcset", "sizes", "loading", "data-src", "data-srcset"]);
        let own = src.filter(|s| s.to_lowercase().starts_with("data:image/"));
        let inside = got.map(|g| {
            let kind = g.kind.split(';').next().unwrap_or("").trim().to_string();
            let kind = if kind.contains('/') && kind.chars().all(|c| c.is_ascii_alphanumeric() || "/+-._".contains(c)) { kind } else { "application/octet-stream".into() };
            format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&g.bytes))
        });
        // One that can't be read now keeps its address.
        if let Some(s) = own.or(inside).or_else(|| url.as_ref().map(Url::to_string)) {
            img.set_attr("src", &s);
        }
    }
    let head = format!("<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\"><base href=\"{}\">", attribute(base.as_str()));
    doc.select("meta[charset]").remove();
    if let Some(h) = doc.head() {
        h.prepend_html(head);
    }
    format!("<!doctype html>\n{}", doc.html_root().html())
}

/// Asks the Wayback Machine to keep an address; where it did.
fn archive(url: &str) -> Result<String, String> {
    let base = std::env::var("ALEPH_ARCHIVE_URL").unwrap_or_else(|_| "https://web.archive.org".into());
    let r = agent(Duration::from_secs(90)).get(format!("{base}/save/{url}")).call().map_err(|e| e.to_string())?;
    let at = r.headers().get("content-location").and_then(|v| v.to_str().ok());
    Ok(at.and_then(|a| Url::parse(&base).ok()?.join(a).ok()).map_or_else(|| format!("{base}/web/{url}"), |u| u.to_string()))
}

fn keep(url: &str, parts: Parts, dir: std::path::PathBuf) -> Kept {
    let mut out = Kept { keep: Keep { url: url.into(), ..Keep::default() }, html: None, failed: vec![], dir };
    std::thread::scope(|s| {
        let sent = parts.archive.then(|| s.spawn(|| archive(url)));
        if parts.article || parts.copy {
            let page = Url::parse(url).map_err(|e| e.to_string()).and_then(|u| fetch(&agent(Duration::from_secs(30)), &u, PAGE, "text/html,application/xhtml+xml").map(|g| (u, g)));
            match page {
                Ok((at, g)) if g.kind.contains("html") => {
                    let html = g.text();
                    out.keep.article = read_article(&html, url);
                    if !parts.article {
                        out.keep.article.blocks.clear();
                    } else if out.keep.article.blocks.is_empty() {
                        out.failed.push("no article was found in it".into());
                    }
                    if parts.copy {
                        out.html = Some(fold(&html, &at));
                    }
                }
                Ok(_) => out.failed.push("it is no web page".into()),
                Err(e) => out.failed.push(e),
            }
        }
        match sent.map(|h| h.join()) {
            Some(Ok(Ok(at))) => out.keep.archived.push(at),
            Some(Ok(Err(e))) => out.failed.push(format!("the Wayback Machine: {e}")),
            Some(Err(_)) => out.failed.push("the Wayback Machine didn't answer".into()),
            None => {}
        }
    });
    out
}

impl Aleph {
    pub fn keep_page(&mut self, url: &str, parts: Parts, ctx: &egui::Context) {
        let (to, ctx, url, dir) = (self.keeping.to.clone(), ctx.clone(), url.to_string(), self.ws.dir.clone());
        self.keeping.busy += 1;
        self.say("Reading the page…");
        std::thread::spawn(move || {
            let _ = to.send(keep(&url, parts, dir));
            ctx.request_repaint();
        });
    }

    /// Makes the pages read since the last frame.
    pub(crate) fn tick_keep(&mut self) {
        let done: Vec<Kept> = self.keeping.from.try_iter().collect();
        for mut k in done {
            self.keeping.busy -= 1;
            if k.dir != self.ws.dir {
                continue;
            }
            if k.html.is_none() && k.keep.article.blocks.is_empty() && k.keep.archived.is_empty() {
                self.say(&format!("Nothing was kept: {}.", k.failed.join("; ")));
                continue;
            }
            let mut what = vec![];
            if let Some(html) = k.html {
                let name = format!("{}.html", aleph_core::export::file_name(&k.keep.article.title));
                match self.free_asset(&name).and_then(|(path, at)| std::fs::write(at, &html).map(|()| path)) {
                    Ok(path) => {
                        what.push(format!("a copy of {:.1} MB", html.len() as f64 / 1e6));
                        k.keep.copy = Some(path);
                    }
                    Err(e) => k.failed.push(format!("the copy: {e}")),
                }
            }
            let rows = k.keep.article.blocks.len();
            if rows > 0 {
                what.insert(0, format!("{rows} rows"));
            }
            if !k.keep.archived.is_empty() {
                what.push("sent to the Wayback Machine".into());
            }
            let page = self.ws.make_kept_page(&k.keep);
            self.done(None);
            self.refresh();
            let but = if k.failed.is_empty() { String::new() } else { format!(" But {}.", k.failed.join("; ")) };
            self.say(&format!("Kept in the Library: “{}”, {}.{but}", self.ws.title(page), what.join(", ")));
        }
    }
}
