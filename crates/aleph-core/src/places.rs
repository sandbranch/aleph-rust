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
    /// The point a place names: its latitude and longitude.
    pub fn point(&self, key: Key) -> Option<(f64, f64)> {
        let geo = self.setting(key, "GEO")?;
        let (lat, lon) = geo.split_once(',')?;
        let (lat, lon) = (lat.trim().parse::<f64>().ok()?, lon.trim().parse::<f64>().ok()?);
        (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
    }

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
                && let Some((lat, lon)) = self.point(k)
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

    /// The tag for places, which keeps its role under any name.
    fn places_tag(&self) -> Option<String> {
        let root = self.root("tags.org")?;
        self.rows(root).find(|k| self.setting(*k, "ALEPH_ROLE").as_deref() == Some("places")).map(|k| self.block(k).content.clone())
    }

    /// The field that names the place a place is part of.
    fn within_field(&self) -> Option<String> {
        self.definitions().into_iter().find(|d| self.setting(d.key, "ALEPH_ROLE").as_deref() == Some("place-within")).map(|d| d.id)
    }

    fn ensure_within(&mut self) -> String {
        let id = self.within_field().unwrap_or_else(|| {
            let id = self.ensure_field("within", "node");
            if let Some(k) = self.find(&id) {
                self.set_setting(k, "ALEPH_ROLE", Some("place-within"));
            }
            id
        });
        if let Some(k) = self.find(&id).filter(|k| self.setting(*k, "PART_OF").as_deref() != Some("t")) {
            self.set_setting(k, "PART_OF", Some("t"));
        }
        id
    }

    /// The place a place is part of.
    fn within(&self, key: Key, field: Option<&str>) -> Option<Key> {
        let v = self.own_fields(key).into_iter().find(|f| f.def.as_deref() == field && field.is_some())?.values;
        v.iter().flat_map(|v| inline::node_ids(v)).find_map(|id| self.find(&id))
    }

    /// A place and those above it, the finest first.
    pub fn place_chain(&self, key: Key) -> Vec<Key> {
        let field = self.within_field();
        let mut out = vec![key];
        while out.len() < 6
            && let Some(up) = self.within(out[out.len() - 1], field.as_deref()).filter(|k| !out.contains(k) && !self.is_trashed(*k))
        {
            out.push(up);
        }
        out
    }

    /// Where a node was made: its place and those above it.
    pub fn made_in(&self, key: Key) -> Vec<Key> {
        let at = self.setting(key, "MADE_AT").and_then(|v| inline::node_ids(&v).next()).and_then(|id| self.find(&id));
        at.filter(|k| !self.is_trashed(*k)).map_or(vec![], |k| self.place_chain(k))
    }

    fn is_called(&self, key: Key, name: &str) -> bool {
        let same = |s: &str| search::fold(s.trim()) == search::fold(name);
        same(&self.title(key)) || self.repeated(key, "ALIASES").iter().any(|a| a.split('"').any(same) || same(a))
    }

    /// The place a reading falls in: the smallest you named yourself, or one of the grain asked.
    pub fn place_around(&self, lat: f64, lon: f64, grain: Grain) -> Around {
        let own = |r: f64| GRAINS.iter().all(|g| g.radius() != r);
        let mut all: Vec<Pin> = self.pins().into_iter().filter(|p| p.radius > 0.0 && (own(p.radius) || p.radius == grain.radius()) && meters(p.lat, p.lon, lat, lon) <= p.radius).collect();
        all.sort_by(|a, b| a.radius.total_cmp(&b.radius));
        match all.first() {
            None => Around::Unknown,
            Some(p) if self.is_quiet(p.key) => Around::Quiet,
            Some(p) => Around::Place(p.key),
        }
    }

    /// Whether what is made at a place records nothing.
    pub fn is_quiet(&self, key: Key) -> bool {
        self.setting(key, "QUIET").as_deref() == Some("t")
    }

    /// The places you named where you stood: smaller than a neighborhood.
    pub fn named_places(&self) -> Vec<Key> {
        self.pins().into_iter().filter(|p| p.radius > 0.0 && p.radius < Grain::Neighborhood.radius()).map(|p| p.key).collect()
    }

    fn make_place(&mut self, name: &str, spot: &Spot, within: Option<Key>) -> Key {
        let had = self.places_tag();
        let tag = had.clone().unwrap_or_else(|| "place".into());
        let key = self.new_page(name);
        self.set_setting(key, "GEO", Some(&format!("{:.*},{:.*}", spot.fine, spot.lat, spot.fine, spot.lon)));
        self.set_setting(key, "RADIUS", Some(&format!("{:.0}", spot.radius)));
        self.add_tag(key, &tag);
        if had.is_none() {
            let node = self.ensure_tag(&tag);
            self.set_setting(node, "ALEPH_ROLE", Some("places"));
        }
        if let Some(up) = within {
            let field = self.ensure_within();
            if !self.tag_fields(&tag).contains(&field) {
                self.toggle_tag_field(&tag, &field);
            }
            let id = self.ensure_id(up);
            let link = inline::node_link(&id, &self.title(up));
            self.set_field(key, &field, &[link]);
        }
        key
    }

    /// The finest of a chain of places, from the country down, those missing made where the chain says.
    pub fn ensure_places(&mut self, chain: &[(Grain, String, f64, f64)]) -> Option<Key> {
        let mut up: Option<Key> = None;
        for (grain, name, lat, lon) in chain {
            let field = self.within_field();
            let tag = self.places_tag().unwrap_or_else(|| "place".into());
            let have = self.tagged(&tag).into_iter().find(|k| !self.is_trashed(*k) && self.is_called(*k, name) && self.within(*k, field.as_deref()) == up);
            up = Some(match have {
                Some(k) => k,
                None => self.make_place(name, &Spot { lat: *lat, lon: *lon, radius: grain.radius(), fine: 4 }, up),
            });
        }
        up
    }

    /// The place you have by this name within 50 km of a point, the nearest.
    pub fn place_near(&self, name: &str, lat: f64, lon: f64) -> Option<Key> {
        let far = |p: &Pin| meters(p.lat, p.lon, lat, lon);
        self.pins().into_iter().filter(|p| far(p) <= 50_000.0 && self.is_called(p.key, name)).min_by(|a, b| far(a).total_cmp(&far(b))).map(|p| p.key)
    }

    /// A place of this name near the point, or one made in the Library.
    pub fn add_place(&mut self, name: &str, lat: f64, lon: f64, radius: f64, within: Option<Key>) -> Key {
        self.place_near(name, lat, lon).unwrap_or_else(|| self.make_place(name, &Spot { lat, lon, radius, fine: 5 }, within))
    }

    /// The nodes of yours made here since this was last asked: none that is the
    /// workspace's own structure, a day, or a place.
    pub fn take_made(&mut self) -> Vec<Key> {
        let tag = self.places_tag().unwrap_or_else(|| "place".into());
        let made = std::mem::take(&mut self.made);
        let structure = |k: Key| {
            let mut at = Some(k);
            while let Some(k) = at {
                if self.block(k).kind.as_deref().is_some_and(|k| matches!(k, "fields" | "template" | "options" | "properties")) {
                    return true;
                }
                at = self.node(k).parent;
            }
            false
        };
        let own = |k: &Key| {
            let Some(n) = self.get(*k) else { return false };
            let root = self.path_of(self.root_of(*k));
            n.block.placement.is_none()
                && !self.is_trashed(*k)
                && !matches!(root, Some("tags.org" | "properties.org") | None)
                && self.level_of_calendar(*k).is_none()
                && !n.block.tags.contains(&tag)
                && !structure(*k)
                && self.setting(*k, "MADE_AT").is_none()
        };
        made.into_iter().filter(own).collect()
    }

    pub fn forget_made(&mut self) {
        self.made.clear();
    }

    /// Says where nodes were made, in the step that made them.
    pub fn stamp(&mut self, nodes: &[Key], place: Key) {
        let id = self.ensure_id(place);
        for k in nodes {
            if self.get(*k).is_some() && self.setting(*k, "MADE_AT").is_none() {
                self.set_setting(*k, "MADE_AT", Some(&format!("[[id:{id}]]")));
            }
        }
        self.commit_with_last();
    }
}

