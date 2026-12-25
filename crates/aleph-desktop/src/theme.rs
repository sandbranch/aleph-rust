//! Aleph's look: the numbers of `packages/desktop/src/styles/tokens.css`.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub const BODY: f32 = 15.0;
pub const LEADING: f32 = 22.5;
pub const SMALL: f32 = 12.0;

fn oklch(l: f32, c: f32, h: f32) -> Color32 {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let byte = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    Color32::from_rgb(
        byte(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        byte(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        byte(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
    )
}

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub surface: Color32,
    pub sunken: Color32,
    pub hover: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub ghost: Color32,
    pub rule: Color32,
    pub accent: Color32,
    pub accent_on: Color32,
    pub selection: Color32,
    pub highlight: Color32,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        let h = 277.0;
        let pick = |l: Color32, d: Color32| if dark { d } else { l };
        Self {
            dark,
            surface: pick(oklch(1.0, 0.0, h), oklch(0.2285, 0.0136, h)),
            sunken: pick(oklch(0.9596, 0.0067, h), oklch(0.1743, 0.0105, h)),
            hover: pick(oklch(0.9569, 0.008, h), oklch(0.2632, 0.0168, h)),
            ink: pick(oklch(0.2029, 0.016, h), oklch(0.9366, 0.0121, h)),
            muted: pick(oklch(0.4622, 0.0309, h), oklch(0.7106, 0.029, h)),
            faint: pick(oklch(0.6488, 0.0312, h), oklch(0.5398, 0.0296, h)),
            ghost: pick(oklch(0.7797, 0.0227, h), oklch(0.436, 0.028, h)),
            rule: pick(oklch(0.9245, 0.0121, h), oklch(0.2923, 0.0182, h)),
            accent: pick(oklch(0.475, 0.189, 272.0), oklch(0.7008, 0.1416, 278.0)),
            accent_on: pick(Color32::WHITE, Color32::from_rgb(0x14, 0x15, 0x1c)),
            selection: pick(oklch(0.475, 0.189, 272.0), oklch(0.7008, 0.1416, 278.0)).gamma_multiply(if dark { 0.38 } else { 0.22 }),
            highlight: pick(oklch(0.92, 0.15, 100.0).gamma_multiply(0.8), oklch(0.8, 0.15, 95.0).gamma_multiply(0.32)),
        }
    }

    /// A tag's ink: its own color, or one its name picks, as Aleph gives a tag with none.
    pub fn tag(&self, name: &str, color: Option<&str>) -> Color32 {
        const INKS: [(&str, u32, u32); 12] = [
            ("purple", 0x6624c0, 0xc586ff), ("cyan", 0x005aac, 0x38b5ff), ("teal", 0x005a5a, 0x4fb1ac),
            ("magenta", 0x9b1250, 0xff82ba), ("red", 0xba0022, 0xff7d80), ("maroon", 0x530005, 0xe88882),
            ("green", 0x006720, 0x73e090), ("blue", 0x002998, 0x63a9ff), ("pink", 0xb10a5a, 0xff6eab),
            ("yellow", 0x7c5200, 0xd6a513), ("aqua", 0x006664, 0x17c1be), ("neutral", 0x4f5066, 0xa9abc3),
        ];
        let named = color.and_then(|c| INKS.iter().find(|i| i.0 == c));
        let sum = name.bytes().fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        let (_, light, dark) = named.unwrap_or(&INKS[sum % 11]);
        let hex = if self.dark { *dark } else { *light };
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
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
            }
            s.interaction.selectable_labels = false;
        });
    }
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

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    // egui's own fonts stay behind Aleph's: they hold the symbols and emoji Geist lacks.
    let rest = f.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, bytes: &'static [u8], family: FontFamily| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let list = std::iter::once(name.to_string()).chain(rest.iter().cloned()).collect();
        f.families.insert(family, list);
    };
    add("geist", include_bytes!("../assets/fonts/Geist-Regular.ttf"), FontFamily::Proportional);
    add("geist-semibold", include_bytes!("../assets/fonts/Geist-SemiBold.ttf"), FontFamily::Name("semibold".into()));
    add("geist-italic", include_bytes!("../assets/fonts/Geist-Italic.ttf"), FontFamily::Name("italic".into()));
    add("geist-mono", include_bytes!("../assets/fonts/GeistMono-Regular.ttf"), FontFamily::Monospace);
    add("source-serif", include_bytes!("../assets/fonts/SourceSerif4Subhead-Semibold.ttf"), FontFamily::Name("title".into()));
    ctx.set_fonts(f);
}
