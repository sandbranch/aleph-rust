//! Emoji in their colors. egui draws letters in one ink, so an emoji in a text
//! is laid out unseen and its picture, from the font the system draws them
//! with, is painted over its place. Where that font holds no pictures
//! (Windows), egui's own plain signs stand.

use eframe::egui::text::{LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{self, Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Vec2, pos2, vec2};
use harfrust::{FontRef, ShaperData, UnicodeBuffer};
use memmap2::Mmap;
use skrifa::MetadataProvider;
use skrifa::bitmap::BitmapData;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn places() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["/System/Library/Fonts/Apple Color Emoji.ttc", "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"].map(PathBuf::from).into();
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/fonts"));
    let mut dirs: Vec<PathBuf> = ["/usr/share/fonts", "/usr/local/share/fonts", "/run/current-system/sw/share/X11/fonts"].map(PathBuf::from).into_iter().chain(home).collect();
    if out.iter().any(|p| p.exists()) {
        return out;
    }
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(p);
            } else if e.file_name().to_string_lossy().starts_with("NotoColorEmoji") {
                out.push(p);
            }
        }
    }
    out
}

/// The system's emoji, when they are pictures.
fn font() -> Option<FontRef<'static>> {
    static FONT: OnceLock<Option<Mmap>> = OnceLock::new();
    let map = FONT.get_or_init(|| {
        places().into_iter().find_map(|p| {
            let file = std::fs::File::open(p).ok()?;
            // SAFETY: a system's font is replaced as a whole file, never changed in place.
            let map = unsafe { Mmap::map(&file).ok()? };
            let has = FontRef::from_index(&map, 0).ok()?.bitmap_strikes().iter().next().is_some();
            has.then_some(map)
        })
    });
    FontRef::from_index(map.as_ref()?, 0).ok()
}

/// Whether it can be drawn here: the system's font may be older than the emoji.
pub fn is_drawn(emoji: &str) -> bool {
    font().is_none_or(|f| emoji.chars().next().is_some_and(|c| f.charmap().map(c).is_some()))
}

fn picture(emoji: &str) -> Option<egui::ColorImage> {
    let font = font()?;
    let data = ShaperData::new(&font);
    let mut text = UnicodeBuffer::new();
    text.push_str(emoji);
    text.guess_segment_properties();
    let shaped = data.shaper(&font).build().shape(text, &[]);
    let glyph = skrifa::GlyphId::new(shaped.glyph_infos().first().filter(|g| g.glyph_id != 0)?.glyph_id);
    let strikes = font.bitmap_strikes();
    // The smallest that is sharp in a title on a fine screen, else the largest.
    let mut all: Vec<_> = strikes.iter().collect();
    all.sort_by(|a, b| a.ppem().total_cmp(&b.ppem()));
    let strike = all.iter().find(|s| s.ppem() >= 64.0 && s.get(glyph).is_some()).or(all.last())?;
    let BitmapData::Png(png) = strike.get(glyph)?.data else { return None };
    let i = image::load_from_memory(png).ok()?;
    let i = if i.width().max(i.height()) > 72 { i.resize(72, 72, image::imageops::FilterType::Triangle) } else { i }.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
}

/// The pictures read so far; it lives with the window.
#[derive(Clone, Default)]
struct Read(Arc<egui::mutex::Mutex<HashMap<String, Option<egui::TextureHandle>>>>);

fn texture(ctx: &egui::Context, emoji: &str) -> Option<egui::TextureHandle> {
    let read = ctx.data_mut(|d| d.get_temp_mut_or_default::<Read>(egui::Id::NULL).clone());
    if let Some(known) = read.0.lock().get(emoji) {
        return known.clone();
    }
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    let new = picture(emoji).map(|i| ctx.load_texture(emoji, i, options));
    read.0.lock().insert(emoji.to_string(), new.clone());
    new
}

