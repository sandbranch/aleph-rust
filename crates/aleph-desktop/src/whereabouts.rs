//! The world beyond the workspace's places: the Map's search of it, which asks
//! Photon, and where a node is made, which asks this computer where it is and
//! OpenStreetMap's Nominatim what is there. Each stays off until you turn it
//! on. After Aleph's `world-search.ts`, `places.ts` and `services/places.ts`.

use crate::app::Aleph;
use aleph_core::Key;
use aleph_core::places::{Around, Grain};
use eframe::egui;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// What searching the world sends, and to whom.
pub const SEARCH_SAY: &str = "What you type in the Map's search goes to Photon, a service run by komoot, with the Map's area to within about 1 kilometer. A place you add asks OpenStreetMap for the larger places it is part of, such as its city and country.";
/// What recording where a note is made sends, and to whom.
pub const MADE_SAY: &str = "Each node you make links to the place you made it in; later edits leave it as it was. While this is on, your location goes to OpenStreetMap, which names it.";
/// A reading older than this is none, and one is asked for a little before.
const STALE: Duration = Duration::from_mins(10);
const AGAIN: Duration = Duration::from_mins(8);

/// A chain of places, from the country down.
pub type Chain = Vec<(Grain, String, f64, f64)>;

/// A place the search of the world found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// What it is and where: "Street, Porto".
    pub what: String,
    pub lat: f64,
    pub lon: f64,
    pub radius: f64,
    /// The finest of the larger places it is part of.
    above: Option<Grain>,
}

/// What this computer says of where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Here {
    #[default]
    Unread,
    Reading,
    At { lat: f64, lon: f64, within: f64 },
    Denied,
    Unknown,
}

enum Said {
    Found(String, Result<Vec<Found>, String>),
    Here(Here),
    /// The larger places around a place to add.
    Above(Box<Found>, Result<Chain, String>),
    Around(Result<Chain, String>),
    /// The same for a place you name where you stand.
    Mine(String, f64, f64, Result<Chain, String>),
}

pub struct World {
    /// Whether the Map searches the world; not asked yet with none.
    pub search: Option<bool>,
    /// Whether nodes say where they were made, and how finely.
    pub made: bool,
    pub grain: Grain,
    pub photon: String,
    pub nominatim: String,
    pub here: Here,
    read_at: Option<Instant>,
    /// The search last sent, and what it found.
    asked: String,
    found: (String, Vec<Found>),
    failed: bool,
    typed: (String, f64),
    /// The nodes made whose place isn't known yet.
    waiting: Vec<Key>,
    naming: bool,
    adding: bool,
    /// The name being typed for where you stand.
    pub name: String,
    named_wait: bool,
    to: Sender<Said>,
    from: Receiver<Said>,
}

impl Default for World {
    fn default() -> Self {
        let (to, from) = channel();
        Self {
            search: None,
            made: false,
            grain: Grain::Neighborhood,
            photon: "https://photon.komoot.io".into(),
            nominatim: "https://nominatim.openstreetmap.org".into(),
            here: Here::Unread,
            read_at: None,
            asked: String::new(),
            found: Default::default(),
            failed: false,
            typed: Default::default(),
            waiting: vec![],
            naming: false,
            adding: false,
            name: String::new(),
            named_wait: false,
            to,
            from,
        }
    }
}

pub fn grain_name(g: Grain) -> &'static str {
    match g {
        Grain::Address => "address",
        Grain::City => "city",
        _ => "neighborhood",
    }
}

pub fn grain_named(s: &str) -> Grain {
    match s {
        "address" => Grain::Address,
        "city" => Grain::City,
        _ => Grain::Neighborhood,
    }
}

