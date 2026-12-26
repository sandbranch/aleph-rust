//! What a web link shows of its page: a card under its row, and its site's
//! icon before its label. Nothing is read from the web until you ask for a
//! link's preview, or have Settings add them. After Aleph's
//! `link-preview.ts`, `site-icons.ts` and `web-read.ts`.

use crate::app::{Aleph, Part, Row};
use crate::emoji;
use crate::theme;
use aleph_core::inline::{Target, pieces};
use eframe::egui::{self, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use fancy_regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::LazyLock;
use std::time::Duration;
use url::Url;

const PAGE: u64 = 1_000_000;
const PICTURE: u64 = 2_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    pub about: String,
    /// The site's own name, or its address.
    pub site: String,
    /// Whether a picture is kept for it.
    pub picture: bool,
}

type Picture = Option<image::RgbaImage>;

enum Said {
    Card(String, Option<(Card, Picture)>),
    Icon(String, Picture),
}

/// The cards shown on this computer and what they say, kept in its data folder.
pub struct Web {
    dir: Option<PathBuf>,
    pub cards: HashMap<String, Card>,
    reading: HashSet<String>,
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    /// The sites' icons as the sign that stands for each in a text.
    icons: HashMap<String, Option<char>>,
    to: Sender<Said>,
    from: Receiver<Said>,
}

impl Default for Web {
    fn default() -> Self {
        let (to, from) = channel();
        Self { dir: None, cards: HashMap::new(), reading: HashSet::new(), pictures: HashMap::new(), icons: HashMap::new(), to, from }
    }
}

/// A link's site: its host, without `www.`.
pub fn site_of(url: &str) -> Option<String> {
    let u = Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = u.host_str()?.to_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

fn is_private(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(a)) => a.is_loopback() || a.is_private() || a.is_link_local() || a.octets()[0] == 0,
        Some(url::Host::Ipv6(a)) => a.is_loopback() || a.is_unspecified() || a.is_unique_local() || a.is_unicast_link_local() || a.to_ipv4_mapped().is_some_and(|a| a.is_loopback() || a.is_private() || a.is_link_local()),
        None => true,
    }
}

/// An address a page names: a web one, and none on this computer or its own network unless the page is there too.
pub(crate) fn named(address: &str, page: &Url) -> Option<Url> {
    let u = page.join(&unescape(address)).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    (!is_private(&u) || u.host() == page.host()).then_some(u)
}

/// What an address answered.
#[derive(Default)]
pub(crate) struct Got {
    pub bytes: Vec<u8>,
    pub kind: String,
}

impl Got {
    /// Its text, in the letters its header, its first bytes or the page itself names.
    pub fn text(&self) -> String {
        static CHARSET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)charset\s*=\s*["']?([\w-]+)"#).expect("a pattern"));
        let says = |s: &str| CHARSET.captures(s).ok().flatten().and_then(|m| encoding_rs::Encoding::for_label(m[1].as_bytes()));
        let start = String::from_utf8_lossy(&self.bytes[..self.bytes.len().min(2048)]);
        let letters = says(&self.kind).or_else(|| if self.kind.contains("html") { says(&start) } else { None }).unwrap_or(encoding_rs::UTF_8);
        letters.decode(&self.bytes).0.into_owned()
    }
}

pub(crate) fn agent(wait: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(wait)).user_agent("Mozilla/5.0 (compatible; link preview)").build().into()
}

