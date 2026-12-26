//! The functions on text, and TEXT's formats
//! (`packages/shared/src/formula/{text-functions,text-pieces,text-format}.ts`).
//! Positions count as a spreadsheet's do, in UTF-16.

use super::eval::{Arg, Ask, Call};
use super::functions::wildcard;
use super::value::{Day, Fail, Got, Value, marks, num, read_number, round, text};
use chrono::Datelike;
use fancy_regex::{Captures, Regex, escape};

const LONGEST: usize = 100_000;

fn said(c: &Call, i: usize) -> Got<String> {
    match c.value(i) {
        Value::Fail(f) => Err(f),
        v => Ok(v.write()),
    }
}

fn count(c: &Call, i: usize, least: f64, usual: f64) -> Got<f64> {
    if !c.has(i) {
        return Ok(usual);
    }
    let n = c.value(i).number()?.trunc();
    if n < least { Err(Fail::BadCount) } else { Ok(n) }
}

fn length(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The part of a text from one position up to another.
fn cut(s: &str, from: f64, to: f64) -> String {
    let all: Vec<u16> = s.encode_utf16().collect();
    let at = |n: f64| (n.max(0.0) as usize).min(all.len());
    String::from_utf16_lossy(&all[at(from)..at(to).max(at(from))])
}

/// The byte a position stands at.
fn byte(s: &str, at: usize) -> usize {
    let mut left = at;
    for (i, c) in s.char_indices() {
        if left == 0 {
            return i;
        }
        left = left.saturating_sub(c.len_utf16());
    }
    s.len()
}

fn joined(c: &Call, from: usize, skip: bool, by: &str) -> Got<Value> {
    let mut out: Vec<String> = vec![];
    for i in (from..c.args.len()).filter(|i| c.has(*i)) {
        let items = match c.ask(i, Ask::Either) {
            Arg::One { value, .. } => vec![value],
            Arg::Many(l) => l.items.to_vec(),
        };
        for v in items {
            if let Value::Fail(f) = v {
                return Err(f);
            }
            out.push(v.write());
        }
    }
    out.retain(|s| !(skip && s.is_empty()));
    Ok(text(out.join(by)))
}

fn position(c: &Call, find: impl Fn(&str, &str) -> Option<usize>) -> Got<Value> {
    let (needle, within, start) = (said(c, 0)?, said(c, 1)?, count(c, 2, 1.0, 1.0)?);
    if start > length(&within) as f64 + 1.0 {
        return Err(Fail::BadCount);
    }
    let from = byte(&within, start as usize - 1);
    let at = from + find(&needle, &within[from..]).ok_or(Fail::NotFound)?;
    Ok(num(length(&within[..at]) as f64 + 1.0))
}

fn words(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        if c.is_alphabetic() && !inside { out.extend(c.to_uppercase()) } else { out.extend(c.to_lowercase()) }
        inside = c.is_alphabetic();
    }
    out
}

fn pattern(p: &str, flags: &str) -> Got<Regex> {
    Regex::new(&if flags.contains('i') { format!("(?i){p}") } else { p.to_string() }).map_err(|_| Fail::BadPattern)
}

