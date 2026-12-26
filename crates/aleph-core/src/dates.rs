//! Ids and the Calendar's names, after `packages/shared/src/block-id.ts` and
//! `calendar-names.ts`.

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime};

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// A new block's id: a UUIDv7, whose first 48 bits are the time it is made, so
/// its drawer needs no `:CREATED:`.
pub fn new_block_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system gives random bytes");
    let ms = Local::now().timestamp_millis().max(0) as u64;
    b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    b[6] = (b[6] & 0x0f) | 0x70;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The time a UUIDv7 holds, in milliseconds.
pub fn time_of_id(id: &str) -> Option<i64> {
    (id.len() == 36 && id.as_bytes()[14] == b'7')
        .then(|| i64::from_str_radix(&format!("{}{}", id.get(..8)?, id.get(9..13)?), 16).ok())
        .flatten()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn timestamp(at: DateTime<Local>) -> String {
    at.format("[%Y-%m-%d %a %H:%M]").to_string()
}

/// `:CREATED:`'s value, or with none its id's time, as something to sort by.
pub fn created_order(created: Option<&str>, id: Option<&str>) -> String {
    if let Some(c) = created {
        let t: String = c.trim_matches(['[', ']']).split(' ').filter(|w| w.starts_with(|c: char| c.is_ascii_digit())).collect::<Vec<_>>().join(" ");
        return t;
    }
    id.and_then(time_of_id)
        .and_then(DateTime::from_timestamp_millis)
        .map(|t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// `2026-10-02 14:00`, or a day alone for its first moment.
pub fn read_moment(text: &str) -> Option<NaiveDateTime> {
    let t = text.trim();
    ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"].iter().find_map(|f| NaiveDateTime::parse_from_str(t, f).ok()).or_else(|| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))
}

/// One `<2026-10-02 Fri 14:00-15:30>`: its first and last points, `2026-10-02T14:00`,
/// and what follows it.
fn read_stamp(text: &str) -> Option<(String, String, &str)> {
    let (inner, rest) = text.strip_prefix('<')?.split_once('>')?;
    let mut words = inner.split_whitespace();
    let day = words.next()?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let time = words.find(|w| w.len() >= 4 && w.as_bytes()[0].is_ascii_digit() && w.contains(':'));
    let point = |t: Option<&str>| t.map_or_else(|| day.to_string(), |t| format!("{day}T{t:0>5}"));
    let (from, to) = time.map_or((None, None), |t| t.split_once('-').map_or((Some(t), Some(t)), |(a, b)| (Some(a), Some(b))));
    Some((point(from), point(to), rest))
}

/// A date value whole, in Org's own writing: its first and last points.
pub fn read_org_date(text: &str) -> Option<(String, String)> {
    let (from, to, rest) = read_stamp(text.trim())?;
    match rest {
        "" => Some((from, to)),
        _ => {
            let (_, end, rest) = read_stamp(rest.strip_prefix("--")?)?;
            rest.is_empty().then_some((from, end))
        }
    }
}

/// A date as a field holds it.
pub fn org_date(d: NaiveDate) -> String {
    d.format("<%Y-%m-%d %a>").to_string()
}

pub fn org_date_label(text: &str) -> Option<String> {
    let (from, to) = read_org_date(text)?;
    let say = |p: &str| {
        let d = NaiveDate::parse_from_str(p.get(..10)?, "%Y-%m-%d").ok()?;
        Some(p.get(11..).map_or_else(|| day_label(d), |t| format!("{}, {t}", day_label(d))))
    };
    let first = say(&from)?;
    Some(if from == to {
        first
    } else if from.get(..10) == to.get(..10) {
        format!("{first} to {}", to.get(11..)?)
    } else {
        format!("{first} to {}", say(&to)?)
    })
}

pub fn year_id(year: i32) -> String {
    format!("00000000-0000-0000-0003-{year:012}")
}

pub fn month_id(d: NaiveDate) -> String {
    format!("00000000-0000-0000-0003-0000{:04}{:02}00", d.year(), d.month())
}

pub fn day_id(d: NaiveDate) -> String {
    format!("00000000-0000-0000-0003-0000{:04}{:02}{:02}", d.year(), d.month(), d.day())
}

pub fn month_heading(d: NaiveDate) -> String {
    format!("{} {}", d.format("%Y-%m"), MONTHS[d.month0() as usize])
}

pub fn day_heading(d: NaiveDate) -> String {
    d.format("%Y-%m-%d %A").to_string()
}

/// The first day of the month a file is named by: `2026-10`.
pub fn read_month(text: &str) -> Option<NaiveDate> {
    let (year, month) = text.split_once('-').filter(|(y, m)| y.len() == 4 && m.len() == 2)?;
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

/// The date a day's heading names: `2026-10-02 Friday`.
pub fn read_day(text: &str) -> Option<NaiveDate> {
    let (date, name) = text.trim().split_once(' ')?;
    if date.len() != 10 || name.is_empty() || !name.chars().all(char::is_alphabetic) {
        return None;
    }
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// A day as a person reads it, its year when it isn't this one.
pub fn day_label(d: NaiveDate) -> String {
    let base = format!("{}, {} {}", d.format("%A"), d.day(), MONTHS[d.month0() as usize]);
    if d.year() == today().year() { base } else { format!("{base} {}", d.year()) }
}

/// The day typed after `@`, in words or numbers.
pub fn read_typed(text: &str) -> Option<NaiveDate> {
    crate::when::read_words(text, Local::now().naive_local()).map(|w| w.start.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_hold_their_time() {
        let id = new_block_id();
        assert!((time_of_id(&id).unwrap() - Local::now().timestamp_millis()).abs() < 5_000);
        assert_eq!(time_of_id("fd000000-0000-4000-a000-000000000001"), None);
    }

    #[test]
    fn the_calendar_names_its_days_as_aleph_does() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        assert_eq!(day_heading(d), "2026-10-02 Friday");
        assert_eq!(month_heading(d), "2026-10 October");
        assert_eq!(day_id(d), "00000000-0000-0000-0003-000020261002");
        assert_eq!(read_day("2026-10-02 Friday"), Some(d));
        assert_eq!(read_day("2026-10-02 in Lisbon"), None);
    }
}
