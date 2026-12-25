//! The functions a formula can call (`packages/shared/src/formula/{functions,list-functions,criteria}.ts`).

use super::eval::{Arg, Ask, Call, DAY, List, Source};
use super::parse::Node;
use super::texts;
use super::value::{Day, Fail, Got, Value, add, compare, near, num, read_number, round, sorted, text};
use fancy_regex::Regex;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Value,
    List,
    Either,
    Node,
    Field,
}

#[derive(Debug)]
pub struct Argument {
    pub name: &'static str,
    pub slot: Slot,
    pub optional: bool,
    pub repeat: bool,
}

#[derive(Debug)]
pub struct Signature {
    pub name: &'static str,
    pub args: &'static [Argument],
    /// Takes its lists whole, where the others run once an item.
    pub whole: bool,
    /// What it does, in Aleph's words.
    pub words: &'static str,
}

macro_rules! arg {
    ($name:literal $slot:ident) => {
        Argument { name: $name, slot: Slot::$slot, optional: false, repeat: false }
    };
    ($name:literal $slot:ident ?) => {
        Argument { name: $name, slot: Slot::$slot, optional: true, repeat: false }
    };
    ($name:literal $slot:ident *) => {
        Argument { name: $name, slot: Slot::$slot, optional: false, repeat: true }
    };
    ($name:literal $slot:ident ? *) => {
        Argument { name: $name, slot: Slot::$slot, optional: true, repeat: true }
    };
}
pub static SIGNATURES: &[Signature] = &[
    sig("SUM", &[arg!("number" Either *)], "Adds up numbers and lists"),
    sig("AVERAGE", &[arg!("number" Either *)], "Averages numbers and lists"),
    sig("MIN", &[arg!("number" Either *)], "Finds the smallest number, or the earliest date"),
    sig("MAX", &[arg!("number" Either *)], "Finds the largest number, or the latest date"),
    sig("COUNT", &[arg!("value" Either *)], "Counts the numbers and dates"),
    sig("COUNTA", &[arg!("value" Either *)], "Counts the values that aren’t empty"),
    sig("ROUND", &[arg!("number" Value), arg!("digits" Value ?)], "Rounds a number to the number of digits you choose"),
    sig("ABS", &[arg!("number" Value)], "Gives a number without its sign"),
    sig("IF", &[arg!("test" Value), arg!("then" Value), arg!("else" Value ?)], "Gives one value when a test holds, another when it fails"),
    sig("AND", &[arg!("test" Either *)], "Gives TRUE when every test holds"),
    sig("OR", &[arg!("test" Either *)], "Gives TRUE when any test holds"),
    sig("NOT", &[arg!("test" Value)], "Gives the opposite of a test"),
    sig("IFERROR", &[arg!("value" Value), arg!("fallback" Value)], "Gives a fallback when a value is an error"),
    sig("SUMIF", &[arg!("list" List), arg!("criterion" Value), arg!("sum list" List ?)], "Adds up the nodes in a list that meet a criterion"),
    sig("COUNTIF", &[arg!("list" List), arg!("criterion" Value)], "Counts the nodes in a list that meet a criterion"),
    sig("TODAY", &[], "Gives today’s date"),
    sig("LEN", &[arg!("text" Value)], "Counts the characters in a text"),
    sig("LEFT", &[arg!("text" Value), arg!("count" Value ?)], "Gives the first characters of a text"),
    sig("RIGHT", &[arg!("text" Value), arg!("count" Value ?)], "Gives the last characters of a text"),
    sig("MID", &[arg!("text" Value), arg!("start" Value), arg!("count" Value)], "Gives characters from the middle of a text"),
    sig("UPPER", &[arg!("text" Value)], "Writes a text in capitals"),
    sig("LOWER", &[arg!("text" Value)], "Writes a text in small letters"),
    sig("PROPER", &[arg!("text" Value)], "Starts each word of a text with a capital"),
    sig("TRIM", &[arg!("text" Value)], "Removes extra spaces from a text"),
    sig("CONCAT", &[arg!("text" Either *)], "Joins texts and lists into one text"),
    sig("TEXTJOIN", &[arg!("separator" Value), arg!("skip empty" Value), arg!("text" Either *)], "Joins texts and lists into one text, with a separator between them"),
    sig("FIND", &[arg!("find" Value), arg!("within" Value), arg!("start" Value ?)], "Gives where a text starts inside another, with case counting"),
    sig("SEARCH", &[arg!("find" Value), arg!("within" Value), arg!("start" Value ?)], "Gives where a text starts inside another, with case ignored and wildcards"),
    sig("SUBSTITUTE", &[arg!("text" Value), arg!("old" Value), arg!("new" Value), arg!("occurrence" Value ?)], "Replaces some text inside another"),
    sig("REPLACE", &[arg!("text" Value), arg!("start" Value), arg!("count" Value), arg!("new" Value)], "Replaces characters of a text, by their position"),
    sig("EXACT", &[arg!("first" Value), arg!("second" Value)], "Gives TRUE when two texts match, case included"),
    sig("REPT", &[arg!("text" Value), arg!("times" Value)], "Repeats a text a number of times"),
    sig("TEXT", &[arg!("value" Value), arg!("format" Value)], "Writes a number or a date in a format you choose"),
    sig("VALUE", &[arg!("text" Value)], "Reads a text as a number or a date"),
    sig("REGEX", &[arg!("text" Value), arg!("pattern" Value), arg!("replacement" Value ?), arg!("flags or occurrence" Value ?)], "Finds, extracts or replaces text by a pattern"),
    sig("TEXTBEFORE", &[arg!("text" Value), arg!("delimiter" Value), arg!("instance" Value ?), arg!("match mode" Value ?)], "Gives the part of a text before a delimiter"),
    sig("TEXTAFTER", &[arg!("text" Value), arg!("delimiter" Value), arg!("instance" Value ?), arg!("match mode" Value ?)], "Gives the part of a text after a delimiter"),
    whole("FILTER", &[arg!("list" List), arg!("test" List), arg!("fallback" Value ?)], "Keeps the items of a list that pass a test"),
    whole("SORT", &[arg!("list" List), arg!("index" Value ?), arg!("order" Value ?)], "Sorts a list, smallest first or largest first"),
    whole("SORTBY", &[arg!("list" List), arg!("by" List *), arg!("order" Value ? *)], "Sorts a list by the values of another list"),
    whole("UNIQUE", &[arg!("list" List), arg!("by column" Value ?), arg!("once" Value ?)], "Gives each item of a list once"),
    whole("REFS", &[arg!("node" Node), arg!("property" Field ?)], "Lists the nodes that link to a node, or name it in a property"),
    whole("LINKS", &[arg!("node" Node)], "Lists the nodes a node links to"),
    whole("PLACES", &[arg!("node" Node)], "Lists the nodes a node is placed under"),
    whole("DESCENDANTS", &[arg!("node" Node)], "Lists every node under a node, at any depth"),
    whole("DAYOF", &[arg!("node" Node)], "Gives the Calendar day a node sits in"),
    whole("TEXTSPLIT", &[arg!("text" Value), arg!("separator" Value), arg!("ignore empty" Value ?), arg!("match mode" Value ?)], "Cuts a text into a list at each separator"),
    whole("REGEXALL", &[arg!("text" Value), arg!("pattern" Value), arg!("flags" Value ?)], "Lists every match of a pattern in a text"),
];

