//! A date as a field holds it: a day, a moment, or a range of two, with what
//! makes it repeat. After Aleph's `packages/shared/src/date-value.ts` and
//! `packages/desktop/src/lib/natural-dates.ts`.

use crate::dates::day_label;
use chrono::{Datelike, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};
use fancy_regex::Regex;
use std::sync::LazyLock;

/// A day, and a time on it when it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub day: NaiveDate,
    pub time: Option<NaiveTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    pub start: Point,
    pub end: Option<Point>,
}

/// `+1w` moves once, `++1w` until it is ahead, `.+1w` from the day it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub kind: &'static str,
    pub n: u32,
    pub unit: char,
}

static STAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^<(\d{4}-\d{2}-\d{2})(?: +[^\s\d+\-.>][^\s>]*)?(?: +(\d{1,2}:\d{2})(?:-(\d{1,2}:\d{2}))?)?((?: +(?:(?:\.\+|\+\+|\+)\d+[hdwmy](?:/\d+[hdwmy])?|--?\d+[hdwmy]))*) *>$").expect("a pattern")
});
static STAMPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<\d{4}-\d{2}-\d{2}[^<>\n]*>(?:--<\d{4}-\d{2}-\d{2}[^<>\n]*>)?").expect("a pattern"));
static REPEATER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)(\.\+|\+\+|\+)(\d+)([hdwmy])(?:/\d+[hdwmy])?(?=\s|$)").expect("a pattern"));

fn clock(text: &str) -> Option<NaiveTime> {
    let (h, m) = text.split_once(':')?;
    NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
}

impl Point {
    pub fn on(day: NaiveDate) -> Self {
        Self { day, time: None }
    }

    fn moment(self) -> NaiveDateTime {
        self.day.and_time(self.time.unwrap_or_default())
    }

    /// Moved by some units. Months and years roll over as Emacs's do: 31 January and a month is 3 March.
    fn moved(self, n: u32, unit: char) -> Self {
        let on = |year: i32, month0: u32| NaiveDate::from_ymd_opt(year + (month0 / 12) as i32, month0 % 12 + 1, 1).and_then(|d| d.checked_add_days(Days::new(u64::from(self.day.day0()))));
        let day = match unit {
            'h' if self.time.is_some() => {
                let at = self.moment() + Duration::hours(i64::from(n));
                return Self { day: at.date(), time: Some(at.time()) };
            }
            // Hours on a day with no time move it by whole days, one at least.
            'h' => self.day.checked_add_days(Days::new(u64::from((n + 12) / 24).max(1))),
            'd' => self.day.checked_add_days(Days::new(u64::from(n))),
            'w' => self.day.checked_add_days(Days::new(u64::from(n) * 7)),
            'm' => on(self.day.year(), self.day.month0() + n),
            _ => on(self.day.year() + n as i32, self.day.month0()),
        };
        Self { day: day.unwrap_or(self.day), ..self }
    }
}

impl When {
    /// An end before its start changes places with it; one equal to it goes.
    pub fn new(start: Point, end: Option<Point>) -> Self {
        match end {
            Some(e) if e < start => Self { start: e, end: Some(start) },
            e => Self { start, end: e.filter(|e| *e != start) },
        }
    }

    pub fn day(d: NaiveDate) -> Self {
        Self::new(Point::on(d), None)
    }

    /// What an active stamp says, and its cookies: what repeats it or warns before it.
    pub fn read(text: &str) -> Option<(Self, String)> {
        let one = |s: &str| {
            let m = STAMP.captures(s).ok()??;
            let day = NaiveDate::parse_from_str(m.get(1)?.as_str(), "%Y-%m-%d").ok()?;
            let time = |i: usize| m.get(i).map(|t| clock(t.as_str()).ok_or(())).transpose().ok();
            let (from, to) = (time(2)?, time(3)?);
            Some((Point { day, time: from }, to.map(|t| Point { day, time: Some(t) }), m.get(4).map_or(String::new(), |c| c.as_str().trim().to_string())))
        };
        let s = text.trim();
        if let Some(i) = s.find(">--<") {
            let ((a, None, cookies), (b, None, _)) = (one(&s[..=i])?, one(&s[i + 3..])?) else { return None };
            return Some((Self::new(a, Some(b)), cookies));
        }
        one(s).map(|(a, b, cookies)| (Self::new(a, b), cookies))
    }