/// Signs from before emoji that show as pictures with nothing after them.
fn is_old(c: char) -> bool {
    matches!(c, '\u{231a}' | '\u{231b}' | '\u{23e9}'..='\u{23ec}' | '\u{23f0}' | '\u{23f3}' | '\u{25fd}' | '\u{25fe}' | '\u{2614}' | '\u{2615}' | '\u{2648}'..='\u{2653}' | '\u{267f}' | '\u{2693}' | '\u{26a1}' | '\u{26aa}' | '\u{26ab}' | '\u{26bd}' | '\u{26be}' | '\u{26c4}' | '\u{26c5}' | '\u{26ce}' | '\u{26d4}' | '\u{26ea}' | '\u{26f2}' | '\u{26f3}' | '\u{26f5}' | '\u{26fa}' | '\u{26fd}' | '\u{2705}' | '\u{270a}' | '\u{270b}' | '\u{2728}' | '\u{274c}' | '\u{274e}' | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2795}'..='\u{2797}' | '\u{27b0}' | '\u{27bf}' | '\u{2b1b}' | '\u{2b1c}' | '\u{2b50}' | '\u{2b55}')
}

const JOINER: char = '\u{200d}';
const AS_PICTURE: char = '\u{fe0f}';

fn is_flag(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// The first of the signs that stand for this window's own small pictures: private ones, which no text holds.
const OWN: u32 = 0xf_0000;

pub fn own_sign(n: usize) -> char {
    char::from_u32(OWN + n as u32 % 0xfff0).unwrap_or(' ')
}

fn is_own(c: char) -> bool {
    (OWN..OWN + 0xfff0).contains(&(c as u32))
}

/// Gives a sign its picture.
pub fn give(ctx: &egui::Context, sign: char, i: egui::ColorImage) {
    let read = ctx.data_mut(|d| d.get_temp_mut_or_default::<Read>(egui::Id::NULL).clone());
    let t = ctx.load_texture("sign", i, egui::TextureOptions::LINEAR);
    read.0.lock().insert(sign.to_string(), Some(t));
}

/// The emoji in a text: where each begins, in characters, and how many it is.
pub fn found(text: &str) -> Vec<(usize, usize)> {
    if text.is_ascii() {
        return vec![];
    }
    let c: Vec<char> = text.chars().collect();
    let next = |i: usize| c.get(i).copied().unwrap_or(' ');
    let (mut out, mut i) = (vec![], 0);
    while i < c.len() {
        let from = i;
        let key = matches!(c[i], '0'..='9' | '#' | '*') && next(i + 1) == AS_PICTURE && next(i + 2) == '\u{20e3}';
        let wide = ('\u{1f000}'..'\u{1fb00}').contains(&c[i]) && !('\u{1f3fb}'..='\u{1f3ff}').contains(&c[i]);
        if is_own(c[i]) {
            out.push((i, 1));
            i += 1;
            continue;
        }
        if !(key || wide || is_old(c[i]) || (next(i + 1) == AS_PICTURE && c[i] > '\u{a0}')) {
            i += 1;
            continue;
        }
        i += if is_flag(c[i]) && is_flag(next(i + 1)) { 2 } else { 1 };
        // What belongs to it: a skin, the picture's mark, a keycap, a flag's tags, and one joined to it.
        loop {
            match next(i) {
                AS_PICTURE | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}' => i += 1,
                JOINER if i + 1 < c.len() => i += 2,
                _ => break,
            }
        }
        out.push((from, i - from));
    }
    out
}

/// The emoji of a text laid out, by the character each begins at.
pub type Marks = Vec<(usize, String)>;