fn regex(c: &Call) -> Got<Value> {
    let (s, p) = (said(c, 0)?, said(c, 1)?);
    let to = if c.has(2) { Some(said(c, 2)?) } else { None };
    let (nth, flags) = match c.value(3) {
        _ if !c.has(3) => (1.0, String::new()),
        Value::Fail(f) => return Err(f),
        Value::Number(n) if n == 0.0 || n.fract() != 0.0 => return Err(Fail::BadCount),
        Value::Number(n) => (n, String::new()),
        Value::Text(t) if t.chars().all(|c| matches!(c, 'g' | 'i')) => (1.0, t),
        _ => return Err(Fail::BadPattern),
    };
    let found: Vec<Captures> = pattern(&p, &flags)?.captures_iter(&s).collect::<Result<_, _>>().map_err(|_| Fail::BadPattern)?;
    let at = if nth > 0.0 { nth - 1.0 } else { found.len() as f64 + nth };
    let chosen = if at < 0.0 { None } else { found.get(at as usize) };
    let Some(to) = to else { return Ok(text(chosen.and_then(|m| m.get(0)).ok_or(Fail::NoMatch)?.as_str())) };
    let mut out = String::new();
    let mut end = 0;
    let each: Vec<&Captures> = if flags.contains('g') { found.iter().collect() } else { chosen.into_iter().collect() };
    for m in each {
        let Some(whole) = m.get(0) else { continue };
        out.push_str(&s[end..whole.start()]);
        let mut chars = to.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek().copied()) {
                ('$', Some('$')) => {
                    out.push('$');
                    chars.next();
                }
                ('$', Some(d)) if d.is_ascii_digit() => {
                    out.push_str(m.get(d as usize - '0' as usize).map_or("", |g| g.as_str()));
                    chars.next();
                }
                _ => out.push(c),
            }
        }
        end = whole.end();
    }
    Ok(text(out + &s[end..]))
}

/// Whether a match mode asks for capitals to be no matter.
fn any_case(c: &Call, i: usize) -> Got<bool> {
    match count(c, i, 0.0, 0.0)? {
        n if n > 1.0 => Err(Fail::BadCount),
        n => Ok(n == 1.0),
    }
}

fn literal(s: &str, any_case: bool) -> Got<Regex> {
    pattern(&escape(s), if any_case { "i" } else { "" })
}

/// Where a delimiter's instance starts and ends, counted from the end when below zero.
fn delimiter(c: &Call) -> Got<(String, usize, usize)> {
    let (s, d) = (said(c, 0)?, said(c, 1)?);
    let (nth, any) = (count(c, 2, f64::MIN, 1.0)?, any_case(c, 3)?);
    if nth == 0.0 {
        return Err(Fail::BadCount);
    }
    if d.is_empty() {
        let at = if nth > 0.0 { 0 } else { s.len() };
        return Ok((s, at, at));
    }
    let found: Vec<(usize, usize)> = literal(&d, any)?.find_iter(&s).flatten().map(|m| (m.start(), m.end())).collect();
    let at = if nth > 0.0 { nth - 1.0 } else { found.len() as f64 + nth };
    let (from, to) = *found.get(if at < 0.0 { usize::MAX } else { at as usize }).ok_or(Fail::NoMatch)?;
    Ok((s, from, to))
}