    /// The stamp Org's own agenda reads. Cookies stand in the first of two.
    pub fn org(&self, cookies: &str) -> String {
        let extra = if cookies.trim().is_empty() { String::new() } else { format!(" {}", cookies.trim()) };
        let stamp = |p: Point, extra: &str| format!("<{}{}{extra}>", p.day.format("%Y-%m-%d %a"), p.time.map_or(String::new(), |t| t.format(" %H:%M").to_string()));
        match self.end {
            None => stamp(self.start, &extra),
            Some(Point { day, time: Some(to) }) if day == self.start.day && self.start.time.is_some() => stamp(self.start, &format!("{}{extra}", to.format("-%H:%M"))),
            Some(end) => format!("{}--{}", stamp(self.start, &extra), stamp(end, "")),
        }
    }

    pub fn label(&self) -> String {
        let say = |p: Point| p.time.map_or_else(|| day_label(p.day), |t| format!("{}, {}", day_label(p.day), t.format("%H:%M")));
        match self.end {
            None => say(self.start),
            Some(Point { day, time: Some(to) }) if day == self.start.day && self.start.time.is_some() => format!("{} to {}", say(self.start), to.format("%H:%M")),
            Some(end) => format!("{} to {}", say(self.start), say(end)),
        }
    }

    /// Where it goes when its task is done at `now`.
    fn repeated(self, r: Repeat, now: NaiveDateTime) -> Self {
        let from = self.start;
        let start = match r.kind {
            "+" => from.moved(r.n, r.unit),
            "++" => {
                let mut to = from.moved(r.n, r.unit);
                for _ in 0..100_000 {
                    if to.moment() > now {
                        break;
                    }
                    to = to.moved(r.n, r.unit);
                }
                to
            }
            _ if r.unit == 'h' && from.time.is_some() => Point { day: now.date(), time: now.time().with_second(0) }.moved(r.n, 'h'),
            _ => Point { day: now.date(), time: from.time }.moved(r.n, r.unit),
        };
        // The end keeps its distance from the start.
        let end = self.end.map(|e| {
            if r.unit == 'h' && from.time.is_some() && e.time.is_some() {
                let at = e.moment() + (start.moment() - from.moment());
                return Point { day: at.date(), time: Some(at.time()) };
            }
            Point { day: e.day + (start.day - from.day), ..e }
        });
        Self { start, end }
    }
}

impl Repeat {
    pub fn of(cookies: &str) -> Option<Self> {
        let m = REPEATER.captures(cookies).ok()??;
        let kind = ["+", "++", ".+"].into_iter().find(|k| *k == m.get(1).map_or("", |k| k.as_str()))?;
        let n = m.get(2)?.as_str().parse().ok().filter(|n| *n > 0)?;
        Some(Self { kind, n, unit: m.get(3)?.as_str().chars().next()? })
    }

    pub fn org(&self) -> String {
        format!("{}{}{}", self.kind, self.n, self.unit)
    }

    pub fn words(&self) -> String {
        let unit = match self.unit {
            'h' => "hour",
            'd' => "day",
            'w' => "week",
            'm' => "month",
            _ => "year",
        };
        let every = if self.n == 1 { format!("Every {unit}") } else { format!("Every {} {unit}s", self.n) };
        match self.kind {
            "++" => format!("{every}, skipping missed ones"),
            ".+" => format!("{every} from when it\u{2019}s done"),
            _ => every,
        }
    }

