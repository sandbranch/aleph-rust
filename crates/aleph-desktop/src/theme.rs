//! Aleph's look: the numbers of `packages/desktop/src/styles/tokens.css`.

use aleph_core::settings::Colors;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub const BODY: f32 = 15.0;
pub const LEADING: f32 = 22.5;
pub const SMALL: f32 = 12.0;

/// Linear red, green and blue, outside 0 to 1 where the screen has no such color.
fn linear(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

fn oklch(l: f32, c: f32, h: f32) -> Color32 {
    let [r, g, b] = linear(l, c, h).map(|x| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    });
    Color32::from_rgb(r, g, b)
}

fn oklab(c: Color32) -> [f32; 3] {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

// --- the colors a person can choose, by the rules of Aleph's `appearance-color.ts` ----

const LIGHT_DEPTH: f32 = 0.075;
const DARK_DEPTH: f32 = 0.05;

/// A gray of the chrome: its lightness and tint in light and in dark, moved as the settings say.
pub fn chrome(dark: bool, light_l: f32, light_c: f32, dark_l: f32, dark_c: f32, s: Colors) -> Color32 {
    let m = s.chrome_sat / Colors::default().chrome_sat;
    if dark { oklch(dark_l - s.chrome_depth * DARK_DEPTH, m * dark_c, s.chrome_hue) } else { oklch(light_l - s.chrome_depth * LIGHT_DEPTH, m * light_c, s.chrome_hue) }
}

fn shows(l: f32, c: f32, h: f32) -> bool {
    linear(l, c, h).iter().all(|v| (-1e-5..=1.0 + 1e-5).contains(v))
}

fn luminance(l: f32, c: f32, h: f32) -> f32 {
    let [r, g, b] = linear(l, c, h).map(|v| v.clamp(0.0, 1.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Where the accent was designed to stand in a theme, and what it must be told from.
struct Stand {
    l: f32,
    scale: f32,
    turn: f32,
    /// The luminance of a label on it.
    on: f32,
    link: (f32, f32),
    pages: [f32; 4],
    more: [f32; 3],
}

const LIGHT: Stand = Stand { l: 0.475, scale: 1.0, turn: 0.0, on: 1.0, link: (-0.0586, 0.895), pages: [0.977 - LIGHT_DEPTH, 1.0 - LIGHT_DEPTH, 0.9596 - LIGHT_DEPTH, 0.9569 - LIGHT_DEPTH], more: [0.9339 - LIGHT_DEPTH, 0.9514, 0.9218] };
const DARK: Stand = Stand { l: 0.7008, scale: 0.749, turn: 6.0, on: 0.0075, link: (0.0589, 0.6 / 0.749), pages: [0.1924, 0.2285, 0.1743, 0.2632], more: [0.2968, 0.2693, 0.3057] };

impl Stand {
    /// Whether an accent can be read on every gray, and a label on it.
    fn holds(&self, l: f32, c: f32, h: f32) -> bool {
        let gray = |g: &f32| g * g * g;
        let lum = luminance(l, c, h);
        shows(l, c, h) && ratio(lum, self.on) >= 4.6 && self.pages.iter().chain(&self.more).all(|g| ratio(lum, gray(g)) >= 3.1) && {
            let link = luminance(l + self.link.0, c * self.link.1, h);
            self.pages.iter().all(|g| ratio(link, gray(g)) >= 4.6)
        }
    }

    /// The most color this hue has at any lightness that holds.
    fn ceiling(&self, h: f32) -> f32 {
        let mut best = 0.0;
        for i in 0..=268 {
            let l = 0.3 + 0.0025 * i as f32;
            let (mut lo, mut hi) = (0.0f32, 0.5f32);
            for _ in 0..16 {
                let mid = f32::midpoint(lo, hi);
                if shows(l, mid, h) { lo = mid } else { hi = mid }
            }
            let mut c = lo * 0.995;
            while c > best && !self.holds(l, c, h) {
                c -= 0.004;
            }
            best = c.max(best);
        }
        best
    }

    /// The lightness nearest the designed one that holds.
    fn lightness(&self, c: f32, h: f32) -> f32 {
        let near = (0..=280).map(|i| 0.0025 * i as f32).find_map(|d| [self.l - d, self.l + d].into_iter().find(|l| (0.3..=0.97).contains(l) && self.holds(*l, c, h)));
        near.unwrap_or(self.l)
    }
}

thread_local! {
    /// The ceilings by quarter degrees: a strip asks for every hue at each frame.
    static CEILINGS: std::cell::RefCell<std::collections::HashMap<i32, f32>> = Default::default();
}

/// The accent in a theme, as lightness, chroma and hue.
fn accent_parts(dark: bool, s: Colors) -> (f32, f32, f32) {
    let q = (s.accent_hue * 4.0).round() as i32;
    let most = CEILINGS.with_borrow_mut(|all| *all.entry(q).or_insert_with(|| LIGHT.ceiling(q as f32 / 4.0).min(DARK.ceiling(q as f32 / 4.0 + DARK.turn) / DARK.scale)));
    // Never so gray that it could be the muted ink.
    let ink = (0.0309 + (0.03f32.powi(2) - (0.475f32 - 0.4622).powi(2)).sqrt()).max((0.029 + (0.03f32.powi(2) - (0.7008f32 - 0.7106).powi(2)).sqrt()) / DARK.scale);
    let least = ink.min(most - 0.02).max(0.05);
    let at = if dark { &DARK } else { &LIGHT };
    let (c, h) = ((least + s.accent_sat * (most - least)) * at.scale, s.accent_hue + at.turn);
    (at.lightness(c, h), c, h)
}

pub fn accent(dark: bool, s: Colors) -> Color32 {
    let (l, c, h) = accent_parts(dark, s);
    oklch(l, c, h)
}

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub surface: Color32,
    /// The sidebar's ground, darker than the page's in the dark.
    pub side: Color32,
    pub sunken: Color32,
    pub hover: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub ghost: Color32,
    pub rule: Color32,
    pub rule_strong: Color32,
    pub danger: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_on: Color32,
    pub selection: Color32,
    pub highlight: Color32,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        Self::with(dark, Colors::default())
    }

    pub fn with(dark: bool, s: Colors) -> Self {
        let h = s.chrome_hue;
        let pick = |l: Color32, d: Color32| if dark { d } else { l };
        let gray = |l, lc, d, dc| chrome(dark, l, lc, d, dc, s);
        let drop = s.chrome_depth * LIGHT_DEPTH;
        let accent = accent(dark, s);
        Self {
            dark,
            surface: gray(1.0, s.chrome_depth * 0.0075, 0.2285, 0.0136),
            side: gray(1.0, s.chrome_depth * 0.0075, 0.205, 0.0065),
            sunken: gray(0.9596, 0.0067, 0.1743, 0.0105),
            hover: gray(0.9569, 0.008, 0.2632, 0.0168),
            ink: pick(oklch(0.2029, 0.016, h), oklch(0.9366, 0.0121, h)),
            muted: pick(oklch(0.4622, 0.0309, h), oklch(0.7106, 0.029, h)),
            faint: pick(oklch(0.6488 - drop, 0.0312, h), oklch(0.5398, 0.0296, h)),
            ghost: pick(oklch(0.7797 - drop, 0.0227, h), oklch(0.436, 0.028, h)),
            rule: gray(0.9245, 0.0121, 0.2923, 0.0182),
            rule_strong: gray(0.87, 0.0178, 0.3566, 0.0225),
            danger: pick(Color32::from_rgb(0xb4, 0x28, 0x3c), Color32::from_rgb(0xf2, 0x78, 0x8a)),
            accent,
            accent_hover: { let (l, c, h) = accent_parts(dark, s); if dark { oklch((l + 0.0589).min(0.97), c * 0.9, h) } else { oklch(l - 0.0586, c * 0.895, h) } },
            accent_on: pick(Color32::WHITE, Color32::from_rgb(0x14, 0x15, 0x1c)),
            selection: accent.gamma_multiply(if dark { 0.38 } else { 0.22 }),
            highlight: pick(oklch(0.92, 0.15, 100.0).gamma_multiply(0.8), oklch(0.8, 0.15, 95.0).gamma_multiply(0.32)),
        }
    }

    /// A tag's ink: its own color, or one its name picks, as Aleph gives a tag with none.
    pub fn tag(&self, name: &str, color: Option<&str>) -> Color32 {
        self.tag_colors(name, color).1
    }

    /// The color a tag is known by, which tints its bullets, and the ink of its words.
    pub fn tag_colors(&self, name: &str, color: Option<&str>) -> (Color32, Color32) {
        // Each in light and in dark: the color, then the ink.
        const TAGS: [(&str, [u32; 4]); 12] = [
            ("purple", [0x6929c4, 0x8a3ffc, 0x6624c0, 0xc586ff]), ("cyan", [0x1192e8, 0x33b1ff, 0x005aac, 0x38b5ff]), ("teal", [0x005d5d, 0x007d79, 0x005a5a, 0x4fb1ac]),
            ("magenta", [0x9f1853, 0xff7eb6, 0x9b1250, 0xff82ba]), ("red", [0xfa4d56, 0xfa4d56, 0xba0022, 0xff7d80]), ("maroon", [0x570408, 0xb05551, 0x530005, 0xe88882]),
            ("green", [0x198038, 0x6fdc8c, 0x006720, 0x73e090]), ("blue", [0x002d9c, 0x4589ff, 0x002998, 0x63a9ff]), ("pink", [0xee538b, 0xd12771, 0xb10a5a, 0xff6eab]),
            ("yellow", [0xb28600, 0xd2a106, 0x7c5200, 0xd6a513]), ("aqua", [0x009d9a, 0x08bdba, 0x006664, 0x17c1be]), ("neutral", [0x4f5066, 0xa9abc3, 0x4f5066, 0xa9abc3]),
        ];
        let named = color.and_then(|c| TAGS.iter().find(|i| i.0 == c));
        let sum = name.bytes().fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        let (_, all) = named.unwrap_or(&TAGS[sum % 11]);
        let own = |i: usize| Color32::from_rgb((all[i] >> 16) as u8, (all[i] >> 8) as u8, all[i] as u8);
        let dark = usize::from(self.dark);
        (own(dark), own(2 + dark))
    }

    /// A bullet's color: as light as a plain one's, in its tag's hue. A line drawn thin stands a step darker.
    pub fn bullet(&self, tag: Option<Color32>, thin: bool) -> Color32 {
        let plain = if thin { self.faint } else { self.ghost };
        let Some(c) = tag else { return plain };
        let ([l, ..], [_, a, b]) = (oklab(plain), oklab(c));
        oklch(l, a.hypot(b), b.atan2(a).to_degrees())
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            v.panel_fill = self.surface;
            v.window_fill = self.surface;
            v.extreme_bg_color = self.surface;
            v.override_text_color = Some(self.ink);
            v.window_stroke = Stroke::new(1.0, self.rule);
            v.selection.bg_fill = self.selection;
            v.selection.stroke = Stroke::new(1.0, self.accent);
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive] {
                w.fg_stroke.color = self.muted;
                w.bg_stroke = Stroke::new(1.0, self.rule);
                w.bg_fill = self.rule_strong;
                w.corner_radius = 6.0.into();
            }
            // A bar of its own at the edge, as the original has.
            let bar = &mut s.spacing.scroll;
            bar.fade.strength = 0.0;
            (bar.bar_width, bar.floating_width, bar.bar_outer_margin) = (6.0, 5.0, 3.0);
            (bar.foreground_color, bar.dormant_handle_opacity, bar.active_handle_opacity, bar.interact_handle_opacity) = (false, 0.8, 0.9, 1.0);
            (bar.dormant_background_opacity, bar.active_background_opacity, bar.interact_background_opacity) = (0.0, 0.0, 0.0);
            s.interaction.selectable_labels = false;
        });
    }
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("italic".into()))
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