fn get(url: &str) -> Result<Value, String> {
    // The name Aleph gives itself, as OpenStreetMap asks of every program.
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).user_agent("Aleph").build().into();
    let text = agent.get(url).header("Accept-Language", &crate::streets::language()).call().map_err(|e| e.to_string())?.into_body().with_config().limit(2_000_000).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn said(v: &Value, name: &str) -> Option<String> {
    v[name].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn found_in(answer: &Value) -> Vec<Found> {
    let of = |f: &Value| {
        let p = &f["properties"];
        let at = &f["geometry"]["coordinates"];
        let (name, lon, lat) = (said(p, "name")?, at[0].as_f64()?, at[1].as_f64()?);
        let value = said(p, "osm_value").unwrap_or_default();
        let near = Some(Grain::Neighborhood);
        let (kind, radius, above) = match p["type"].as_str().unwrap_or("") {
            "country" => ("Country".to_string(), Grain::Country.radius(), None),
            "state" => ("Region".into(), Grain::Country.radius(), None),
            "county" => ("County".into(), Grain::City.radius(), Some(Grain::Country)),
            "city" => (if value == "town" { "Town" } else if value == "village" { "Village" } else { "City" }.into(), Grain::City.radius(), Some(Grain::Country)),
            "district" | "locality" => ("Neighborhood".into(), Grain::Neighborhood.radius(), Some(Grain::City)),
            "street" => ("Street".into(), Grain::Address.radius(), near),
            _ if p["osm_key"] == "place" && matches!(&*value, "suburb" | "neighbourhood" | "quarter") => ("Neighborhood".into(), Grain::Neighborhood.radius(), Some(Grain::City)),
            _ => {
                let word = if value.is_empty() || value == "yes" { said(p, "osm_key").unwrap_or_else(|| "place".into()) } else { value }.replace('_', " ");
                let mut c = word.chars();
                (c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()), 150.0, near)
            }
        };
        let town = said(p, "city").or_else(|| said(p, "county")).filter(|t| *t != name).or_else(|| said(p, "country"));
        let what = town.filter(|_| above.is_some()).map_or(kind.clone(), |t| format!("{kind}, {t}"));
        Some(Found { name, what, lat, lon, radius, above })
    };
    answer["features"].as_array().map_or(vec![], |l| l.iter().filter_map(of).collect())
}

/// Nominatim asks for a request a second at most, so each waits its turn.
fn reverse(base: &str, lat: f64, lon: f64, zoom: u8) -> Result<Value, String> {
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let wait = {
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let at = next.filter(|n| *n > now).unwrap_or(now);
        *next = Some(at + Duration::from_millis(1100));
        at - now
    };
    std::thread::sleep(wait);
    get(&format!("{base}/reverse?format=jsonv2&lat={lat}&lon={lon}&zoom={zoom}&addressdetails=1"))
}

/// The places around a point, from the country down to `finest`.
fn around(base: &str, lat: f64, lon: f64, finest: Grain) -> Result<Chain, String> {
    static CENTERS: LazyLock<Mutex<HashMap<String, (f64, f64)>>> = LazyLock::new(Default::default);
    let zoom = |g: Grain| match g {
        Grain::Address => 18,
        Grain::Neighborhood => 16,
        Grain::City => 10,
        Grain::Country => 3,
    };
    let answer = reverse(base, lat, lon, zoom(finest))?;
    let a = &answer["address"];
    let first = |names: &[&str]| names.iter().find_map(|n| said(a, n));
    let street = first(&["road"]).map(|r| [Some(r), said(a, "house_number")].into_iter().flatten().collect::<Vec<_>>().join(" "));
    let named = [
        (Grain::Country, first(&["country"])),
        (Grain::City, first(&["city", "town", "village", "municipality"])),
        (Grain::Neighborhood, first(&["neighbourhood", "suburb", "quarter", "city_district"])),
        (Grain::Address, street),
    ];
    let mut out: Chain = vec![];
    for (grain, name) in named.into_iter().filter(|(g, _)| g.radius() >= finest.radius()) {
        let Some(name) = name else { continue };
        // A city and a country stand at their own point, not where you happen to be in them.
        let (mut y, mut x) = (lat, lon);
        if matches!(grain, Grain::City | Grain::Country) {
            let of = out.iter().map(|(_, n, ..)| n.as_str()).chain([name.as_str()]).collect::<Vec<_>>().join("/");
            let kept = CENTERS.lock().unwrap_or_else(|e| e.into_inner()).get(&of).copied();
            let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
            let own = kept.or_else(|| reverse(base, lat, lon, zoom(grain)).ok().and_then(|c| Some((number(&c["lat"])?, number(&c["lon"])?))));
            if let Some(c) = own {
                CENTERS.lock().unwrap_or_else(|e| e.into_inner()).insert(of, c);
                (y, x) = c;
            }
        }
        out.push((grain, name, y, x));
    }
    Ok(out)
}

