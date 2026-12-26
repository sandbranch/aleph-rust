//! What a formula works with: numbers, text, yes or no, days, errors, and how
//! each is read and written (`packages/shared/src/formula/{values,numbers,coerce}.ts`).

use crate::search;
use chrono::{Datelike, NaiveDate};
use std::cell::Cell;
use std::cmp::Ordering;

/// A day counted from 1970-01-01, and the minutes into it when it has a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    pub day: i64,
    pub minutes: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    Parse,
    Arguments,
    Name,
    NotNumber,
    ListAsValue,
    WrongType,
    NotBlock,
    DivZero,
    ListsDiffer,
    Trashed,
    Cycle,
    FieldGone,
    UnknownField,
    PerNode,
    PerRow,
    NoAncestor,
    Untagged,
    NotALevel,
    BadCount,
    NotFound,
    NoMatch,
    BadPattern,
    BadFormat,
    NotANode,
    NotNodes,
    BadOrder,
    OutOfRange,
    /// A tag's formula for its rows' text that reads more than the row.
    Beyond,
}

impl Fail {
    pub fn code(self) -> &'static str {
        match self {
            Self::Parse | Self::Arguments => "#ERROR!",
            Self::Name | Self::UnknownField => "#NAME?",
            Self::DivZero => "#DIV/0!",
            Self::Trashed | Self::Cycle | Self::FieldGone | Self::NoAncestor | Self::Untagged => "#REF!",
            Self::NotALevel | Self::OutOfRange => "#NUM!",
            Self::NoMatch => "#N/A",
            _ => "#VALUE!",
        }
    }

    /// Aleph's own words for what went wrong.
    pub fn words(self) -> &'static str {
        match self {
            Self::Parse => "This formula isn’t finished, or something in it can’t be read.",
            Self::Arguments => "A function here is given too many or too few values.",
            Self::Name => "A word here isn’t a function or a word formulas know.",
            Self::NotNumber => "A value here isn’t a number. Link a node that holds one.",
            Self::ListAsValue => "A list is here where one value goes. SUM(…) adds it up, and COUNT(…) counts it.",
            Self::WrongType => "A value here can’t be used this way, such as a date multiplied.",
            Self::NotBlock => "A web or file link holds no value.",
            Self::DivZero => "This formula divides by zero.",
            Self::ListsDiffer => "Two lists here differ in length. Give them the same number of items.",
            Self::Trashed => "A node this formula links to is in the Trash. Bring it back, or link another.",
            Self::Cycle => "This formula reads its own value, through the formulas it links.",
            Self::FieldGone => "A property this formula reads is in the Trash. Bring it back, or link another.",
            Self::UnknownField => "A name in brackets isn’t linked to a property. Type it again and pick it from the list.",
            Self::PerNode => "A property’s formula here works out a value for each node, so it has none of its own.",
            Self::PerRow => "A tag’s text formula builds each row’s text, so it has no value of its own.",
            Self::NoAncestor => "Fewer levels are above this node than this formula counts. Use a smaller count.",
            Self::Untagged => "No node above this one carries the tag. Tag one, or move this node under one.",
            Self::NotALevel => "ANCESTOR takes a whole number of levels, 1 or more: 1 is the parent.",
            Self::BadCount => "A count or position here is too low. Counts start at 0 and positions at 1.",
            Self::NotFound => "The text this looks for isn’t in the text it searches. IFERROR(…) gives a fallback.",
            Self::NoMatch => "The pattern matches nothing in the text. IFERROR(…) gives a fallback.",
            Self::BadPattern => "This pattern or its flags aren’t valid. The flags are g and i.",
            Self::BadFormat => "TEXT doesn’t know this format. Try 0.00, #,##0 or yyyy-mm-dd.",
            Self::NotANode => "A node goes here: a link, THIS, PARENT or ANCESTOR(…).",
            Self::NotNodes => "A property is read on nodes. This list holds plain values.",
            Self::BadOrder => "A sort order is 1, smallest first, or -1, largest first.",
            Self::Beyond => "A tag’s text formula reads only the row it builds, and something here reads beyond it. Take it out.",
            Self::OutOfRange => "The result is too large to hold, or isn’t a number.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    Bool(bool),
    Date(Day),
    Fail(Fail),
    Empty,
}

pub type Got<T> = Result<T, Fail>;

impl From<Fail> for Value {
    fn from(f: Fail) -> Self {
        Self::Fail(f)
    }
}

impl From<Got<Value>> for Value {
    fn from(g: Got<Value>) -> Self {
        g.unwrap_or_else(Self::Fail)
    }
}

pub fn num(n: f64) -> Value {
    if n.is_finite() { Value::Number(if n == 0.0 { 0.0 } else { n }) } else { Fail::OutOfRange.into() }
}

pub fn text(s: impl Into<String>) -> Value {
    Value::Text(s.into())
}