pub fn one(name: &str, c: &Call) -> Got<Value> {
    Ok(match name {
        "LEN" => num(length(&said(c, 0)?) as f64),
        "LEFT" => text(cut(&said(c, 0)?, 0.0, count(c, 1, 0.0, 1.0)?)),
        "RIGHT" => {
            let (s, n) = (said(c, 0)?, count(c, 1, 0.0, 1.0)?);
            text(cut(&s, length(&s) as f64 - n, f64::MAX))
        }
        "MID" => {
            let (s, from, n) = (said(c, 0)?, count(c, 1, 1.0, 1.0)?, count(c, 2, 0.0, 0.0)?);
            text(cut(&s, from - 1.0, from - 1.0 + n))
        }
        "UPPER" => text(said(c, 0)?.to_uppercase()),
        "LOWER" => text(said(c, 0)?.to_lowercase()),
        "PROPER" => text(words(&said(c, 0)?)),
        "TRIM" => text(said(c, 0)?.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")),
        "CONCAT" => joined(c, 0, false, "")?,
        "TEXTJOIN" => {
            let by = said(c, 0)?;
            joined(c, 2, c.value(1).yes()?, &by)?
        }
        "FIND" => position(c, |n, s| s.find(n))?,
        "SEARCH" => position(c, |n, s| {
            let p = Regex::new(&format!("(?is){}", wildcard(n).unwrap_or_else(|| escape(n).into_owned()))).ok()?;
            p.find(s).ok()?.map(|m| m.start())
        })?,
        "SUBSTITUTE" => {
            let (s, old, new, nth) = (said(c, 0)?, said(c, 1)?, said(c, 2)?, count(c, 3, 1.0, 0.0)?);
            if old.is_empty() {
                text(s)
            } else if nth == 0.0 {
                text(s.replace(&old, &new))
            } else {
                match s.match_indices(&old).nth(nth as usize - 1) {
                    Some((at, _)) => text(format!("{}{new}{}", &s[..at], &s[at + old.len()..])),
                    None => text(s),
                }
            }
        }
        "REPLACE" => {
            let (s, from, n, new) = (said(c, 0)?, count(c, 1, 1.0, 1.0)?, count(c, 2, 0.0, 0.0)?, said(c, 3)?);
            text(format!("{}{new}{}", cut(&s, 0.0, from - 1.0), cut(&s, from - 1.0 + n, f64::MAX)))
        }
        "EXACT" => Value::Bool(said(c, 0)? == said(c, 1)?),
        "REPT" => {
            let (s, n) = (said(c, 0)?, count(c, 1, 0.0, 0.0)?);
            if length(&s) as f64 * n > LONGEST as f64 {
                return Err(Fail::OutOfRange);
            }
            text(if s.is_empty() { s } else { s.repeat(n as usize) })
        }
        "TEXT" => {
            let format = said(c, 1)?;
            text(formatted(&c.value(0), &format)?)
        }
        "VALUE" => match c.value(0) {
            v @ (Value::Number(_) | Value::Date(_)) => v,
            Value::Text(s) => {
                if let Some(d) = Day::read(&s) {
                    return Ok(Value::Date(d));
                }
                match s.trim_end().strip_suffix('%') {
                    Some(p) => num(read_number(p.trim_end()).ok_or(Fail::NotNumber)? / 100.0),
                    None => num(read_number(&s).ok_or(Fail::NotNumber)?),
                }
            }
            v => num(v.number()?),
        },
        "REGEX" => regex(c)?,
        "TEXTBEFORE" => delimiter(c).map(|(s, from, _)| text(&s[..from]))?,
        "TEXTAFTER" => delimiter(c).map(|(s, _, to)| text(&s[to..]))?,
        _ => return Err(Fail::Name),
    })
}

pub fn list(name: &str, c: &Call) -> Got<Arg> {
    let (s, by) = (said(c, 0)?, said(c, 1)?);
    Ok(Arg::many(match name {
        "TEXTSPLIT" => {
            let skip = if c.has(2) { c.value(2).yes()? } else { false };
            let split = literal(&by, any_case(c, 3)?)?;
            if by.is_empty() {
                return Err(Fail::WrongType);
            }
            let mut out = vec![];
            let mut at = 0;
            for m in split.find_iter(&s).flatten() {
                out.push(&s[at..m.start()]);
                at = m.end();
            }
            out.push(&s[at..]);
            out.into_iter().filter(|p| !(skip && p.is_empty())).map(text).collect()
        }
        "REGEXALL" => {
            let flags = if c.has(2) { said(c, 2)? } else { String::new() };
            if !matches!(&*flags, "" | "i") {
                return Err(Fail::BadPattern);
            }
            pattern(&by, &flags)?.find_iter(&s).map(|m| m.map(|m| text(m.as_str())).map_err(|_| Fail::BadPattern)).collect::<Got<_>>()?
        }
        _ => return Err(Fail::Name),
    }))
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Said(String),
    /// A run of one of the format's own letters.
    Code(String),
}

/// A format cut at its semicolons: above zero, below it, and zero.
fn sections(f: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in f.chars() {
        if c == ';' && !quoted && !escaped {
            out.push(String::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped && !quoted;
        if let Some(s) = out.last_mut() {
            s.push(c);
        }
    }
    out
}

fn pieces(s: &str) -> Got<Vec<Piece>> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let low = c.to_ascii_lowercase();
        let half = ["am/pm", "a/p"].into_iter().find(|h| rest.get(..h.len()).is_some_and(|r| r.eq_ignore_ascii_case(h)));
        let n = if let Some(end) = rest.strip_prefix('"').and_then(|r| r.find('"')) {
            out.push(Piece::Said(rest[1..=end].to_string()));
            end + 2
        } else if c == '\\' && rest.len() > 1 {
            let next = rest[1..].chars().next().unwrap_or(' ');
            out.push(Piece::Said(next.to_string()));
            1 + next.len_utf8()
        } else if let Some(h) = half {
            out.push(Piece::Code(h.to_string()));
            h.len()
        } else if "0#ymdhs".contains(low) {
            let same = |d: char| if "0#".contains(c) { "0#".contains(d) } else { d.to_ascii_lowercase() == low };
            let end = rest.find(|d| !same(d)).unwrap_or(rest.len());
            out.push(Piece::Code(rest[..end].to_lowercase()));
            end
        } else if c == '%' {
            out.push(Piece::Code("%".into()));
            1
        } else if " -/:.,()$€£+".contains(c) {
            out.push(Piece::Said(c.to_string()));
            c.len_utf8()
        } else {
            return Err(Fail::BadFormat);
        };
        rest = &rest[n..];
    }
    Ok(out)
}

fn is_date(section: &str) -> bool {
    let mut quoted = false;
    let mut chars = section.chars();
    let mut plain = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if !quoted => drop(chars.next()),
            c if !quoted => plain.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    plain.contains(['y', 'm', 'd', 'h', 's']) || plain.contains("a/p")
}

fn write_date(d: Day, section: &str) -> Got<String> {
    let list = pieces(section)?;
    let date = d.date().ok_or(Fail::OutOfRange)?;
    let minutes = d.minutes.unwrap_or(0);
    let hour = minutes / 60;
    let twelve = list.iter().any(|p| matches!(p, Piece::Code(c) if c.contains('/')));
    let shown = if twelve { (hour + 11) % 12 + 1 } else { hour };
    // An `m` beside hours or seconds is minutes, with only colons between.
    let beside = |mut at: Box<dyn Iterator<Item = &Piece> + '_>, letter: char| {
        matches!(at.find(|p| **p != Piece::Said(":".into())), Some(Piece::Code(c)) if c.starts_with(letter))
    };
    let mut out = String::new();
    for (i, p) in list.iter().enumerate() {
        let code = match p {
            Piece::Said(s) => {
                out.push_str(s);
                continue;
            }
            Piece::Code(c) => c.as_str(),
        };
        let is_minutes = matches!(code, "m" | "mm") && (beside(Box::new(list[..i].iter().rev()), 'h') || beside(Box::new(list[i + 1..].iter()), 's'));
        out.push_str(&match code {
            "mm" if is_minutes => format!("{:02}", minutes % 60),
            "m" if is_minutes => (minutes % 60).to_string(),
            "yyyy" => format!("{:04}", date.year()),
            "yy" => format!("{:02}", date.year() % 100),
            "mmmm" => date.format("%B").to_string(),
            "mmm" => date.format("%b").to_string(),
            "mm" => date.format("%m").to_string(),
            "m" => date.month().to_string(),
            "dddd" => date.format("%A").to_string(),
            "ddd" => date.format("%a").to_string(),
            "dd" => date.format("%d").to_string(),
            "d" => date.day().to_string(),
            "hh" => format!("{shown:02}"),
            "h" => shown.to_string(),
            "ss" => "00".into(),
            "s" => "0".into(),
            "am/pm" => if hour < 12 { "AM" } else { "PM" }.into(),
            "a/p" => if hour < 12 { "A" } else { "P" }.into(),
            _ => return Err(Fail::BadFormat),
        });
    }
    Ok(out)
}