const fn sig(name: &'static str, args: &'static [Argument], words: &'static str) -> Signature {
    Signature { name, args, whole: false, words }
}

const fn whole(name: &'static str, args: &'static [Argument], words: &'static str) -> Signature {
    Signature { name, args, whole: true, words }
}

pub fn signature(name: &str) -> Option<&'static Signature> {
    SIGNATURES.iter().find(|s| s.name == name)
}

/// What the i-th argument of a call is, those that repeat taken in turn.
pub fn argument(s: &Signature, i: usize) -> Option<&'static Argument> {
    let first = s.args.iter().position(|a| a.repeat);
    match first {
        Some(f) if i >= f => Some(&s.args[f + (i - f) % s.args[f..].iter().filter(|a| a.repeat).count()]),
        _ => s.args.get(i),
    }
}

/// The fewest and the most arguments a function takes.
pub fn arity(s: &Signature) -> (usize, usize) {
    let repeats = s.args.iter().any(|a| a.repeat);
    let least = s.args.iter().filter(|a| !a.optional && !a.repeat).count() + usize::from(repeats);
    (least, if repeats { usize::MAX } else { s.args.len() })
}

/// Every value given, each with whether it was written right in the call.
fn items(c: &Call) -> Vec<(Value, bool)> {
    let mut out = vec![];
    for i in (0..c.args.len()).filter(|i| c.has(*i)) {
        match c.ask(i, Ask::Either) {
            Arg::One { value, direct, .. } => out.push((value, direct)),
            Arg::Many(l) => out.extend(l.items.iter().map(|v| (v.clone(), false))),
        }
    }
    out
}