/// How a workspace writes numbers: the mark of their decimals, and the one between a function's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marks {
    pub decimal: char,
    pub between: char,
}

impl Marks {
    /// As the files have them, whatever the workspace shows.
    pub const FILE: Self = Self { decimal: '.', between: ';' };
}

impl Default for Marks {
    fn default() -> Self {
        Self { decimal: '.', between: ',' }
    }
}

thread_local! {
    // Every value read or shown needs them, down to a number in a list's text.
    static MARKS: Cell<Marks> = const { Cell::new(Marks { decimal: '.', between: ',' }) };
}

/// The marks of the workspace this thread works on.
pub fn marks() -> Marks {
    MARKS.get()
}

pub fn use_marks(m: Marks) {
    MARKS.set(m);
}

/// Numbers a few last bits apart are one, as in a spreadsheet: 0.1 + 0.2 is 0.3.
pub fn near(a: f64, b: f64) -> bool {
    const CLOSE: f64 = 1.0 / (16_777_216.0 * 16_777_216.0);
    if a == b {
        return true;
    }
    if a == 0.0 || b == 0.0 {
        return false;
    }
    let d = (a - b).abs();
    d.is_finite() && d < a.abs() * CLOSE && d < b.abs() * CLOSE
}

pub fn add(a: f64, b: f64) -> f64 {
    if a * b < 0.0 && near(a, -b) { 0.0 } else { a + b }
}

pub fn subtract(a: f64, b: f64) -> f64 {
    if a * b > 0.0 && near(a, b) { 0.0 } else { a - b }
}

pub fn order(a: f64, b: f64) -> Ordering {
    if near(a, b) { Ordering::Equal } else { a.partial_cmp(&b).unwrap_or(Ordering::Equal) }
}

/// A number to its 15 digits that mean something.
fn precise(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}

/// Half goes away from zero, on the number as it is shown: 1.005 to two is 1.01.
pub fn round(n: f64, digits: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        return n;
    }
    let factor = 10f64.powf(digits.trunc());
    let scaled = precise(precise(n.abs()) * factor);
    n.signum() * precise((scaled + 0.5).floor() / factor)
}

pub fn write_number(n: f64) -> String {
    let s = digits_of(n);
    if marks().decimal == ',' { s.replace('.', ",") } else { s }
}

fn digits_of(n: f64) -> String {
    let n = precise(n);
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() >= 1e21 || n.abs() < 1e-6 {
        let s = format!("{n:e}");
        return match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}E+{e}"),
            Some((m, e)) => format!("{m}E{e}"),
            None => s,
        };
    }
    format!("{n}")
}