pub(crate) fn fetch(agent: &ureq::Agent, url: &Url, limit: u64, accept: &str) -> Result<Got, String> {
    let r = agent.get(url.as_str()).header("Accept", accept).call().map_err(|e| e.to_string())?;
    // A public address can send the asker on to one of its own network.
    let end = ureq::ResponseExt::get_uri(&r).to_string();
    if Url::parse(&end).is_ok_and(|u| is_private(&u)) && !is_private(url) {
        return Err("it leads into this network".into());
    }
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    let mut bytes = vec![];
    r.into_body().into_reader().take(limit + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit { Err("it is too large".into()) } else { Ok(Got { bytes, kind }) }
}

fn unescape(s: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#\d+|#[xX][0-9a-fA-F]+|[a-z]+);").expect("a pattern"));
    CODE.replace_all(s, |m: &fancy_regex::Captures| {
        let (all, name) = (&m[0], &m[1]);
        let code = name.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()));
        match name {
            "quot" => "\"".into(),
            "apos" => "'".into(),
            "lt" => "<".into(),
            "gt" => ">".into(),
            "amp" => "&".into(),
            "nbsp" => " ".into(),
            _ => code.and_then(char::from_u32).map_or(all.to_string(), |c| c.to_string()),
        }
    })
    .into_owned()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?i)\s{name}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)).ok()?;
    let m = re.captures(tag).ok()??;
    m.get(1).or(m.get(2)).or(m.get(3)).map(|v| v.as_str().to_string())
}

fn tags<'a>(html: &'a str, re: &'static LazyLock<Regex>) -> impl Iterator<Item = &'a str> {
    re.find_iter(html).flatten().map(|m| m.as_str())
}