/// The numbers among them: a text in a list is no number, one written in the call is a mistake.
fn numbers(c: &Call) -> Got<Vec<f64>> {
    let mut out = vec![];
    for (v, direct) in items(c) {
        match v {
            Value::Fail(f) => return Err(f),
            Value::Number(_) | Value::Bool(_) => out.push(v.number()?),
            Value::Date(_) if direct => return Err(Fail::WrongType),
            Value::Text(_) if direct => return Err(Fail::NotNumber),
            _ => {}
        }
    }
    Ok(out)
}

fn extreme(c: &Call, better: fn(f64, f64) -> bool) -> Got<Value> {
    let mut best: Option<(f64, bool, bool)> = None;
    for (v, direct) in items(c) {
        let (n, date, timed) = match &v {
            Value::Fail(f) => return Err(*f),
            Value::Number(_) | Value::Bool(_) => (v.number()?, false, false),
            Value::Date(d) => (d.number(), true, d.minutes.is_some()),
            Value::Text(_) if direct => return Err(Fail::NotNumber),
            _ => continue,
        };
        if best.is_some_and(|b| b.1 != date) {
            return Err(Fail::WrongType);
        }
        if best.is_none_or(|b| better(n, b.0)) {
            best = Some((n, date, timed));
        }
    }
    Ok(match best {
        None => num(0.0),
        Some((n, true, timed)) => Day::from_number(n, timed),
        Some((n, ..)) => num(n),
    })
}

fn logical(c: &Call, all: bool) -> Got<Value> {
    let (mut seen, mut result) = (false, all);
    for (v, direct) in items(c) {
        let yes = match v {
            Value::Fail(f) => return Err(f),
            Value::Bool(b) => b,
            Value::Number(n) => n != 0.0,
            Value::Text(_) | Value::Date(_) if direct => return Err(Fail::WrongType),
            _ => continue,
        };
        seen = true;
        result = if all { result && yes } else { result || yes };
    }
    if seen { Ok(Value::Bool(result)) } else { Err(Fail::WrongType) }
}

/// A pattern with `*` and `?`, and `~` before one that means itself. `None` without any.
pub fn wildcard(s: &str) -> Option<String> {
    if !s.contains(['*', '?', '~']) {
        return None;
    }
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '~' if chars.peek().is_some() => out.push_str(&fancy_regex::escape(&chars.next().unwrap_or(c).to_string())),
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            c => out.push_str(&fancy_regex::escape(&c.to_string())),
        }
    }
    Some(out)
}