/// The same with a space at each thousand, as Aleph shows it.
pub fn show_number(n: f64) -> String {
    let s = write_number(n);
    let digits = s.trim_start_matches('-');
    let whole = digits.find(['.', ',']).unwrap_or(digits.len());
    if s.contains('E') || whole < 4 {
        return s;
    }
    let mut out = String::from(if n < 0.0 { "-" } else { "" });
    for (i, c) in digits.char_indices() {
        if i > 0 && i < whole && (whole - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

/// A number typed as text: a sign, thousands apart by spaces or the mark that isn't the decimals', a fraction.
pub fn read_number(s: &str) -> Option<f64> {
    let space = |c: char| matches!(c, ' ' | '\u{A0}' | '\u{202F}');
    let s = s.trim_matches(space);
    let (sign, s) = match s.chars().next()? {
        '-' => (-1.0, &s[1..]),
        '+' => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    let decimal = marks().decimal;
    let other = if decimal == ',' { '.' } else { ',' };
    let (whole, part) = s.split_once(decimal).map_or((s, None), |(a, b)| (a, Some(b)));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if part.is_some_and(|p| p.is_empty() || !digits(p)) || (whole.is_empty() && part.is_none()) {
        return None;
    }
    let mut plain = whole.to_string();
    if !digits(whole) {
        let mark = whole.chars().find(|c| !c.is_ascii_digit()).filter(|c| *c == other || space(*c))?;
        let groups: Vec<&str> = whole.split(mark).collect();
        if !(1..=3).contains(&groups[0].len()) || !groups.iter().all(|g| digits(g)) || !groups[1..].iter().all(|g| g.len() == 3) {
            return None;
        }
        plain = groups.concat();
    }
    let n: f64 = format!("{}.{}", if plain.is_empty() { "0" } else { &plain }, part.unwrap_or("0")).parse().ok()?;
    n.is_finite().then_some(sign * n)
}

impl Day {
    pub fn of(d: NaiveDate) -> Self {
        Self { day: i64::from(d.num_days_from_ce()) - 719_163, minutes: None }
    }

    pub fn date(self) -> Option<NaiveDate> {
        NaiveDate::from_num_days_from_ce_opt(i32::try_from(self.day + 719_163).ok()?)
    }

    pub fn number(self) -> f64 {
        self.day as f64 + f64::from(self.minutes.unwrap_or(0)) / 1440.0
    }

    pub fn from_number(n: f64, timed: bool) -> Value {
        if !n.is_finite() || n.abs() > 9e7 {
            return Fail::OutOfRange.into();
        }
        let mut day = n.floor() as i64;
        let mut minutes = ((n - n.floor()) * 1440.0).round() as u32;
        if minutes == 1440 {
            day += 1;
            minutes = 0;
        }
        let d = Self { day, minutes: (timed || minutes != 0).then_some(minutes) };
        if d.date().is_some() { Value::Date(d) } else { Fail::OutOfRange.into() }
    }

    pub fn read(s: &str) -> Option<Self> {
        let s = s.trim();
        (s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }))
            .then(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())?
            .map(Self::of)
    }

    fn write(self) -> String {
        let day = self.date().map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string());
        self.minutes.map_or(day.clone(), |m| format!("{day} {:02}:{:02}", m / 60, m % 60))
    }
}

impl Value {
    pub fn number(&self) -> Got<f64> {
        match self {
            Self::Number(n) => Ok(*n),
            Self::Bool(b) => Ok(f64::from(u8::from(*b))),
            Self::Empty => Ok(0.0),
            Self::Text(s) => read_number(s).ok_or(Fail::NotNumber),
            Self::Date(_) => Err(Fail::WrongType),
            Self::Fail(f) => Err(*f),
        }
    }

    pub fn yes(&self) -> Got<bool> {
        match self {
            Self::Bool(b) => Ok(*b),
            Self::Number(n) => Ok(*n != 0.0),
            Self::Empty => Ok(false),
            Self::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            Self::Text(_) | Self::Date(_) => Err(Fail::WrongType),
            Self::Fail(f) => Err(*f),
        }
    }

    /// As text inside a formula: a day as 2026-12-25, yes as 1.
    pub fn write(&self) -> String {
        match self {
            Self::Number(n) => write_number(*n),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => u8::from(*b).to_string(),
            Self::Date(d) => d.write(),
            Self::Empty => String::new(),
            Self::Fail(f) => f.code().into(),
        }
    }

    /// As a person reads it.
    pub fn show(&self) -> String {
        match self {
            Self::Number(n) => show_number(*n),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            Self::Date(d) => {
                let day = d.date().map_or_else(String::new, |d| d.format("%-d %B %Y").to_string());
                d.minutes.map_or(day.clone(), |m| format!("{day} {:02}:{:02}", m / 60, m % 60))
            }
            v => v.write(),
        }
    }

    pub fn plain(&self) -> Self {
        if let Self::Bool(b) = self { Self::Number(f64::from(u8::from(*b))) } else { self.clone() }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Fail(_) => 3,
            Self::Text(_) => 2,
            Self::Date(_) => 1,
            _ => 0,
        }
    }
}

/// Two texts in the order a person lists them: capitals are no matter, accents
/// are, once the letters are the same.
pub fn compare_text(a: &str, b: &str) -> Ordering {
    let key = |s: &str| {
        let letters: Vec<(u8, char)> = search::fold(s)
            .chars()
            .map(|c| (if c.is_whitespace() { 0 } else if c.is_alphabetic() { 4 } else if c.is_numeric() { 3 } else if "+<=>|~$^`".contains(c) { 2 } else { 1 }, c))
            .collect();
        (letters, s.to_lowercase())
    };
    key(a).cmp(&key(b))
}

pub fn compare(a: &Value, b: &Value) -> Got<Ordering> {
    let zero = |v: &Value| if matches!(v, Value::Text(_)) { text("") } else { Value::Number(0.0) };
    match (&a.plain(), &b.plain()) {
        (Value::Fail(f), _) | (_, Value::Fail(f)) => Err(*f),
        (Value::Empty, Value::Empty) => Ok(Ordering::Equal),
        (Value::Empty, Value::Date(_)) => Ok(Ordering::Less),
        (Value::Date(_), Value::Empty) => Ok(Ordering::Greater),
        (Value::Empty, b) => compare(&zero(b), b),
        (a, Value::Empty) => compare(a, &zero(a)),
        (Value::Date(a), Value::Date(b)) => Ok(order(a.number(), b.number())),
        (Value::Date(_), _) | (_, Value::Date(_)) => Err(Fail::WrongType),
        (Value::Number(a), Value::Number(b)) => Ok(order(*a, *b)),
        (Value::Text(a), Value::Text(b)) => Ok(compare_text(a, b)),
        (Value::Number(_), _) => Ok(Ordering::Less),
        _ => Ok(Ordering::Greater),
    }
}

/// The order a sort puts any two values in, days and texts and errors too.
pub fn sorted(a: &Value, b: &Value) -> Ordering {
    compare(a, b).unwrap_or_else(|_| a.rank().cmp(&b.rank()))
}