    /// Cookies with another repeater, or none; a warning stays after it.
    pub fn put(cookies: &str, repeat: Option<Self>) -> String {
        let rest = REPEATER.replace_all(cookies, " ");
        repeat.map(|r| r.org()).into_iter().chain(rest.split_whitespace().map(str::to_string)).collect::<Vec<_>>().join(" ")
    }
}

/// `text` with every stamp that repeats moved on, as Emacs moves them when a task is done. `None` when none does.
pub fn move_on(text: &str, now: NaiveDateTime) -> Option<String> {
    let mut moved = false;
    let out = STAMPS.replace_all(text, |m: &fancy_regex::Captures| {
        let stamp = m.get(0).map_or("", |m| m.as_str());
        let next = When::read(stamp).and_then(|(when, cookies)| Some(when.repeated(Repeat::of(&cookies)?, now).org(&cookies)));
        moved |= next.is_some();
        next.unwrap_or_else(|| stamp.to_string())
    });
    moved.then(|| out.into_owned())
}

// --- dates in words ------------------------------------------------------------------

/// A time as typed in a field for one: `14:00`, `14`, `1430`, `14h30`, `2pm`.
pub fn read_time(text: &str) -> Option<NaiveTime> {
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,2})(?:[:.h]?(\d{2})|[:.h](\d))?[:.h]?(am|pm)?$").expect("a pattern"));
    let s: String = text.to_lowercase().split_whitespace().collect();
    let m = CLOCK.captures(&s).ok()??;
    let num = |i: usize| m.get(i).and_then(|x| x.as_str().parse::<u32>().ok());
    let (mut h, min) = (num(1)?, num(2).or(num(3).map(|tens| tens * 10)).unwrap_or(0));
    if let Some(half) = m.get(4) {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if half.as_str() == "pm" { 12 } else { 0 };
    }
    NaiveTime::from_hms_opt(h, min, 0)
}

/// A time that can't be a day's number: it has a colon, an `h`, or am or pm.
fn said_time(text: &str) -> Option<NaiveTime> {
    match text {
        "noon" | "meio-dia" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" | "meia-noite" => return NaiveTime::from_hms_opt(0, 0, 0),
        _ => {}
    }
    // `12 1pm` is a day and a time.
    if text.split_once(' ').is_some_and(|(_, half)| half != "am" && half != "pm") {
        return None;
    }
    (text.contains(':') || text.contains('h') || text.ends_with("am") || text.ends_with("pm")).then(|| read_time(text)).flatten()
}

fn said_times(text: &str) -> Option<(NaiveTime, Option<NaiveTime>)> {
    let text = ["at ", "from ", "as ", "das "].iter().find_map(|w| text.strip_prefix(w)).unwrap_or(text);
    if let Some(t) = said_time(text) {
        return Some((t, None));
    }
    [" - ", " to ", "-"].iter().find_map(|by| {
        let (a, b) = text.split_once(by)?;
        Some((said_time(a.trim())?, Some(said_time(b.trim())?)))
    })
}

fn weekday(word: &str) -> Option<Weekday> {
    let word = word.strip_suffix("-feira").unwrap_or(word);
    let i = [
        ["monday", "mon", "segunda", ""], ["tuesday", "tue", "tues", "terca"], ["wednesday", "wed", "quarta", ""], ["thursday", "thu", "thurs", "quinta"],
        ["friday", "fri", "sexta", ""], ["saturday", "sat", "sabado", ""], ["sunday", "sun", "domingo", ""],
    ].iter().position(|names| !word.is_empty() && names.contains(&word))?;
    Weekday::try_from(i as u8).ok()
}

