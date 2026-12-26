//! The workspace's own settings, in its `.aleph/settings.json`: one section a
//! key, a section at its default left out, as Aleph writes them. What isn't
//! understood reads as its default, and a section this app doesn't know is
//! written back as it was. A file that can't be read is never written over.

use crate::formula::{Marks, use_marks};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FILE: &str = ".aleph/settings.json";
/// Every section Aleph names: a file with none of them is some other program's.
const SECTIONS: [&str; 13] =
    ["name", "emoji", "appearance", "text", "calendar", "calendarTags", "spellcheck", "previews", "shortcuts", "sidebar", "library", "timeZone", "numbers"];

/// The colors' five values: hues in degrees, the rest from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub chrome_hue: f32,
    pub chrome_sat: f32,
    pub chrome_depth: f32,
    pub accent_hue: f32,
    pub accent_sat: f32,
}

impl Default for Colors {
    fn default() -> Self {
        Self { chrome_hue: 282.0, chrome_sat: 0.25, chrome_depth: 0.0, accent_hue: 272.0, accent_sat: 0.5517 }
    }
}

#[derive(Debug, Default)]
pub struct Settings {
    all: Map<String, Value>,
    path: PathBuf,
    pub(crate) seen: Option<SystemTime>,
}

fn default_of(section: &str) -> Value {
    match section {
        "appearance" => json!({ "chromeHue": 282, "chromeSat": 0.25, "chromeDepth": 0, "accentHue": 272, "accentSat": 0.5517 }),
        "text" => json!({ "size": "default", "width": "standard" }),
        "calendar" => json!({ "continuous": false }),
        "calendarTags" => json!({ "year": null, "month": null, "day": null }),
        "spellcheck" => json!(false),
        "shortcuts" => json!({}),
        "sidebar" => json!({ "recentCount": 5, "sections": [{ "id": "pinned", "shown": true }, { "id": "recent", "shown": true }] }),
        _ => Value::Null,
    }
}

/// A number as JavaScript writes it: a whole one without its point.
fn number(x: f32) -> Value {
    let x = (f64::from(x) * 10_000.0).round() / 10_000.0;
    if x.fract() == 0.0 { json!(x as i64) } else { json!(x) }
}

/// What a file holds: its sections, nothing where there is no file, or an error where it isn't ours to write.
fn read(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(e.to_string()),
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(m)) if m.is_empty() || m.keys().any(|k| SECTIONS.contains(&k.as_str())) => Ok(m),
        Ok(_) => Err("it holds something other than Aleph's settings".into()),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn modified(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir.join(FILE)).and_then(|m| m.modified()).ok()
}