static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<meta\s[^>]*>").expect("a pattern"));
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<link\s[^>]*>").expect("a pattern"));
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<title[^>]*>([^<]*)</title>").expect("a pattern"));
static SIGN_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(sign[ -]?in|log[ -]?in)\b").expect("a pattern"));
static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<input[^>]+type=["']?(password|email)\b"#).expect("a pattern"));

/// What a page says of itself, and the address of its picture.
fn read_page(html: &str, site: &str) -> Option<(Card, Option<String>)> {
    let mut meta: HashMap<String, String> = HashMap::new();
    for tag in tags(html, &META) {
        if let (Some(k), Some(v)) = (attribute(tag, "property").or_else(|| attribute(tag, "name")), attribute(tag, "content")) {
            meta.entry(k.to_lowercase()).or_insert_with(|| unescape(&v).split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    let title = TITLE.captures(html).ok().flatten().map(|m| unescape(&m[1]).split_whitespace().collect::<Vec<_>>().join(" "));
    let first = |names: &[&str]| names.iter().find_map(|n| meta.get(*n).filter(|v| !v.is_empty()).cloned());
    let plain = Card { title: site.into(), site: site.into(), ..Card::default() };
    // A sign-in page standing for the page linked says nothing of it.
    if title.as_ref().is_some_and(|t| SIGN_IN.is_match(t).unwrap_or(false)) && FIELD.is_match(html).unwrap_or(false) {
        return Some((plain, None));
    }
    let cut = |s: String| s.chars().take(300).collect::<String>();
    let title = first(&["og:title", "twitter:title"]).or(title.filter(|t| !t.is_empty())).map(cut);
    let about = first(&["og:description", "twitter:description", "description"]).map(cut);
    if title.is_none() && about.is_none() {
        return None;
    }
    let card = Card { title: title.unwrap_or(plain.title), about: about.unwrap_or_default(), site: first(&["og:site_name"]).unwrap_or(plain.site), picture: false };
    Some((card, first(&["og:image", "twitter:image"])))
}

fn picture(agent: &ureq::Agent, url: &Url, side: u32) -> Picture {
    let bytes = fetch(agent, url, PICTURE, "image/*").ok()?.bytes;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().ok()?;
    // A small file can claim to be a picture of any size.
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(8192), Some(8192), Some(300_000_000));
    reader.limits(limits);
    let i = reader.decode().ok()?;
    Some(if i.width().max(i.height()) > side { i.resize(side, side, image::imageops::FilterType::Triangle) } else { i }.to_rgba8())
}

/// A page's icon links, the one nearest 64 pixels first.
fn icon_links(html: &str, page: &Url) -> Vec<Url> {
    let mut all: Vec<(u32, Url)> = tags(html, &LINK)
        .filter_map(|tag| {
            let rel = attribute(tag, "rel")?.to_lowercase();
            if !rel.split_whitespace().any(|r| r == "icon" || r == "apple-touch-icon") {
                return None;
            }
            let url = named(&attribute(tag, "href")?, page)?;
            let side = attribute(tag, "sizes").and_then(|s| s.split(['x', ' ']).next()?.parse().ok());
            Some((side.unwrap_or(if rel.contains("apple") { 180 } else { 32 }), url))
        })
        .collect();
    all.sort_by_key(|(side, _)| if *side >= 64 { *side } else { 100_000 - side });
    all.into_iter().map(|a| a.1).collect()
}

impl Web {
    fn read(&mut self, url: &str, ctx: &egui::Context) {
        let (Some(site), Ok(at)) = (site_of(url), Url::parse(url)) else { return };
        if !self.reading.insert(url.to_string()) {
            return;
        }
        let icon = !self.icons.contains_key(&site) && self.reading.insert(site.clone());
        let (to, ctx, url) = (self.to.clone(), ctx.clone(), url.to_string());
        std::thread::spawn(move || {
            let agent = agent(Duration::from_secs(8));
            let html = fetch(&agent, &at, PAGE, "text/html,application/xhtml+xml").ok().filter(|p| p.kind.contains("html")).map(|p| p.text());
            let card = html.as_deref().and_then(|h| read_page(h, &site)).map(|(mut card, image)| {
                let p = image.and_then(|i| named(&i, &at)).and_then(|u| picture(&agent, &u, 320));
                card.picture = p.is_some();
                (card, p)
            });
            let _ = to.send(Said::Card(url, card));
            ctx.request_repaint();
            if icon {
                let links = html.as_deref().map(|h| icon_links(h, &at)).unwrap_or_default();
                let i = links.into_iter().take(3).chain(at.join("/favicon.ico")).find_map(|u| picture(&agent, &u, 64));
                let _ = to.send(Said::Icon(site, i));
                ctx.request_repaint();
            }
        });
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        let mut h = <sha2::Sha256 as sha2::Digest>::new();
        sha2::Digest::update(&mut h, name.as_bytes());
        Some(self.dir.as_ref()?.join(format!("{:.24x}.png", sha2::Digest::finalize(h))))
    }

    fn save(&self) {
        let Some(dir) = &self.dir else { return };
        let cards: Map<String, Value> = self.cards.iter().map(|(u, c)| (u.clone(), json!({ "title": c.title, "about": c.about, "site": c.site, "picture": c.picture }))).collect();
        let icons: Vec<&String> = self.icons.iter().filter(|i| i.1.is_some()).map(|i| i.0).collect();
        let (new, at) = (dir.join("links.json.new"), dir.join("links.json"));
        let text = json!({ "cards": cards, "icons": icons }).to_string();
        // Lost, it is read from the web again.
        let _ = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &at));
    }

    fn icon(&mut self, ctx: &egui::Context, site: String, i: Option<image::RgbaImage>) {
        let c = i.map(|i| {
            let c = emoji::own_sign(self.icons.len());
            emoji::give(ctx, c, egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i));
            c
        });
        self.icons.insert(site, c);
    }

    /// The sign of a site's icon, for the texts of its links.
    pub fn sign(&self, url: &str) -> Option<String> {
        if self.icons.is_empty() {
            return None;
        }
        self.icons.get(&site_of(url)?).copied().flatten().map(String::from)
    }

    fn picture(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if !self.pictures.contains_key(url) {
            let read = self.file(url).and_then(|p| image::open(p).ok()).map(|i| load(ctx, &if i.width().max(i.height()) > 1600 { i.thumbnail(1600, 1600) } else { i }.to_rgba8()));
            self.pictures.insert(url.to_string(), read);
        }
        self.pictures.get(url).cloned().flatten()
    }
}

fn load(ctx: &egui::Context, i: &image::RgbaImage) -> egui::TextureHandle {
    ctx.load_texture("link", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i), egui::TextureOptions::LINEAR)
}

/// The web addresses a text links to, each once.
pub fn links(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in pieces(raw) {
        if let Some(Target::Web(u)) = p.link
            && !out.contains(&u)
        {
            out.push(u);
        }
    }
    out
}