fn month(word: &str) -> Option<u32> {
    const EN: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    const PT: [&str; 12] = ["janeiro", "fevereiro", "marco", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    let w = word.trim_end_matches(['.', ',']);
    (0..12).find(|i| w == EN[*i] || w == PT[*i] || (w.len() == 3 && (EN[*i].starts_with(w) || PT[*i].starts_with(w))) || (w == "sept" && *i == 8)).map(|i| i as u32 + 1)
}

/// A day of a month, `12`, `12th`.
fn number(word: &str) -> Option<u32> {
    let w = word.trim_end_matches(',');
    let w = ["st", "nd", "rd", "th"].iter().find_map(|s| w.strip_suffix(s)).unwrap_or(w);
    (w.len() <= 2).then(|| w.parse().ok()).flatten()
}

/// The coming one: this year's, or the next when it is past.
fn coming(day: u32, month: u32, year: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    match year {
        Some(y) => NaiveDate::from_ymd_opt(y, month, day),
        None => (0..8).filter_map(|n| NaiveDate::from_ymd_opt(today.year() + n, month, day)).find(|d| *d >= today),
    }
}

fn said_day(text: &str, now: NaiveDateTime) -> Option<NaiveDate> {
    let today = now.date();
    let on = |n: i64| today.checked_add_signed(Duration::days(n));
    match text {
        "today" | "hoje" => return Some(today),
        "tomorrow" | "amanha" => return on(1),
        "yesterday" | "ontem" => return on(-1),
        "depois de amanha" => return on(2),
        "next week" | "semana que vem" | "proxima semana" => return on(7),
        "last week" => return on(-7),
        _ => {}
    }
    let words: Vec<&str> = text.split(' ').filter(|w| !["of", "de"].contains(w)).collect();
    let ahead = |d: Weekday| i64::from((d.num_days_from_monday() + 7 - today.weekday().num_days_from_monday()) % 7);
    let next = |d: Weekday| on(if ahead(d) == 0 { 7 } else { ahead(d) });
    let days = |n: &str, unit: &str| {
        let n = if ["a", "one", "um", "uma"].contains(&n) { 1 } else { n.parse::<i64>().ok().filter(|n| *n < 5000)? };
        match unit {
            "day" | "days" | "dia" | "dias" => Some(n),
            "week" | "weeks" | "semana" | "semanas" => Some(n * 7),
            _ => None,
        }
    };
    let year = |w: &str| (w.len() == 4).then(|| w.parse::<i32>().ok()).flatten();
    match words[..] {
        ["last", d] => return on(match ahead(weekday(d)?) { 0 => -7, n => n - 7 }),
        ["next" | "proxima" | "proximo", d] => return next(weekday(d)?),
        [d, "que", "vem"] => return next(weekday(d)?),
        ["in" | "em" | "dentro", n, unit] | ["daqui", "a", n, unit] => return on(days(n, unit)?),
        [n, unit, "ago"] => return on(-days(n, unit)?),
        ["this", d] | [d] if weekday(d).is_some() => {
            // The day itself, until its noon is past.
            let d = weekday(d)?;
            return if ahead(d) == 0 && now.hour() < 12 { Some(today) } else { next(d) };
        }
        [m] if month(m).is_some() => return coming(1, month(m)?, None, today),
        [d, m] if number(d).is_some() && month(m).is_some() => return coming(number(d)?, month(m)?, None, today),
        [m, d] if number(d).is_some() && month(m).is_some() => return coming(number(d)?, month(m)?, None, today),
        [d, m, y] if number(d).is_some() && month(m).is_some() => return coming(number(d)?, month(m)?, Some(year(y)?), today),
        [m, d, y] if number(d).is_some() && month(m).is_some() => return coming(number(d)?, month(m)?, Some(year(y)?), today),
        [_] => {}
        _ => return None,
    }
    if let Ok(d) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return (text.len() == 10).then_some(d);
    }
    // The day first, as Portugal writes it.
    let parts: Vec<&str> = text.split(['/', '.']).collect();
    match parts[..] {
        [d, m] if text.contains('/') => coming(number(d)?, m.parse().ok()?, None, today),
        [d, m, y] => coming(number(d)?, m.parse().ok()?, Some(if y.len() == 2 { 2000 + y.parse::<i32>().ok()? } else { year(y)? }), today),
        _ => None,
    }
}