/// Makes a job's emoji unseen, and says where they are.
pub fn hide(job: &mut LayoutJob) -> Marks {
    let mut all = found(&job.text);
    if !all.is_empty() && font().is_none() {
        let c: Vec<char> = job.text.chars().collect();
        all.retain(|(i, _)| is_own(c[*i]));
    }
    if all.is_empty() {
        return vec![];
    }
    let mut starts: Vec<usize> = job.text.char_indices().map(|c| c.0).collect();
    starts.push(job.text.len());
    let mut marks = vec![];
    for (i, n) in all {
        let (from, to) = (starts[i], starts[i + n]);
        marks.push((i, job.text[from..to].to_string()));
        let old = std::mem::take(&mut job.sections);
        for s in old {
            let (a, b): (usize, usize) = (s.byte_range.start.into(), s.byte_range.end.into());
            let hidden = TextFormat { color: Color32::TRANSPARENT, underline: egui::Stroke::NONE, strikethrough: egui::Stroke::NONE, ..s.format.clone() };
            for (x, y, format) in [(a, b.min(from), &s.format), (a.max(from), b.min(to), &hidden), (a.max(to), b, &s.format)] {
                if x < y {
                    job.sections.push(LayoutSection { leading_space: if x == a { s.leading_space } else { 0.0 }, byte_range: x.into()..y.into(), format: format.clone() });
                }
            }
            if a == b {
                job.sections.push(s);
            }
        }
    }
    marks
}

/// Paints the pictures of a laid out text at their places.
pub fn paint(p: &Painter, galley: &Galley, at: Pos2, size: f32, marks: &Marks) {
    for (i, emoji) in marks {
        let Some(t) = texture(p.ctx(), emoji) else { continue };
        let a = galley.pos_from_cursor(egui::text::CCursor::new(*i));
        let b = galley.pos_from_cursor(egui::text::CCursor::new(*i + emoji.chars().count()));
        let wide = if b.top() == a.top() { (b.left() - a.left()).max(size) } else { size * 1.2 };
        let c = at + vec2(a.left() + wide / 2.0, a.center().y);
        draw(p, &t, c, size * 1.12);
    }
}

fn draw(p: &Painter, t: &egui::TextureHandle, c: Pos2, tall: f32) {
    let s = t.size_vec2();
    let r = Rect::from_center_size(c, s * (tall / s.x.max(s.y)));
    p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// One emoji by itself, its middle at `c`.
pub fn one(p: &Painter, emoji: &str, c: Pos2, tall: f32, ink: Color32) {
    match texture(p.ctx(), emoji) {
        Some(t) => draw(p, &t, c, tall),
        None => {
            p.text(c, Align2::CENTER_CENTER, emoji, FontId::proportional(tall), ink);
        }
    }
}

/// A line of the window's own, cut where it has no room.
pub struct Label {
    pub galley: Arc<Galley>,
    marks: Marks,
    size: f32,
}

impl Label {
    pub fn new(p: &Painter, text: &str, font: FontId, color: Color32, room: f32) -> Self {
        let size = font.size;
        let f = TextFormat { font_id: font, color, ..Default::default() };
        let mut job = LayoutJob::default();
        job.append(text, 0.0, f);
        let mut marks = hide(&mut job);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = p.layout_job(job);
        // One cut away is not drawn.
        let end = galley.rows.iter().map(|r| r.glyphs.len()).sum::<usize>();
        marks.retain(|(i, _)| *i < end);
        Self { galley, marks, size }
    }

    pub fn size(&self) -> Vec2 {
        self.galley.size()
    }

    pub fn paint(self, p: &Painter, at: Pos2) {
        p.galley(at, self.galley.clone(), Color32::PLACEHOLDER);
        paint(p, &self.galley, at, self.size, &self.marks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_are_found_whole() {
        assert_eq!(found("a boat ⛵ and 👩‍🚀, ☎️ 1️⃣ 🇵🇹🇸🇪 👍🏽 12 ™ ✔"), [(7, 1), (13, 3), (18, 2), (21, 3), (25, 2), (27, 2), (30, 2)]);
        assert_eq!(found("Tomás, no emoji"), []);
    }

    #[test]
    fn a_joined_emoji_is_one_picture() {
        if font().is_none() {
            return;
        }
        let of = |e: &str| picture(e).unwrap_or_else(|| panic!("{e}")).pixels;
        assert!(["🧭", "☎️", "🇵🇹", "1️⃣", "👩‍🚀"].iter().all(|e| of(e).iter().any(|p| p.a() > 200)));
        assert!(of("👩‍🚀") != of("👩") && of("🇵🇹") != of("🇸🇪"));
    }
}