/// How fine a place is, as Aleph names them and as far as each reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    Address,
    Neighborhood,
    City,
    Country,
}

const GRAINS: [Grain; 4] = [Grain::Address, Grain::Neighborhood, Grain::City, Grain::Country];

impl Grain {
    /// In meters.
    pub fn radius(self) -> f64 {
        match self {
            Self::Address => 50.0,
            Self::Neighborhood => 1000.0,
            Self::City => 10_000.0,
            Self::Country => 500_000.0,
        }
    }
}

/// What a reading falls in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Around {
    Unknown,
    /// A place that wants nothing recorded.
    Quiet,
    Place(Key),
}

struct Spot {
    lat: f64,
    lon: f64,
    radius: f64,
    /// The digits written after each point.
    fine: usize,
}

/// How far two points are from each other over the ground, in meters.
pub fn meters(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let (lat, lon) = ((c - a).to_radians(), (d - b).to_radians());
    let h = (lat / 2.0).sin().powi(2) + a.to_radians().cos() * c.to_radians().cos() * (lon / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().min(1.0).asin()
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
        assert_eq!(ws.add_place("oslo", 59.9, 10.7, 10_000.0, None), ws.find("oslo").unwrap());
        let bergen = ws.add_place("Bergen", 60.39, 5.32, 10_000.0, None);
        ws.commit(None);
        assert_eq!(ws.add_place("Bergen", 60.39, 5.32, 10_000.0, None), bergen);
        let texts = ws.texts();
        assert!(texts["tags.org"].contains(":ALEPH_ROLE: places"));
        assert!(texts.values().any(|t| t.contains("* Bergen  :place:\n") && t.contains(":GEO: 60.39000,5.32000\n:RADIUS: 10000\n")));
    }

    #[test]
    fn a_reading_makes_its_places_once_and_new_rows_say_where_they_were_made() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("home.org"), "#+title: Home\n").unwrap();
        let mut ws = Workspace::open(t.path()).unwrap();
        let home = ws.home();
        let row = ws.insert(home, 0, "Buy rope");
        ws.commit(None);
        let made = ws.take_made();
        assert_eq!(made, [row]);
        assert_eq!(ws.place_around(41.15, -8.61, Grain::Neighborhood), Around::Unknown);
        let chain = |quarter: &str| vec![(Grain::Country, "Portugal".to_string(), 39.6, -7.8), (Grain::City, "Porto".into(), 41.15, -8.61), (Grain::Neighborhood, quarter.into(), 41.149, -8.6)];
        let place = ws.ensure_places(&chain("Bonfim")).unwrap();
        ws.stamp(&made, place);
        let names = |ws: &Workspace, k| ws.made_in(k).into_iter().map(|k| ws.title(k)).collect::<Vec<_>>();
        assert_eq!(names(&ws, row), ["Bonfim", "Porto", "Portugal"]);
        assert_eq!(ws.place_around(41.1495, -8.6005, Grain::Neighborhood), Around::Place(place));
        assert_eq!(ws.place_around(41.1495, -8.6005, Grain::City), Around::Place(ws.place_chain(place)[1]));
        // Places made are no notes, and a second quarter is under the same city.
        assert_eq!(ws.take_made(), []);
        let other = ws.ensure_places(&chain("Aleixo")).unwrap();
        assert_eq!(ws.place_chain(other)[1..], ws.place_chain(place)[1..]);
        ws.commit(None);
        // One you named yourself comes first, and may want nothing kept.
        let office = ws.add_place("Office", 41.1491, -8.6001, 150.0, Some(place));
        assert_eq!(ws.place_around(41.149, -8.6, Grain::Neighborhood), Around::Place(office));
        ws.set_setting(office, "QUIET", Some("t"));
        assert_eq!((ws.place_around(41.149, -8.6, Grain::Neighborhood), ws.named_places()), (Around::Quiet, vec![office]));
        ws.commit(None);
        let texts = ws.texts();
        assert!(texts["properties.org"].contains(":TYPE: node\n") && texts["properties.org"].contains(":PART_OF: t\n") && texts["properties.org"].contains(":ALEPH_ROLE: place-within\n"), "{}", texts["properties.org"]);
        assert!(texts["home.org"].contains(":MADE_AT: [[id:"));
    }

    #[test]
    fn one_undo_takes_a_row_and_where_it_was_made() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("home.org"), "#+title: Home\n").unwrap();
        let mut ws = Workspace::open(t.path()).unwrap();
        let before = ws.texts();
        ws.insert(ws.home(), 0, "Buy rope");
        ws.commit(None);
        let made = ws.take_made();
        let place = ws.ensure_places(&[(Grain::City, "Porto".into(), 41.15, -8.61)]).unwrap();
        ws.stamp(&made, place);
        ws.undo();
        assert_eq!(ws.texts()["home.org"], before["home.org"]);
    }
}