impl Settings {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        Self { all: read(&path).unwrap_or_default(), seen: modified(dir), path }
    }

    /// A section, or its default.
    pub fn get(&self, section: &str) -> Value {
        self.all.get(section).cloned().unwrap_or_else(|| default_of(section))
    }

    /// Sets a section and writes the file, over what the file holds now.
    pub fn set(&mut self, section: &str, value: Value) -> Result<(), String> {
        let put = |m: &mut Map<String, Value>| {
            if value == default_of(section) { m.remove(section) } else { m.insert(section.into(), value.clone()) };
        };
        put(&mut self.all);
        let mut now = read(&self.path).map_err(|e| format!("The settings file is left as it is: {e}"))?;
        let was = now.clone();
        put(&mut now);
        self.all.clone_from(&now);
        if now == was && self.path.exists() {
            return Ok(());
        }
        // The map keeps its keys in order.
        let text = serde_json::to_string_pretty(&now).map_err(|e| e.to_string())? + "\n";
        crate::doc::write_whole(&self.path, &text).map_err(|e| format!("The settings couldn't be written: {e}"))?;
        self.seen = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        Ok(())
    }

    fn text(&self, section: &str) -> Option<String> {
        self.get(section).as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    }

    pub fn name(&self) -> Option<String> {
        self.text("name")
    }

    pub fn emoji(&self) -> Option<String> {
        self.text("emoji")
    }

    pub fn time_zone(&self) -> Option<String> {
        self.text("timeZone")
    }

    /// The colors. A value left out takes its default, and one that isn't understood gives them all theirs.
    pub fn colors(&self) -> Colors {
        let (v, d) = (self.get("appearance"), Colors::default());
        let one = |name: &str, or: f32, hue: bool| match v.get(name) {
            None => Some(or),
            Some(x) => x.as_f64().map(|x| x as f32).filter(|x| if hue { (0.0..360.0).contains(x) } else { (0.0..=1.0).contains(x) }),
        };
        (|| {
            Some(Colors {
                chrome_hue: one("chromeHue", d.chrome_hue, true)?,
                chrome_sat: one("chromeSat", d.chrome_sat, false)?,
                chrome_depth: one("chromeDepth", d.chrome_depth, false)?,
                accent_hue: one("accentHue", d.accent_hue, true)?,
                accent_sat: one("accentSat", d.accent_sat, false)?,
            })
        })()
        .unwrap_or(d)
    }

    pub fn set_colors(&mut self, c: Colors) -> Result<(), String> {
        let v = json!({
            "chromeHue": number(c.chrome_hue), "chromeSat": number(c.chrome_sat), "chromeDepth": number(c.chrome_depth),
            "accentHue": number(c.accent_hue), "accentSat": number(c.accent_sat),
        });
        self.set("appearance", v)
    }

    /// The text's size and the page's width, each by its step's name.
    pub fn text_steps(&self) -> (String, String) {
        let v = self.get("text");
        let step = |name: &str, or: &str, all: [&str; 3]| match v.get(name) {
            None => Some(or.to_string()),
            Some(x) => x.as_str().filter(|s| all.contains(s)).map(str::to_string),
        };
        step("size", "default", ["small", "default", "large"]).zip(step("width", "standard", ["standard", "wide", "full"])).unwrap_or(("default".into(), "standard".into()))
    }

    pub fn set_text_steps(&mut self, size: &str, width: &str) -> Result<(), String> {
        self.set("text", json!({ "size": size, "width": width }))
    }

    /// The marks numbers are written with. With a comma for the decimals only `;` can stand between a function's values.
    pub fn marks(&self) -> Marks {
        let of = |k: &str| self.all.get("numbers").and_then(|n| n.get(k)).and_then(Value::as_str);
        match (of("decimalMark"), of("separator")) {
            (Some(","), _) => Marks { decimal: ',', between: ';' },
            (Some("."), Some(";")) => Marks { decimal: '.', between: ';' },
            _ => Marks::default(),
        }
    }

    pub fn set_marks(&mut self, decimal: char, between: char) -> Result<(), String> {
        let between = if decimal == ',' { ';' } else { between };
        self.set("numbers", json!({ "decimalMark": decimal.to_string(), "separator": between.to_string() }))?;
        use_marks(self.marks());
        Ok(())
    }

    /// The Calendar's days in one list.
    pub fn continuous(&self) -> bool {
        self.get("calendar")["continuous"].as_bool().unwrap_or(false)
    }

    /// The id of the tag every node of a level carries: `year`, `month` or `day`.
    pub fn calendar_tag(&self, level: &str) -> Option<&str> {
        self.all.get("calendarTags")?.get(level)?.as_str().map(str::trim).filter(|s| !s.is_empty())
    }

    pub fn set_calendar_tag(&mut self, level: &str, id: Option<&str>) -> Result<(), String> {
        let mut v = json!({});
        for l in ["year", "month", "day"] {
            v[l] = json!(if l == level { id } else { self.calendar_tag(l) });
        }
        self.set("calendarTags", v)
    }

    /// How many nodes Recent lists, and the sidebar's lists in their order, each shown or not.
    pub fn sidebar(&self) -> (usize, Vec<(String, bool)>) {
        let v = self.get("sidebar");
        let count = v["recentCount"].as_u64().filter(|n| (1..=50).contains(n)).unwrap_or(5) as usize;
        let mut lists: Vec<(String, bool)> = vec![];
        let stored = v["sections"].as_array().cloned().unwrap_or_default();
        let stored = stored.iter().filter_map(|s| Some((s["id"].as_str()?.to_string(), s["shown"].as_bool()?)));
        for (id, shown) in stored.chain([("pinned".into(), true), ("recent".into(), true)]) {
            if ["pinned", "recent"].contains(&id.as_str()) && !lists.iter().any(|l| l.0 == id) {
                lists.push((id, shown));
            }
        }
        (count, lists)
    }

    pub fn set_sidebar(&mut self, count: usize, lists: &[(String, bool)]) -> Result<(), String> {
        let sections: Vec<Value> = lists.iter().map(|(id, shown)| json!({ "id": id, "shown": shown })).collect();
        self.set("sidebar", json!({ "recentCount": count, "sections": sections }))
    }

    /// The keys given to actions, by id; `None` for an action left with none.
    pub fn shortcuts(&self) -> Vec<(String, Option<String>)> {
        let v = self.get("shortcuts");
        v.as_object().into_iter().flatten().filter(|(_, k)| k.is_string() || k.is_null()).map(|(id, k)| (id.clone(), k.as_str().map(str::to_string))).collect()
    }

    pub fn set_shortcuts(&mut self, keys: &[(String, Option<String>)]) -> Result<(), String> {
        self.set("shortcuts", Value::Object(keys.iter().map(|(id, k)| (id.clone(), json!(k))).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_written_as_aleph_writes_it_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join(FILE);
        let mut s = Settings::open(dir.path());
        s.set_text_steps("large", "standard").unwrap();
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "{\n  \"text\": {\n    \"size\": \"large\",\n    \"width\": \"standard\"\n  }\n}\n");
        // Another program's change since, and a section this app doesn't know, both stay.
        std::fs::write(&at, r#"{"previews":{"on":true},"later":1,"text":{"size":"large"}}"#).unwrap();
        s.set_colors(Colors { accent_hue: 30.0, ..Colors::default() }).unwrap();
        s.set_text_steps("default", "standard").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&at).unwrap()).unwrap();
        assert_eq!(v, json!({ "previews": { "on": true }, "later": 1, "appearance": { "chromeHue": 282, "chromeSat": 0.25, "chromeDepth": 0, "accentHue": 30, "accentSat": 0.5517 } }));
        assert_eq!(Settings::open(dir.path()).colors().accent_hue, 30.0);
    }

    #[test]
    fn a_file_that_does_not_read_is_left_alone() {
        for text in ["{\"text\": {", "[1]", "{\"compilerOptions\": {}}"] {
            let dir = tempfile::tempdir().unwrap();
            let at = dir.path().join(FILE);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, text).unwrap();
            let mut s = Settings::open(dir.path());
            assert_eq!(s.text_steps(), ("default".into(), "standard".into()));
            assert!(s.set("name", json!("Boat")).is_err());
            assert_eq!(std::fs::read_to_string(&at).unwrap(), text);
        }
    }

    #[test]
    fn what_is_not_understood_reads_as_its_default() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join(FILE);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, r#"{"name":"  ","appearance":{"chromeHue":400},"sidebar":{"recentCount":99,"sections":[{"id":"recent","shown":false},{"id":"x","shown":true}]},"shortcuts":{"go.home":"Mod+9","go.map":null,"go.x":4}}"#).unwrap();
        let s = Settings::open(dir.path());
        assert_eq!((s.name(), s.colors()), (None, Colors::default()));
        assert_eq!(s.sidebar(), (5, vec![("recent".into(), false), ("pinned".into(), true)]));
        assert_eq!(s.shortcuts(), [("go.home".to_string(), Some("Mod+9".to_string())), ("go.map".to_string(), None)]);
    }
}
