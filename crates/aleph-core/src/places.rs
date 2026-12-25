//! Places: nodes with a point on the world (`:GEO:`) and how far they reach,
//! and the notes made at each (`:MADE_AT:`) or naming it.

use crate::{Key, Workspace, inline, search};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub key: Key,
    pub lat: f64,
    pub lon: f64,
    /// In meters; 0 for a point.
    pub radius: f64,
    pub notes: Vec<Key>,
}

impl Workspace {
    pub fn pins(&self) -> Vec<Pin> {
        let mut made: HashMap<String, Vec<Key>> = HashMap::new();
        let mut out = vec![];
        for k in self.keys().filter(|k| !self.is_trashed(*k)) {
            let body = &self.node(k).body;
            if body.contains(":MADE_AT:")
                && let Some(id) = self.setting(k, "MADE_AT").and_then(|v| inline::node_ids(&v).next())
            {
                made.entry(id).or_default().push(k);
            }
            if body.contains(":GEO:")
                && let Some(geo) = self.setting(k, "GEO")
                && let Some((lat, lon)) = geo.split_once(',')
                && let (Ok(lat), Ok(lon)) = (lat.trim().parse::<f64>(), lon.trim().parse::<f64>())
                && lat.abs() <= 90.0
                && lon.abs() <= 180.0
            {
                let radius = self.setting(k, "RADIUS").and_then(|r| r.parse().ok()).unwrap_or(0.0);
                out.push(Pin { key: k, lat, lon, radius, notes: vec![] });
            }
        }
        // A place in a place is no note of it.
        let places: HashSet<Key> = out.iter().map(|p| p.key).collect();
        for p in &mut out {
            let here = self.id(p.key).and_then(|id| made.remove(id)).unwrap_or_default();
            p.notes = here.into_iter().chain(self.mentions(p.key)).filter(|k| !places.contains(k)).collect();
            p.notes.sort();
            p.notes.dedup();
        }
        out
    }

    /// A place of this name near the point, or one made in the Library.
    pub fn add_place(&mut self, name: &str, lat: f64, lon: f64, radius: f64) -> Key {
        let have = self.pins().into_iter().find(|p| {
            let near = (p.lat - lat).abs() < 0.5 && (p.lon - lon).abs() < 0.5;
            near && search::fold(&self.title(p.key)) == search::fold(name)
        });
        if let Some(p) = have {
            return p.key;
        }
        // The tag for places keeps its role under any name.
        let of_role = self.root("tags.org").and_then(|r| self.rows(r).find(|k| self.setting(*k, "ALEPH_ROLE").as_deref() == Some("places")));
        let tag = of_role.map_or_else(|| "place".to_string(), |k| self.block(k).content.clone());
        let key = self.new_page(name);
        self.set_setting(key, "GEO", Some(&format!("{lat:.5},{lon:.5}")));
        self.set_setting(key, "RADIUS", Some(&format!("{radius:.0}")));
        self.add_tag(key, &tag);
        if of_role.is_none() {
            let node = self.ensure_tag(&tag);
            self.set_setting(node, "ALEPH_ROLE", Some("places"));
        }
        key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_made_once_and_holds_the_notes_made_at_it() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("home.org"), "#+title: Home\n* Lunch\n:PROPERTIES:\n:ID: l\n:MADE_AT: [[id:oslo]]\n:END:\n* Oslo\n:PROPERTIES:\n:ID: oslo\n:GEO: 59.91273,10.74609\n:RADIUS: 10000\n:END:\n* Not a point\n:PROPERTIES:\n:ID: n\n:GEO: north\n:END:\n").unwrap();
        let mut ws = Workspace::open(t.path()).unwrap();
        let pins = ws.pins();
        assert_eq!((pins.len(), pins[0].notes.clone(), pins[0].radius), (1, vec![ws.find("l").unwrap()], 10_000.0));
        assert_eq!(ws.add_place("oslo", 59.9, 10.7, 10_000.0), ws.find("oslo").unwrap());
        let bergen = ws.add_place("Bergen", 60.39, 5.32, 10_000.0);
        ws.commit(None);
        assert_eq!(ws.add_place("Bergen", 60.39, 5.32, 10_000.0), bergen);
        let texts = ws.texts();
        assert!(texts["tags.org"].contains(":ALEPH_ROLE: places"));
        assert!(texts.values().any(|t| t.contains("* Bergen  :place:\n") && t.contains(":GEO: 60.39000,5.32000\n:RADIUS: 10000\n")));
    }
}
