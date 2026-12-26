//! Aleph's icons, each a letter of a font of their own (`tools/icons.py`, which
//! writes this file too). Their number is the size they were drawn for.

use eframe::egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2};

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

/// Draws one around its middle.
pub fn paint(p: &Painter, icon: char, middle: Pos2, size: f32, color: Color32) {
    p.text(middle, Align2::CENTER_CENTER, icon, font(size), color);
}

pub const ADD_16: char = '\u{e000}';
pub const APPS_16: char = '\u{e001}';
pub const APPS_16_FILLED: char = '\u{e002}';
pub const ARROW_LEFT_20: char = '\u{e003}';
pub const ARROW_RIGHT_20: char = '\u{e004}';
pub const CALENDAR_LTR_16: char = '\u{e005}';
pub const CALENDAR_LTR_16_FILLED: char = '\u{e006}';
pub const CHECKMARK_16: char = '\u{e007}';
pub const CHEVRON_DOWN_12: char = '\u{e008}';
pub const CHEVRON_DOWN_16: char = '\u{e009}';
pub const CHEVRON_RIGHT_12: char = '\u{e00a}';
pub const CHEVRON_RIGHT_16: char = '\u{e00b}';
pub const CHEVRON_UP_16: char = '\u{e00c}';
pub const CHEVRON_UP_DOWN_16: char = '\u{e00d}';
pub const DARK_THEME_20: char = '\u{e00e}';
pub const DARK_THEME_20_FILLED: char = '\u{e00f}';
pub const DELETE_16: char = '\u{e010}';
pub const DELETE_16_FILLED: char = '\u{e011}';
pub const DISMISS_16: char = '\u{e012}';
pub const FOLDER_ADD_24: char = '\u{e013}';
pub const FOLDER_OPEN_16: char = '\u{e014}';
pub const FOLDER_OPEN_16_FILLED: char = '\u{e015}';
pub const FOLDER_OPEN_24: char = '\u{e016}';
pub const INFO_16: char = '\u{e017}';
pub const INFO_16_FILLED: char = '\u{e018}';
pub const KEYBOARD_16: char = '\u{e019}';
pub const KEYBOARD_16_FILLED: char = '\u{e01a}';
pub const LIBRARY_16: char = '\u{e01b}';
pub const LIBRARY_16_FILLED: char = '\u{e01c}';
pub const LINK_16: char = '\u{e01d}';
pub const LINK_16_FILLED: char = '\u{e01e}';
pub const LOCATION_16: char = '\u{e01f}';
pub const LOCATION_16_FILLED: char = '\u{e020}';
pub const MAP_16: char = '\u{e021}';
pub const MAP_16_FILLED: char = '\u{e022}';
pub const MOLECULE_16: char = '\u{e023}';
pub const MOLECULE_16_FILLED: char = '\u{e024}';
pub const NOTEBOOK_16: char = '\u{e025}';
pub const NOTEBOOK_16_FILLED: char = '\u{e026}';
pub const OPTIONS_20: char = '\u{e027}';
pub const PANEL_LEFT_16: char = '\u{e028}';
pub const PANEL_LEFT_16_FILLED: char = '\u{e029}';
pub const PANEL_LEFT_CONTRACT_20: char = '\u{e02a}';
pub const PANEL_LEFT_EXPAND_20: char = '\u{e02b}';
pub const SEARCH_16: char = '\u{e02c}';
pub const SETTINGS_20: char = '\u{e02d}';
pub const SQUARE_MULTIPLE_16: char = '\u{e02e}';
pub const TAG_16: char = '\u{e02f}';
pub const TAG_16_FILLED: char = '\u{e030}';
pub const TEXT_FIELD_16: char = '\u{e031}';
pub const TEXT_FIELD_16_FILLED: char = '\u{e032}';