/// The date `text` says and nothing else: a day, a moment, or a span of two, in English or Portuguese.
pub fn read_words(text: &str, now: NaiveDateTime) -> Option<When> {
    let plain = |c: char| match c {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' => 'u',
        'ç' => 'c',
        '\u{2013}' => '-',
        c => c,
    };
    let s = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ").chars().map(plain).collect::<String>();
    if s.is_empty() || s.len() > 60 {
        return None;
    }
    if let Some(d) = said_day(&s, now) {
        return Some(When::day(d));
    }
    let timed = |day: NaiveDate, (from, to): (NaiveTime, Option<NaiveTime>)| {
        let end = to.map(|t| Point { day: if t < from { day + Duration::days(1) } else { day }, time: Some(t) });
        When::new(Point { day, time: Some(from) }, end)
    };
    if let Some(times) = said_times(&s) {
        // A time alone is the next one there is.
        return Some(timed(if times.0 > now.time() { now.date() } else { now.date() + Duration::days(1) }, times));
    }
    for (i, _) in s.match_indices(' ') {
        let (a, b) = (&s[..i], &s[i + 1..]);
        if let Some((day, times)) = said_day(a, now).zip(said_times(b)).or_else(|| said_day(b, now).zip(said_times(a))) {
            return Some(timed(day, times));
        }
    }
    for by in [" - ", " to ", " a ", "-"] {
        let Some((a, b)) = s.split_once(by) else { continue };
        let (start, end) = match (said_day(a, now), said_day(b, now)) {
            (Some(a), Some(b)) => (a, if b <= a { b + Duration::days(7) } else { b }),
            // `12-15 october`, `october 12 - 15`
            (None, Some(end)) => (end.with_day(number(a)?)?, end),
            (Some(start), None) => (start, start.with_day(number(b)?)?),
            _ => continue,
        };
        return Some(When::new(Point::on(start), Some(Point::on(end))));
    }
    None
}

/// A repeat said in `text`, `every 2 weeks`, and the text left without it.
pub fn read_repeat(text: &str) -> (String, Option<Repeat>) {
    static SAID: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        let unit = "(days?|weeks?|months?|years?|dias?|semanas?|m[eê]s|meses|anos?)";
        [format!(r"(?i)(?:^|\s)every\s+(?:(\d{{1,2}})\s+)?{unit}(?=\s|$)"), format!(r"(?i)(?:^|\s)tod[oa]s\s+[oa]s()\s+{unit}(?=\s|$)"), format!(r"(?i)(?:^|\s)de\s+(\d{{1,2}})\s+em\s+\1\s+{unit}(?=\s|$)"), format!(r"(?i)(?:^|\s)(?:a\s+)?cada\s+(?:(\d{{1,2}})\s+)?{unit}(?=\s|$)")]
            .iter()
            .map(|p| Regex::new(p).expect("a pattern"))
            .collect()
    });
    for re in SAID.iter() {
        let Ok(Some(m)) = re.captures(text) else { continue };
        let n = m.get(1).and_then(|n| n.as_str().parse().ok()).unwrap_or(1);
        let unit = match m.get(2).map_or('d', |u| u.as_str().to_lowercase().chars().next().unwrap_or('d')) {
            'w' | 's' => 'w',
            'm' => 'm',
            'y' | 'a' => 'y',
            _ => 'd',
        };
        let Some(all) = m.get(0).filter(|_| n > 0) else { continue };
        let rest = format!("{} {}", &text[..all.start()], &text[all.end()..]);
        return (rest.split_whitespace().collect::<Vec<_>>().join(" "), Some(Repeat { kind: "+", n, unit }));
    }
    (text.trim().to_string(), None)
}