fn write_digits(n: f64, section: &str) -> Got<String> {
    let list = pieces(section)?;
    let digits = |p: Option<&Piece>| matches!(p, Some(Piece::Code(c)) if c.starts_with(['0', '#']));
    let said = |i: usize, s: &str| matches!(list.get(i), Some(Piece::Said(l)) if l == s);
    let code = |p: &Piece| if let Piece::Code(c) = p { c.clone() } else { String::new() };
    if list.iter().any(|p| !matches!(&*code(p), "" | "%") && !digits(Some(p))) {
        return Err(Fail::BadFormat);
    }
    let first = list.iter().position(|p| digits(Some(p)));
    let last = list.iter().rposition(|p| digits(Some(p)));
    let point = (0..list.len()).find(|i| said(*i, ".") && ((*i > 0 && digits(list.get(i - 1))) || digits(list.get(i + 1))));
    let split = point.unwrap_or(list.len());
    let zeros = |of: &[Piece]| of.iter().map(|p| code(p).matches('0').count()).sum::<usize>();
    let most: usize = list[split..].iter().filter(|p| digits(Some(p))).map(|p| code(p).len()).sum();
    let least = zeros(&list[split..]);
    let scale = last.map_or(0, |l| (l + 1..).take_while(|i| said(*i, ",")).count());
    let inside = |i: usize| first.is_some_and(|f| i > f) && last.is_some_and(|l| i < l);
    let group = (0..list.len()).any(|i| said(i, ",") && inside(i));
    let percent = list.iter().filter(|p| code(p) == "%").count();
    let scaled = n.abs() * 100f64.powi(percent as i32) / 1000f64.powi(scale as i32);
    if !scaled.is_finite() || scaled >= 1e21 {
        return Err(Fail::OutOfRange);
    }
    let fixed = format!("{:.most$}", round(scaled, most as f64));
    let (whole, frac) = fixed.split_once('.').unwrap_or((&fixed, ""));
    let mut frac = frac.to_string();
    while frac.len() > least && frac.ends_with('0') {
        frac.pop();
    }
    let comma = marks().decimal == ',';
    let wide = zeros(&list[..split]);
    let mut whole = whole.trim_start_matches('0').to_string();
    if whole.is_empty() && wide > 0 {
        whole.push('0');
    }
    whole = format!("{whole:0>wide$}");
    if group {
        let n = whole.len();
        whole = whole.char_indices().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(if comma { '.' } else { ',' }).into_iter().chain([c])).collect();
    }
    let body = if point.is_some() { format!("{whole}{}{frac}", marks().decimal) } else { whole };
    let mut out = String::new();
    for (i, p) in list.iter().enumerate() {
        match p {
            Piece::Code(c) if c == "%" => out.push('%'),
            Piece::Code(_) if Some(i) == first => out.push_str(&body),
            Piece::Code(_) => {}
            Piece::Said(_) if Some(i) == point || (said(i, ",") && (inside(i) || last.is_some_and(|l| i > l && i <= l + scale))) => {}
            Piece::Said(s) => out.push_str(s),
        }
    }
    Ok(if first.is_none() { out + &body } else { out })
}

fn formatted(given: &Value, format: &str) -> Got<String> {
    let all = sections(format);
    if *given == Value::Empty && is_date(all.get(2).unwrap_or(&all[0])) {
        return Ok(String::new());
    }
    let n = match given {
        Value::Fail(f) => return Err(*f),
        Value::Date(d) if is_date(&all[0]) => return write_date(*d, &all[0]),
        Value::Date(_) => return Err(Fail::WrongType),
        Value::Text(s) => match read_number(s) {
            Some(n) => n,
            None => return Ok(s.clone()),
        },
        v => v.number()?,
    };
    let below = all.get(1);
    let section = if n < 0.0 { below } else if n == 0.0 { all.get(2) } else { None }.unwrap_or(&all[0]);
    if is_date(section) {
        return Err(Fail::WrongType);
    }
    let written = write_digits(n, section)?;
    Ok(if n < 0.0 && below.is_none_or(String::is_empty) { format!("-{written}") } else { written })
}