/// The test a criterion makes: `">3"`, `"<>paid"`, `"a*"`, or a value to be.
fn criterion(given: &Value) -> Box<dyn Fn(&Value) -> bool> {
    let empty = |v: &Value| *v == Value::Empty || *v == text("");
    let s = match given.plain() {
        Value::Text(s) => s,
        Value::Empty => return Box::new(empty),
        c => return Box::new(move |v| std::mem::discriminant(&v.plain()) == std::mem::discriminant(&c) && compare(v, &c) == Ok(Ordering::Equal)),
    };
    let op = ["<=", ">=", "<>", "<", ">", "="].into_iter().find(|o| s.starts_with(o));
    let rest = s[op.map_or(0, str::len)..].to_string();
    let op = op.unwrap_or("=");
    let holds = move |c: Ordering| match op {
        "<=" => c.is_le(),
        ">=" => c.is_ge(),
        "<>" => c.is_ne(),
        "<" => c.is_lt(),
        ">" => c.is_gt(),
        _ => c.is_eq(),
    };
    if rest.is_empty() {
        return match op {
            "=" => Box::new(empty),
            "<>" => Box::new(move |v| !empty(v)),
            _ => Box::new(|_| false),
        };
    }
    let operand = if let Some(n) = read_number(&rest) {
        num(n)
    } else if rest.eq_ignore_ascii_case("true") || rest.eq_ignore_ascii_case("false") {
        num(f64::from(u8::from(rest.eq_ignore_ascii_case("true"))))
    } else {
        Day::read(&rest).map_or_else(|| text(rest.as_str()), Value::Date)
    };
    if let Value::Text(_) = operand {
        let pattern = wildcard(&rest).filter(|_| matches!(op, "=" | "<>")).and_then(|p| Regex::new(&format!("(?i)^{p}$")).ok());
        return Box::new(move |v| {
            let Value::Text(t) = v else { return op == "<>" };
            holds(match &pattern {
                Some(p) if p.is_match(t).unwrap_or(false) => Ordering::Equal,
                Some(_) => Ordering::Greater,
                None => super::value::compare_text(t, &rest),
            })
        });
    }
    Box::new(move |v| {
        if std::mem::discriminant(&v.plain()) != std::mem::discriminant(&operand) {
            return op == "<>";
        }
        compare(v, &operand).is_ok_and(holds)
    })
}

fn tested(c: &Call) -> Got<(List, Vec<bool>)> {
    let l = c.list(0)?;
    let by = c.value(1);
    if let Value::Fail(f) = by {
        return Err(f);
    }
    let test = criterion(&by);
    let passed = l.items.iter().map(test).collect();
    Ok((l, passed))
}

/// A function that gives one value.
pub fn one(name: &str, c: &Call) -> Got<Value> {
    Ok(match name {
        "SUM" => num(numbers(c)?.into_iter().fold(0.0, add)),
        "AVERAGE" => {
            let all = numbers(c)?;
            if all.is_empty() {
                return Err(Fail::DivZero);
            }
            let n = all.len() as f64;
            num(all.into_iter().fold(0.0, add) / n)
        }
        "MIN" => extreme(c, |a, b| a < b)?,
        "MAX" => extreme(c, |a, b| a > b)?,
        "COUNT" => {
            let counts = |(v, direct): &(Value, bool)| match v {
                Value::Number(_) | Value::Date(_) | Value::Bool(_) => true,
                Value::Text(t) => *direct && read_number(t).is_some(),
                _ => false,
            };
            num(items(c).iter().filter(|i| counts(i)).count() as f64)
        }
        "COUNTA" => num(items(c).iter().filter(|(v, _)| *v != Value::Empty).count() as f64),
        "ROUND" => num(round(c.value(0).number()?, c.value(1).number()?)),
        "ABS" => num(c.value(0).number()?.abs()),
        "IF" => match c.value(0).yes()? {
            true => c.value(1),
            false if c.args.len() > 2 => c.value(2),
            false => Value::Bool(false),
        },
        "AND" => logical(c, true)?,
        "OR" => logical(c, false)?,
        "NOT" => Value::Bool(!c.value(0).yes()?),
        "IFERROR" => match c.value(0) {
            Value::Fail(_) => c.value(1),
            v => v,
        },
        "SUMIF" => {
            let (l, passed) = tested(c)?;
            let summed = if c.has(2) { c.list(2)? } else { l };
            if summed.items.len() != passed.len() {
                return Err(Fail::ListsDiffer);
            }
            let mut sum = 0.0;
            for (v, _) in summed.items.iter().zip(passed).filter(|(_, p)| *p) {
                match v {
                    Value::Fail(f) => return Err(*f),
                    Value::Number(n) => sum = add(sum, *n),
                    _ => {}
                }
            }
            num(sum)
        }
        "COUNTIF" => num(tested(c)?.1.into_iter().filter(|p| *p).count() as f64),
        "TODAY" => Value::Date(c.eval.world.today()),
        _ => return texts::one(name, c),
    })
}

