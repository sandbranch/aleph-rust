//! Letters the fonts in the program don't have, as of Japanese or Arabic: the
//! system's own fonts are looked through for them, once there is one to show.
//! A font found is mapped from its file, so only what is drawn takes memory.

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily, VariationCoords};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use memmap2::Mmap;
use skrifa::{FontRef, MetadataProvider, Tag, attribute::Style, string::StringId};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// A face of a file that has some of the letters.
struct Face {
    file: PathBuf,
    index: u32,
    #[cfg(test)]
    name: String,
    has: Vec<bool>,
    worth: i32,
    weight_varies: bool,
}

#[derive(Default)]
pub struct Letters {
    seen: HashSet<char>,
    missing: BTreeSet<char>,
    /// How many of them the last look was for.
    asked: usize,
    given: HashSet<String>,
    found: Arc<Mutex<Vec<FontInsert>>>,
}

/// What egui has with the program's own fonts.
fn known(c: char) -> bool {
    static FONTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let own: &[u8] = include_bytes!("../assets/fonts/Geist-Regular.ttf");
        FontDefinitions::default().font_data.values().map(|f| f.font.to_vec()).chain([own.to_vec()]).collect()
    });
    fonts.iter().any(|f| FontRef::from_index(f, 0).is_ok_and(|f| f.charmap().map(c).is_some()))
}

/// Emoji are painted from a font of their own, and marks that only steer others show nothing.
fn is_no_letter(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e000}'..='\u{f8ff}' | '\u{1f000}'..='\u{1faff}' | '\u{e0000}'..)
}

fn folders() -> Vec<PathBuf> {
    let home = |var: &str, rest: &str| std::env::var_os(var).map(|h| PathBuf::from(h).join(rest));
    let all: Vec<Option<PathBuf>> = if cfg!(windows) {
        vec![home("WINDIR", "Fonts"), home("LOCALAPPDATA", "Microsoft/Windows/Fonts")]
    } else if cfg!(target_os = "macos") {
        vec![Some("/System/Library/Fonts".into()), Some("/Library/Fonts".into()), home("HOME", "Library/Fonts")]
    } else {
        vec![Some("/usr/share/fonts".into()), Some("/usr/local/share/fonts".into()), Some("/run/current-system/sw/share/X11/fonts".into()), home("HOME", ".local/share/fonts"), home("HOME", ".fonts")]
    };
    all.into_iter().flatten().collect()
}