/// A font without its ligatures: egui sets the joined `--` of the code font
/// over the letter before it. The feature is given a name nothing asks for.
fn unjoined(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let number = |at: usize, n: usize| bytes.get(at..at + n).map_or(0, |b| b.iter().fold(0, |sum, b| sum << 8 | usize::from(*b)));
    let table = (0..number(4, 2)).map(|i| 12 + 16 * i).find(|at| bytes.get(*at..at + 4) == Some(b"GSUB"));
    let Some(gsub) = table.map(|at| number(at + 8, 4)) else { return out };
    let list = gsub + number(gsub + 6, 2);
    for at in (0..number(list, 2)).map(|i| list + 2 + 6 * i) {
        if let Some(tag) = out.get_mut(at..at + 4).filter(|t| *t == b"liga") {
            // Between its neighbors still, as the list is in order.
            tag.copy_from_slice(b"lig_");
        }
    }
    out
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    // egui's own fonts stay behind Aleph's: they hold the symbols and emoji Geist lacks.
    let rest = f.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, bytes: &'static [u8], family: FontFamily| {
        let data = if family == FontFamily::Monospace { FontData::from_owned(unjoined(bytes)) } else { FontData::from_static(bytes) };
        f.font_data.insert(name.into(), Arc::new(data));
        let list = std::iter::once(name.to_string()).chain(rest.iter().cloned()).collect();
        f.families.insert(family, list);
    };
    add("geist", include_bytes!("../assets/fonts/Geist-Regular.ttf"), FontFamily::Proportional);
    add("geist-medium", include_bytes!("../assets/fonts/Geist-Medium.ttf"), FontFamily::Name("medium".into()));
    add("icons", include_bytes!("../assets/fonts/Icons.ttf"), FontFamily::Name("icons".into()));
    add("geist-semibold", include_bytes!("../assets/fonts/Geist-SemiBold.ttf"), FontFamily::Name("semibold".into()));
    add("geist-italic", include_bytes!("../assets/fonts/Geist-Italic.ttf"), FontFamily::Name("italic".into()));
    add("geist-mono", include_bytes!("../assets/fonts/GeistMono-Regular.ttf"), FontFamily::Monospace);
    add("source-serif", include_bytes!("../assets/fonts/SourceSerif4Subhead-Semibold.ttf"), FontFamily::Name("title".into()));
    ctx.set_fonts(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Aleph's own `accentColour` answers for the same hues.
    #[test]
    fn the_accent_is_alephs() {
        for (hue, sat, l, c, dark_l, dark_c) in [
            (272.0, 0.5517, 0.4750, 0.1890, 0.7008, 0.1416),
            (30.0, 1.0, 0.5575, 0.2235, 0.7008, 0.1674),
            (100.0, 0.5, 0.4750, 0.0936, 0.7008, 0.0701),
            (150.0, 0.0, 0.4750, 0.0766, 0.7008, 0.0574),
            (200.0, 1.0, 0.5250, 0.0892, 0.7008, 0.0668),
            (330.0, 0.3, 0.4750, 0.1308, 0.7008, 0.0980),
        ] {
            let s = Colors { accent_hue: hue, accent_sat: sat, ..Colors::default() };
            for (dark, l, c) in [(false, l, c), (true, dark_l, dark_c)] {
                let got = accent_parts(dark, s);
                assert!((got.0 - l).abs() < 0.003 && (got.1 - c).abs() < 0.001, "{hue} {sat} dark {dark}: {got:?}, Aleph has {l} {c}");
            }
        }
    }
}