/// A sort's direction: 1, the smallest first, or -1.
fn direction(c: &Call, i: usize, allowed: &[f64]) -> Got<f64> {
    if !c.has(i) {
        return Ok(1.0);
    }
    let n = c.value(i).number()?;
    if allowed.contains(&n) { Ok(n) } else { Err(Fail::BadOrder) }
}

fn sorted_by(l: &List, keys: &[(List, f64)]) -> List {
    let mut at: Vec<usize> = (0..l.items.len()).collect();
    at.sort_by(|i, j| {
        keys.iter()
            .map(|(k, d)| {
                let o = sorted(&k.items[*i], &k.items[*j]);
                if *d < 0.0 { o.reverse() } else { o }
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    l.pick(&at)
}

fn unique(c: &Call) -> Got<Arg> {
    let l = c.list(0)?;
    let flag = |i: usize| if c.has(i) { c.value(i).yes() } else { Ok(false) };
    if flag(1)? {
        return Err(Fail::WrongType);
    }
    let once = flag(2)?;
    let same = |i: usize, j: usize| match &l.nodes {
        Some(n) => n[i] == n[j],
        None => match (&l.items[i], &l.items[j]) {
            (Value::Number(a), Value::Number(b)) => near(*a, *b),
            (a, b) => compare(a, b) == Ok(Ordering::Equal),
        },
    };
    let n = l.items.len();
    let kept: Vec<usize> = (0..n).filter(|i| (0..*i).all(|j| !same(j, *i)) && (!once || (0..n).all(|j| j == *i || !same(*i, j)))).collect();
    Ok(Arg::Many(l.pick(&kept)))
}

/// A function that takes its lists whole and may give one.
pub fn list(name: &str, c: &Call) -> Arg {
    whole_list(name, c).unwrap_or_else(Arg::from)
}

fn whole_list(name: &str, c: &Call) -> Got<Arg> {
    let source = |s: Source, field: Option<&str>| Ok(c.eval.of_nodes(c.eval.world.source(s, c.eval.node(c.arg(0))?, field), None));
    match name {
        "FILTER" => {
            let (l, tests) = (c.list(0)?, c.list(1)?);
            if l.items.len() != tests.items.len() {
                return Err(Fail::ListsDiffer);
            }
            let mut kept = vec![];
            for (i, t) in tests.items.iter().enumerate() {
                if t.yes()? {
                    kept.push(i);
                }
            }
            Ok(if kept.is_empty() && c.has(2) { c.value(2).into() } else { Arg::Many(l.pick(&kept)) })
        }
        "SORT" => {
            let l = c.list(0)?;
            direction(c, 1, &[1.0])?;
            let d = direction(c, 2, &[1.0, -1.0])?;
            Ok(Arg::Many(sorted_by(&l, &[(l.clone(), d)])))
        }
        "SORTBY" => {
            let l = c.list(0)?;
            let mut keys = vec![];
            for i in (1..c.args.len()).step_by(2) {
                let by = c.list(i)?;
                if by.items.len() != l.items.len() {
                    return Err(Fail::ListsDiffer);
                }
                keys.push((by, direction(c, i + 1, &[1.0, -1.0])?));
            }
            Ok(Arg::Many(sorted_by(&l, &keys)))
        }
        "UNIQUE" => unique(c),
        "REFS" if c.has(1) => match c.arg(1) {
            Node::FieldRef(f) => source(Source::Refs, Some(f)),
            _ => match c.value(1) {
                Value::Fail(f) => Err(f),
                _ => Err(Fail::WrongType),
            },
        },
        "REFS" => source(Source::Refs, None),
        "LINKS" => source(Source::Links, None),
        "PLACES" => source(Source::Places, None),
        "DESCENDANTS" => source(Source::Descendants, None),
        "DAYOF" => Ok(c.eval.field(c.arg(0), DAY, false, Ask::Value)),
        _ => texts::list(name, c),
    }
}