fn files() -> Vec<PathBuf> {
    let mut dirs = folders();
    let mut out = vec![];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| ["ttf", "otf", "ttc", "otc"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn map(file: &PathBuf) -> Option<Mmap> {
    let file = std::fs::File::open(file).ok()?;
    // SAFETY: a system's font is replaced as a whole file, never changed in place.
    unsafe { Mmap::map(&file).ok() }
}

/// How well a face goes with the others: upright, of a regular weight, with no
/// serifs, and of the Han forms the text is most likely in.
fn worth(name: &str, weight: f32, varies: bool, upright: bool, wanted: &[char]) -> i32 {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let mut out = 0;
    out -= if varies { 0 } else { ((weight - 400.0).abs() / 10.0) as i32 };
    out -= if upright { 0 } else { 200 };
    out += if has(&["Sans", "Gothic", "PingFang", "Hiragino", "YaHei", "Meiryo", "Segoe", "Nirmala", "Leelawadee", "Ebrima", "Gadugi", "Tahoma", "Geeza"]) { 60 } else { 0 };
    out -= if has(&["Serif", "Mono", "Condensed", "Display", "Nastaliq", "Kufi", "Slanted", "Looped", "UI"]) { 40 } else { 0 };
    out += if has(&["Noto"]) { 20 } else { 0 };
    let any = |from: char, to: char| wanted.iter().any(|c| (from..=to).contains(c));
    let tongue: &[&str] = if any('\u{3040}', '\u{30ff}') {
        &["JP", "Hiragino", "Yu Gothic", "Meiryo"]
    } else if any('\u{ac00}', '\u{d7a3}') || any('\u{1100}', '\u{11ff}') {
        &["KR", "Apple SD", "Malgun"]
    } else {
        &["SC", "YaHei"]
    };
    out + if has(tongue) { 30 } else { 0 }
}

/// The letters of one font, roughly: the Chinese, Japanese and Korean ones, or a block of 256.
fn script(c: char) -> u32 {
    match c {
        '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}' => 0,
        c => 1 + (u32::from(c) >> 8),
    }
}

/// Faces of the system that have what can be had of these letters, few of them.
fn look(wanted: &[char]) -> Vec<Face> {
    let mut faces = vec![];
    for file in files() {
        let Some(bytes) = map(&file) else { continue };
        for index in 0..32 {
            let Ok(f) = FontRef::from_index(&bytes, index) else { break };
            let letters = f.charmap();
            let has: Vec<bool> = wanted.iter().map(|c| letters.map(*c).is_some_and(|g| g.to_u32() != 0)).collect();
            // A font of pictures is no use for text.
            if has.contains(&true) && f.outline_glyphs().iter().next().is_some() {
                let name = f.localized_strings(StringId::FULL_NAME).english_or_first().map(|n| n.to_string()).unwrap_or_default();
                let (a, varies) = (f.attributes(), f.axes().iter().any(|a| a.tag() == Tag::new(b"wght")));
                let worth = worth(&name, a.weight.value(), varies, a.style == Style::Normal, wanted);
                faces.push(Face {
                    file: file.clone(),
                    index,
                    #[cfg(test)]
                    name,
                    has,
                    worth,
                    weight_varies: varies,
                });
            }
        }
    }
    let mut left = vec![true; wanted.len()];
    let mut out = vec![];
    let mut scripts: Vec<u32> = wanted.iter().map(|c| script(*c)).collect();
    scripts.sort_unstable();
    scripts.dedup();
    // A script at a time: a font of its own is better made than one of every script.
    while let Some(now) = scripts.pop() {
        let new = |f: &Face| f.has.iter().zip(&left).zip(wanted).filter(|((h, l), c)| **h && **l && script(**c) == now).count();
        // One that has nearly all is taken for its looks before one that has them all.
        let most = faces.iter().map(new).max().unwrap_or(0);
        if most == 0 || out.len() == 12 {
            continue;
        }
        let near: Vec<usize> = (0..faces.len()).filter(|i| new(&faces[*i]) * 10 >= most * 9).collect();
        let Some(best) = near.into_iter().max_by_key(|i| (faces[*i].worth, new(&faces[*i]), std::cmp::Reverse(*i))) else { break };
        let f = faces.swap_remove(best);
        f.has.iter().zip(&mut left).filter(|(h, _)| **h).for_each(|(_, l)| *l = false);
        out.push(f);
        // Another may have the rest of it.
        scripts.push(now);
    }
    out
}

impl Face {
    fn insert(self) -> Option<FontInsert> {
        // It is drawn from until the program ends.
        let bytes: &'static Mmap = Box::leak(Box::new(map(&self.file)?));
        let mut data = FontData::from_static(bytes);
        data.index = self.index;
        if self.weight_varies {
            data.tweak.coords = VariationCoords::new([(b"wght", 400.0)]);
        }
        let families = [FontFamily::Proportional, FontFamily::Monospace, FontFamily::Name("semibold".into()), FontFamily::Name("italic".into()), FontFamily::Name("title".into())];
        let families = families.into_iter().map(|family| InsertFontFamily { family, priority: FontPriority::Lowest }).collect();
        Some(FontInsert { name: format!("{} {}", self.file.display(), self.index), data, families })
    }
}

impl Letters {
    /// Takes note of the letters of a text that is, or will be, shown.
    pub fn read(&mut self, text: &str) {
        if text.is_ascii() {
            return;
        }
        for c in text.chars().filter(|c| !c.is_ascii()) {
            if self.seen.insert(c) && !is_no_letter(c) && !known(c) {
                self.missing.insert(c);
            }
        }
    }

    /// Looks for a font when there are new letters without one, and puts one found to use.
    pub fn settle(&mut self, ctx: &egui::Context) {
        if let Ok(mut found) = self.found.try_lock() {
            for f in found.drain(..) {
                if self.given.insert(f.name.clone()) {
                    ctx.add_font(f);
                }
            }
        }
        if self.missing.len() > self.asked {
            self.asked = self.missing.len();
            let wanted: Vec<char> = self.missing.iter().copied().collect();
            let (found, ctx) = (self.found.clone(), ctx.clone());
            std::thread::spawn(move || {
                let new: Vec<FontInsert> = look(&wanted).into_iter().filter_map(Face::insert).collect();
                if let Ok(mut f) = found.lock() {
                    f.extend(new);
                }
                ctx.request_repaint();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_letters_with_no_font_are_missing() {
        let mut l = Letters::default();
        l.read("São Paulo, naïve, Łódź, Ελλάδα, Привет, 5 \u{2192} 6, \u{1f600}\u{fe0f}");
        assert!(l.missing.is_empty(), "{:?}", l.missing);
        l.read("日本 and 日");
        assert_eq!(l.missing.iter().collect::<String>(), "日本");
    }

    #[test]
    fn a_plain_face_of_the_texts_language_is_taken() {
        let of = |name: &str, weight: f32, text: &str| worth(name, weight, false, true, &text.chars().collect::<Vec<_>>());
        assert!(of("Noto Sans CJK JP", 400.0, "日本のノート") > of("Noto Sans CJK SC", 400.0, "日本のノート"));
        assert!(of("Noto Sans CJK SC", 400.0, "中文") > of("Noto Sans CJK JP", 400.0, "中文"));
        assert!(of("Noto Sans Arabic", 400.0, "عربي") > of("Noto Sans Arabic Bold", 700.0, "عربي"));
        assert!(of("Noto Sans Arabic", 400.0, "عربي") > of("Noto Naskh Arabic", 400.0, "عربي"));
    }

    /// Prints what is found on the computer it runs on, and how long that takes.
    #[test]
    #[ignore = "it depends on the computer's fonts"]
    fn what_is_found_here() {
        for text in ["日本語のノート", "中文笔记", "한국어 노트", "العربية", "עברית", "हिन्दी", "ไทย", "ქართული", "አማርኛ", "日本語 العربية ไทย"] {
            let at = std::time::Instant::now();
            let wanted: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
            let got = look(&wanted);
            println!("{text}: {:?} in {:?}", got.iter().map(|f| &f.name).collect::<Vec<_>>(), at.elapsed());
        }
    }
}