impl Aleph {
    /// Reads what was kept of the web, in the program's own data folder.
    pub fn start_web(&mut self, data: &std::path::Path, ctx: &egui::Context) {
        self.map.streets.keep_in(data);
        let dir = data.join("links");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let kept: Value = std::fs::read_to_string(dir.join("links.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.web.dir = Some(dir);
        for (url, c) in kept["cards"].as_object().into_iter().flatten() {
            let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
            self.web.cards.insert(url.clone(), Card { title: s("title"), about: s("about"), site: s("site"), picture: c["picture"] == true });
        }
        for site in kept["icons"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(i) = self.web.file(site).and_then(|p| image::open(p).ok()) {
                self.web.icon(ctx, site.to_string(), Some(i.to_rgba8()));
            }
        }
    }

    /// Takes in what was read since the last frame.
    pub fn tick_web(&mut self, ctx: &egui::Context) {
        let said: Vec<Said> = self.web.from.try_iter().collect();
        if said.is_empty() {
            return;
        }
        for s in said {
            match s {
                Said::Card(url, card) => {
                    // Taken off while it was read, it stays off.
                    if !self.web.reading.remove(&url) {
                        continue;
                    }
                    let Some((card, p)) = card else {
                        self.say("That page has nothing to show, or can't be reached.");
                        continue;
                    };
                    if let Some(p) = p {
                        if let Some(at) = self.web.file(&url) {
                            let _ = p.save(at);
                        }
                        self.web.pictures.insert(url.clone(), Some(load(ctx, &p)));
                    }
                    self.web.cards.insert(url, card);
                }
                Said::Icon(site, i) => {
                    self.web.reading.remove(&site);
                    if let (Some(i), Some(at)) = (&i, self.web.file(&site)) {
                        let _ = i.save(at);
                    }
                    self.web.icon(ctx, site, i);
                }
            }
        }
        self.web.save();
    }

    /// Whether a site's previews are wanted as its links land.
    fn previews_wanted(&self, url: &str) -> bool {
        let set = self.ws.settings.get("previews");
        set["on"] == true && site_of(url).is_some_and(|s| set["sites"][&s] != false)
    }

    /// Reads the previews of the links a row gained while it was edited, when Settings adds them.
    pub fn preview_new(&mut self, before: &str, now: &str, ctx: &egui::Context) {
        let had = links(before);
        for url in links(now) {
            if !had.contains(&url) && !self.web.cards.contains_key(&url) && self.previews_wanted(&url) {
                self.web.read(&url, ctx);
            }
        }
    }

    /// Shows the previews of a row's links, or takes them off.
    pub fn toggle_previews(&mut self, r: &Row, ctx: &egui::Context) {
        let all = links(&self.ws.block(r.node).content);
        if self.has_preview(r) {
            all.iter().for_each(|u| self.drop_card(u));
            self.web.save();
        } else {
            all.iter().for_each(|u| self.web.read(u, ctx));
        }
    }

    pub fn has_preview(&self, r: &Row) -> bool {
        links(&self.ws.block(r.node).content).iter().any(|u| self.web.cards.contains_key(u) || self.web.reading.contains(u))
    }

    fn drop_card(&mut self, url: &str) {
        self.web.reading.remove(url);
        self.web.pictures.remove(url);
        if self.web.cards.remove(url).is_some()
            && let Some(p) = self.web.file(url)
        {
            // Its picture is this program's own copy.
            let _ = std::fs::remove_file(p);
        }
    }

    /// The cards of a row's links, one under the other. Returns their height.
    pub(crate) fn link_cards(&mut self, ui: &Ui, row: &Row, raw: &str, at: Pos2, room: f32) -> f32 {
        if (self.web.cards.is_empty() && self.web.reading.is_empty()) || !raw.contains("://") {
            return 0.0;
        }
        let t = self.theme.clone();
        let mut y = at.y + 3.0;
        let mut off = None;
        for url in links(raw) {
            if self.web.reading.contains(&url) {
                let r = ui.painter().text(pos2(at.x, y), egui::Align2::LEFT_TOP, "Reading the page…", FontId::proportional(theme::SMALL), t.faint);
                y = r.bottom() + 5.0;
                continue;
            }
            let Some(card) = self.web.cards.get(&url).cloned() else { continue };
            let rect = Rect::from_min_size(pos2(at.x, y), vec2(room.min(520.0), 84.0));
            let r = ui.interact(rect, Id::new(("link card", row.uid, &url)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, format!("Preview of {}", card.title)));
            ui.painter().rect(rect, 8.0, if r.hovered() { t.hover } else { t.surface }, Stroke::new(1.0, t.rule), StrokeKind::Inside);
            let mut left = rect.left() + 12.0;
            if card.picture
                && let Some(p) = self.web.picture(ui.ctx(), &url)
            {
                let band = Rect::from_min_size(rect.min + Vec2::splat(1.0), vec2(118.0, rect.height() - 2.0));
                let s = p.size_vec2();
                let k = (band.width() / s.x).max(band.height() / s.y);
                let uv = Rect::from_center_size(pos2(0.5, 0.5), band.size() / (s * k));
                egui::Image::new(&p).uv(uv).corner_radius(egui::CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 }).paint_at(ui, band);
                left = band.right() + 12.0;
            }
            let wide = rect.right() - 30.0 - left;
            let mut ty = rect.top() + 9.0;
            for (text, font, ink) in [(card.title.clone(), theme::semibold(13.5), t.ink), (card.about.clone(), FontId::proportional(12.5), t.muted), (self.web.sign(&url).map_or(card.site.clone(), |i| format!("{i} {}", card.site)), FontId::proportional(12.0), t.faint)] {
                if text.is_empty() {
                    continue;
                }
                let g = emoji::Label::new(ui.painter(), &text, font, ink, wide);
                g.paint(ui.painter(), pos2(left, ty));
                ty += 22.0;
            }
            let c = pos2(rect.right() - 15.0, rect.top() + 15.0);
            let x = ui.interact(Rect::from_center_size(c, Vec2::splat(20.0)), Id::new(("card off", row.uid, &url)), Sense::click());
            x.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Take the preview off"));
            let s = Stroke::new(1.2, if x.hovered() { t.ink } else { t.faint });
            ui.painter().line_segment([c - Vec2::splat(3.5), c + Vec2::splat(3.5)], s);
            ui.painter().line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s);
            if x.clicked() {
                off = Some(url);
            } else if r.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
            }
            y = rect.bottom() + 5.0;
        }
        if let Some(url) = off {
            self.drop_card(&url);
            self.web.save();
        }
        if y > at.y + 3.0 { y - at.y } else { 0.0 }
    }

    /// The row's text before the edit, to see which links are new when it ends.
    pub(crate) fn text_now(&self, node: aleph_core::Key, part: Part) -> String {
        if part == Part::Text { self.ws.block(node).content.clone() } else { String::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_says_its_title_and_no_more_than_it_may() {
        let html = r#"<title>Tides &amp; boats</title><meta property="og:description" content="High &#39;water&#39;&#x21;"><meta content='/a.png' property='og:image'>"#;
        let (card, image) = read_page(html, "tide.example").unwrap();
        assert_eq!((card.title.as_str(), card.about.as_str(), card.site.as_str(), image.as_deref()), ("Tides & boats", "High 'water'!", "tide.example", Some("/a.png")));
        let (card, _) = read_page("<title>Sign in</title><input type=password>", "x.example").unwrap();
        assert_eq!(card.title, "x.example");
        assert!(read_page("<p>nothing", "x.example").is_none());
        let page = Url::parse("https://a.example/x/").unwrap();
        assert_eq!(named("../i.png", &page).unwrap().as_str(), "https://a.example/i.png");
        for bad in ["file:///etc/passwd", "http://127.0.0.1/a", "http://192.168.1.1/", "http://localhost/", "http://[::1]/", "http://[::ffff:10.0.0.1]/", "http://169.254.169.254/latest"] {
            assert!(named(bad, &page).is_none(), "{bad}");
        }
        let icons = icon_links(r#"<link rel="icon" href="/s.png" sizes="16x16"><link rel="apple-touch-icon" href="/b.png"><link rel='stylesheet' href='c.css'>"#, &page);
        assert_eq!(icons.iter().map(Url::path).collect::<Vec<_>>(), ["/b.png", "/s.png"]);
    }
}