/// Asks GeoClue, which GNOME, KDE and others give a program's location through.
#[cfg(target_os = "linux")]
fn here() -> Here {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedObjectPath;
    const NAME: &str = "org.freedesktop.GeoClue2";
    let ask = || -> zbus::Result<Here> {
        let bus = Connection::system()?;
        let manager = Proxy::new(&bus, NAME, "/org/freedesktop/GeoClue2/Manager", "org.freedesktop.GeoClue2.Manager")?;
        let path: OwnedObjectPath = manager.call("GetClient", &())?;
        let client = Proxy::new(&bus, NAME, path, "org.freedesktop.GeoClue2.Client")?;
        client.set_property("DesktopId", "aleph-rust")?;
        client.set_property("RequestedAccuracyLevel", 8u32)?;
        client.call::<_, _, ()>("Start", &())?;
        let start = Instant::now();
        let mut out = Here::Unknown;
        while start.elapsed() < Duration::from_secs(25) {
            // Read afresh: a kept property would only change when its signal comes.
            let props = Proxy::new(&bus, NAME, client.path().to_owned(), "org.freedesktop.DBus.Properties")?;
            let v: zbus::zvariant::OwnedValue = props.call("Get", &("org.freedesktop.GeoClue2.Client", "Location"))?;
            let at = OwnedObjectPath::try_from(v)?;
            if at.as_str() != "/" {
                let l = Proxy::new(&bus, NAME, at, "org.freedesktop.GeoClue2.Location")?;
                out = Here::At { lat: l.get_property("Latitude")?, lon: l.get_property("Longitude")?, within: l.get_property("Accuracy")? };
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        let _ = client.call::<_, _, ()>("Stop", &());
        Ok(out)
    };
    match ask() {
        Ok(h) => h,
        Err(zbus::Error::MethodError(name, ..)) if name.ends_with("AccessDenied") => Here::Denied,
        Err(_) => Here::Unknown,
    }
}

#[cfg(windows)]
fn here() -> Here {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    let ask = || -> windows::core::Result<Here> {
        if Geolocator::RequestAccessAsync()?.join()? == GeolocationAccessStatus::Denied {
            return Ok(Here::Denied);
        }
        let c = Geolocator::new()?.GetGeopositionAsync()?.join()?.Coordinate()?;
        let p = c.Point()?.Position()?;
        Ok(Here::At { lat: p.Latitude, lon: p.Longitude, within: c.Accuracy()? })
    };
    ask().unwrap_or(Here::Unknown)
}

/// Whether this system can say where it is: on a Mac it isn't asked yet.
pub const CAN_READ: bool = cfg!(any(target_os = "linux", windows));

#[cfg(not(any(target_os = "linux", windows)))]
fn here() -> Here {
    Here::Unknown
}

/// The words for what is known of where you are.
pub fn here_said(h: Here) -> String {
    match h {
        Here::At { within, .. } => format!("Aleph knows where you are, to within about {} meters.", (within / 10.0).round().max(1.0) * 10.0),
        Here::Denied => "The system doesn't let Aleph read your location. Allow it in the system's privacy settings.".into(),
        Here::Unknown => "The system couldn't tell where you are. Check that its location services are on.".into(),
        Here::Unread | Here::Reading => "Reading where you are\u{2026}".into(),
    }
}

impl World {
    fn run(&self, ctx: &egui::Context, f: impl FnOnce() -> Said + Send + 'static) {
        let (to, ctx) = (self.to.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = to.send(f());
            ctx.request_repaint();
        });
    }

    fn current(&self) -> Option<(f64, f64)> {
        match self.here {
            Here::At { lat, lon, .. } if self.read_at.is_some_and(|t| t.elapsed() < STALE) => Some((lat, lon)),
            _ => None,
        }
    }

    /// A reading of where this computer is, as the system would give it.
    pub fn stand(&mut self, h: Here) {
        (self.here, self.read_at) = (h, Some(Instant::now()));
    }

    pub fn read_again(&mut self) {
        self.read_at = None;
        self.here = Here::Unread;
    }

    /// What the world has by the name typed; asked once typing rests.
    pub fn finds(&mut self, typed: &str, near: (f64, f64), now: f64, ctx: &egui::Context) -> &[Found] {
        let typed = typed.trim();
        if self.search != Some(true) || typed.chars().count() < 2 {
            return &[];
        }
        if self.typed.0 != typed {
            self.typed = (typed.to_string(), now);
        }
        if self.asked != typed {
            if now - self.typed.1 < 0.3 {
                ctx.request_repaint_after(Duration::from_millis(320));
            } else {
                self.asked = typed.to_string();
                self.failed = false;
                let q = typed.to_string();
                let mut url = format!("{}/api/?", self.photon);
                let lang = crate::streets::language();
                let mut ask = url::form_urlencoded::Serializer::new(String::new());
                ask.append_pair("q", &q).append_pair("limit", "6").append_pair("lat", &format!("{:.2}", near.0)).append_pair("lon", &format!("{:.2}", near.1));
                if matches!(&*lang, "en" | "de" | "fr") {
                    ask.append_pair("lang", &lang);
                }
                url += &ask.finish();
                self.run(ctx, move || Said::Found(q, get(&url).map(|v| found_in(&v))));
            }
        }
        // What the last letters found stays until these answer.
        let near = typed.starts_with(&self.found.0) || self.found.0.starts_with(typed);
        if near && !self.found.0.is_empty() { &self.found.1 } else { &[] }
    }

    /// Whether the last search of the world went unanswered.
    pub fn is_away(&self) -> bool {
        self.failed
    }

    pub fn is_adding(&self) -> bool {
        self.adding
    }

    pub fn is_naming(&self) -> bool {
        self.named_wait
    }
}

impl Aleph {
    /// Adds a place the world has to yours: the one, when you have it already.
    pub fn add_found(&mut self, f: &Found, ctx: &egui::Context) -> Option<Key> {
        if let Some(k) = self.ws.place_near(&f.name, f.lat, f.lon) {
            return Some(k);
        }
        let Some(above) = f.above else {
            let k = self.ws.add_place(&f.name, f.lat, f.lon, f.radius, None);
            self.done(None);
            return Some(k);
        };
        if !self.world.adding {
            self.world.adding = true;
            let (f, base) = (f.clone(), self.world.nominatim.clone());
            self.world.run(ctx, move || {
                let chain = around(&base, f.lat, f.lon, above).map(|c| c.into_iter().filter(|(_, n, ..)| *n != f.name).collect());
                Said::Above(Box::new(f), chain)
            });
        }
        None
    }

    /// Names where you stand, once a fresh reading and its places are here.
    pub fn name_here(&mut self, ctx: &egui::Context) {
        let name = self.world.name.trim().to_string();
        match self.world.current() {
            Some((lat, lon)) if !name.is_empty() && !self.world.named_wait => {
                self.world.named_wait = true;
                let base = self.world.nominatim.clone();
                self.world.run(ctx, move || Said::Mine(name, lat, lon, around(&base, lat, lon, Grain::Neighborhood)));
            }
            None => self.say(&here_said(self.world.here)),
            _ => {}
        }
    }

    pub fn tick_world(&mut self, ctx: &egui::Context) {
        let all: Vec<Said> = self.world.from.try_iter().collect();
        for s in all {
            match s {
                Said::Found(q, f) => {
                    if self.world.asked == q {
                        self.world.failed = f.is_err();
                        self.world.found = (q, f.unwrap_or_default());
                    }
                }
                Said::Here(h) => {
                    if self.world.made {
                        self.world.stand(h);
                    }
                }
                Said::Above(f, chain) => {
                    self.world.adding = false;
                    let Ok(chain) = chain else {
                        self.say("That place wasn't added: OpenStreetMap can't be reached.");
                        continue;
                    };
                    let up = self.ws.ensure_places(&chain);
                    let k = self.ws.add_place(&f.name, f.lat, f.lon, f.radius, up);
                    self.done(None);
                    self.map.choose(k);
                }
                Said::Around(chain) => {
                    self.world.naming = false;
                    // A step taken back and not done again would be lost by this one, so it waits.
                    match chain {
                        Ok(chain) if self.world.made && !chain.is_empty() => {
                            if self.ws.can_redo() {
                                continue;
                            }
                            if let Some(place) = self.ws.ensure_places(&chain) {
                                self.stamp_waiting(place);
                            }
                        }
                        _ => self.world.waiting.clear(),
                    }
                }
                Said::Mine(name, lat, lon, chain) => {
                    self.world.named_wait = false;
                    let Ok(chain) = chain else {
                        self.say("The place wasn't named: OpenStreetMap can't be reached.");
                        continue;
                    };
                    let up = self.ws.ensure_places(&chain);
                    self.ws.add_place(&name, lat, lon, 150.0, up);
                    self.world.name.clear();
                    self.done(None);
                }
            }
        }
        if !self.world.made {
            self.ws.forget_made();
            self.world.waiting.clear();
            return;
        }
        if self.world.here != Here::Reading && self.world.read_at.is_none_or(|t| t.elapsed() > AGAIN) {
            // The last one holds until the next is here.
            if self.world.current().is_none() {
                self.world.here = Here::Reading;
            }
            self.world.read_at = Some(Instant::now());
            self.world.run(ctx, || Said::Here(here()));
        }
        let made = self.ws.take_made();
        self.world.waiting.extend(made);
        if self.world.waiting.is_empty() || self.world.naming || self.ws.can_redo() || self.world.here == Here::Reading {
            return;
        }
        let Some((lat, lon)) = self.world.current() else { return self.world.waiting.clear() };
        match self.ws.place_around(lat, lon, self.world.grain) {
            Around::Place(k) => self.stamp_waiting(k),
            Around::Quiet => self.world.waiting.clear(),
            Around::Unknown => {
                self.world.naming = true;
                let (base, grain) = (self.world.nominatim.clone(), self.world.grain);
                self.world.run(ctx, move || Said::Around(around(&base, lat, lon, grain)));
            }
        }
    }

    fn stamp_waiting(&mut self, place: Key) {
        let nodes = std::mem::take(&mut self.world.waiting);
        self.ws.stamp(&nodes, place);
        self.map_stale();
        self.changed_at = Some(self.now);
    }
}

#[cfg(test)]
mod tests {
    /// For a bus of its own with a stand-in on it: it says where this computer is.
    #[test]
    #[ignore = "reads this computer's location"]
    fn what_the_system_says() {
        println!("{:?}", super::here());
    }
}
