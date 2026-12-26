//! A formula's text read into a tree (`packages/shared/src/formula/{lex,parse}.ts`).
//! The file's own form: a point in numbers, a semicolon between values.

use super::functions::{Slot, argument, signature};
use crate::inline::{Target, link_at};

const ZWSP: char = '\u{200B}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    This,
    Children,
    Above,
    Parent,
    Siblings,
    Ancestors,
}

impl Word {
    fn read(s: &str) -> Option<Self> {
        Some(match s {
            "THIS" => Self::This,
            "CHILDREN" => Self::Children,
            "ABOVE" => Self::Above,
            "PARENT" => Self::Parent,
            "SIBLINGS" => Self::Siblings,
            "ANCESTORS" => Self::Ancestors,
            _ => return None,
        })
    }

    pub fn is_list(self) -> bool {
        !matches!(self, Self::This | Self::Parent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Equal,
    Unequal,
    Less,
    More,
    AtMost,
    AtLeast,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Number(f64),
    Text(String),
    Bool(bool),
    Link(String),
    OtherLink,
    Word(Word),
    /// A property read on a node or a list, `own` when written `[@…]`.
    Field { of: Box<Node>, field: String, own: bool },
    UnknownField,
    Ancestor(Vec<Node>),
    FieldRef(String),
    Call(String, Vec<Node>),
    Let { names: Vec<String>, values: Vec<Node>, body: Box<Node> },
    Local(String),
    Missing,
    Name,
    Sign { minus: bool, of: Box<Node> },
    Percent(Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Link(String),
    OtherLink,
    Ident(String),
    FieldName(String),
    Op(&'static str),
    Open,
    Close,
    Bracket,
    Own,
    EndBracket,
    Separator,
    End,
}

/// Where a text stops being a formula.
type Read<T> = Result<T, ()>;

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{A0}' | '\u{202F}' | ZWSP)
}

/// The name a formula's row has, and where what it works out starts: the first
/// equals sign outside a link.
pub fn split(s: &str) -> Option<(Option<String>, usize)> {
    let mut i = 0;
    while i < s.len() {
        if let Some(l) = link_at(s, i) {
            i = l.end;
            continue;
        }
        let c = s[i..].chars().next()?;
        if c == '=' {
            let name = s[..i].replace(ZWSP, "").trim().to_string();
            return Some(((!name.is_empty()).then_some(name), i + 1));
        }
        i += c.len_utf8();
    }
    None
}

/// The function whose parentheses `before` ends in, and which argument is next. A link is one sign in it.
pub fn call_at(before: &str) -> Option<(String, usize)> {
    let mut open: Vec<(Option<String>, usize)> = vec![];
    let mut name = String::new();
    let mut quoted = false;
    for c in before.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if quoted || c == '"' {
            name.clear();
            continue;
        }
        match c {
            '(' => open.push(((!name.is_empty()).then(|| name.to_uppercase()), 0)),
            ')' => drop(open.pop()),
            ';' => {
                if let Some(o) = open.last_mut() {
                    o.1 += 1;
                }
            }
            _ => {}
        }
        if c.is_alphanumeric() { name.push(c) } else if c != ZWSP { name.clear() }
    }
    open.into_iter().rev().find_map(|(n, at)| n.map(|n| (n, at)))
}

fn number(s: &str, at: usize) -> (f64, usize) {
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let mut i = digits(at);
    if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i = digits(i + 1);
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let from = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        if b.get(from).is_some_and(u8::is_ascii_digit) {
            i = digits(from);
        }
    }
    (format!("0{}", &s[at..i]).parse().unwrap_or(f64::INFINITY), i)
}

fn tokens(s: &str, from: usize) -> Read<Vec<Token>> {
    let mut out = vec![];
    let mut i = from;
    while let Some(c) = s[i..].chars().next() {
        if is_space(c) {
            i += c.len_utf8();
            continue;
        }
        let next = s[i + c.len_utf8()..].chars().next();
        if c.is_ascii_digit() || (c == '.' && next.is_some_and(|n| n.is_ascii_digit())) {
            let (n, end) = number(s, i);
            out.push(Token::Number(n));
            i = end;
        } else if c == '"' {
            let mut said = String::new();
            i += 1;
            loop {
                let c = s[i..].chars().next().ok_or(())?;
                i += c.len_utf8();
                if c == '"' {
                    if !s[i..].starts_with('"') {
                        break;
                    }
                    i += 1;
                }
                if c != ZWSP {
                    said.push(c);
                }
            }
            out.push(Token::Text(said));
        } else if c == '[' {
            if next != Some('@') && let Some(l) = link_at(s, i) {
                out.push(if let Target::Node(id) = l.target { Token::Link(id) } else { Token::OtherLink });
                i = l.end;
                continue;
            }
            let own = next == Some('@');
            out.push(if own { Token::Own } else { Token::Bracket });
            i += 1 + usize::from(own);
            let at = i + (s[i..].len() - s[i..].trim_start_matches(is_space).len());
            if link_at(s, at).is_none() {
                let end = s[i..].find(']').map_or(s.len(), |e| i + e);
                out.push(Token::FieldName(s[i..end].replace(ZWSP, "").trim().to_string()));
                i = end;
            }
        } else if c.is_alphabetic() || c == '_' {
            let end = s[i..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(s.len(), |e| i + e);
            out.push(Token::Ident(s[i..end].to_string()));
            i = end;
        } else {
            const OPS: [&str; 13] = ["<=", ">=", "<>", "=", "<", ">", "+", "-", "*", "/", "^", "&", "%"];
            let token = match c {
                ']' => Token::EndBracket,
                '(' => Token::Open,
                ')' => Token::Close,
                ';' | ',' => Token::Separator,
                _ => Token::Op(OPS.into_iter().find(|o| s[i..].starts_with(o)).ok_or(())?),
            };
            i += if let Token::Op(o) = token { o.len() } else { 1 };
            out.push(token);
        }
    }
    out.push(Token::End);
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    bound: Vec<String>,
}

const PERCENT: u8 = 60;
const PREFIX: u8 = 70;

fn binary(op: &str) -> Option<(Op, u8)> {
    Some(match op {
        "=" => (Op::Equal, 10),
        "<>" => (Op::Unequal, 10),
        "<" => (Op::Less, 10),
        ">" => (Op::More, 10),
        "<=" => (Op::AtMost, 10),
        ">=" => (Op::AtLeast, 10),
        "&" => (Op::Join, 20),
        "+" => (Op::Add, 30),
        "-" => (Op::Subtract, 30),
        "*" => (Op::Multiply, 40),
        "/" => (Op::Divide, 40),
        "^" => (Op::Power, 50),
        _ => return None,
    })
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        self.at += 1;
        t
    }

    fn expect(&mut self, t: &Token) -> Read<()> {
        if self.next() == *t { Ok(()) } else { Err(()) }
    }

    fn expr(&mut self, least: u8) -> Read<Node> {
        let mut left = self.prefix()?;
        while let Token::Op(op) = *self.peek() {
            if op == "%" {
                if PERCENT < least {
                    break;
                }
                self.next();
                left = Node::Percent(Box::new(left));
                continue;
            }
            let Some((op, power)) = binary(op).filter(|b| b.1 >= least) else { break };
            self.next();
            left = Node::Binary(op, Box::new(left), Box::new(self.expr(power + 1)?));
        }
        Ok(left)
    }

    fn field(&mut self, of: Node, own: bool) -> Read<Node> {
        let node = match self.next() {
            Token::Link(field) => Node::Field { of: Box::new(of), field, own },
            Token::FieldName(n) if !n.is_empty() => Node::UnknownField,
            _ => return Err(()),
        };
        self.expect(&Token::EndBracket)?;
        Ok(node)
    }

    fn field_after(&mut self, of: Node) -> Read<Node> {
        let list = matches!(of, Node::Word(w) if w.is_list());
        match self.peek() {
            Token::Bracket => {
                self.next();
                self.field(of, false)
            }
            Token::Own if !list => {
                self.next();
                self.field(of, true)
            }
            _ => Ok(of),
        }
    }

    fn prefix(&mut self) -> Read<Node> {
        Ok(match self.next() {
            Token::Op(op @ ("-" | "+")) => Node::Sign { minus: op == "-", of: Box::new(self.expr(PREFIX)?) },
            Token::Number(n) => Node::Number(n),
            Token::Text(s) => Node::Text(s),
            Token::Link(id) => return self.field_after(Node::Link(id)),
            Token::OtherLink => Node::OtherLink,
            Token::Own => return self.field(Node::Word(Word::This), true),
            Token::Ident(name) if *self.peek() == Token::Open => return self.call(&name),
            Token::Ident(name) => return self.word(&name),
            Token::Open => {
                let inner = self.expr(0)?;
                self.expect(&Token::Close)?;
                inner
            }
            _ => return Err(()),
        })
    }

    fn word(&mut self, name: &str) -> Read<Node> {
        let upper = name.to_uppercase();
        if upper == "TRUE" || upper == "FALSE" {
            return Ok(Node::Bool(upper == "TRUE"));
        }
        if let Some(w) = Word::read(&upper) {
            return self.field_after(Node::Word(w));
        }
        if self.bound.contains(&upper) {
            return self.field_after(Node::Local(upper));
        }
        if *self.peek() == Token::Bracket { Err(()) } else { Ok(Node::Name) }
    }

    fn call(&mut self, name: &str) -> Read<Node> {
        self.next();
        let upper = name.to_uppercase();
        if upper == "LET" {
            return self.bind();
        }
        let mut args = vec![];
        if *self.peek() == Token::Close {
            self.next();
        } else {
            loop {
                let named = *self.peek() == Token::Bracket && signature(&upper).and_then(|s| argument(s, args.len())).is_some_and(|a| a.slot == Slot::Field);
                args.push(if matches!(self.peek(), Token::Separator | Token::Close) {
                    Node::Missing
                } else if named {
                    self.next();
                    match self.field(Node::Word(Word::This), false)? {
                        Node::Field { field, .. } => Node::FieldRef(field),
                        n => n,
                    }
                } else {
                    self.expr(0)?
                });
                match self.next() {
                    Token::Close => break,
                    Token::Separator => {}
                    _ => return Err(()),
                }
            }
        }
        self.field_after(if upper == "ANCESTOR" { Node::Ancestor(args) } else { Node::Call(upper, args) })
    }

    fn bind(&mut self) -> Read<Node> {
        let outer = self.bound.len();
        let (mut names, mut values) = (vec![], vec![]);
        while let Token::Ident(name) = self.peek().clone()
            && self.tokens.get(self.at + 1) == Some(&Token::Separator)
        {
            let upper = name.to_uppercase();
            let reserved = signature(&upper).is_some() || Word::read(&upper).is_some() || matches!(&*upper, "TRUE" | "FALSE" | "LET" | "ANCESTOR");
            let well = name.chars().next().is_some_and(char::is_alphabetic) && !name.contains('.');
            if reserved || !well || names.contains(&upper) {
                return Err(());
            }
            self.at += 2;
            values.push(self.expr(0)?);
            self.expect(&Token::Separator)?;
            names.push(upper.clone());
            self.bound.push(upper);
        }
        if names.is_empty() {
            return Err(());
        }
        let body = Box::new(self.expr(0)?);
        self.expect(&Token::Close)?;
        self.bound.truncate(outer);
        Ok(Node::Let { names, values, body })
    }
}

/// What a formula works out, after its equals sign. `None` for one that can't be read.
pub fn body(s: &str) -> Option<Node> {
    let mut p = Parser { tokens: tokens(s, 0).ok()?, at: 0, bound: vec![] };
    let node = p.expr(0).ok()?;
    (*p.peek() == Token::End).then_some(node)
}

#[cfg(test)]
mod tests {
    use super::call_at;

    #[test]
    fn the_call_the_caret_is_in() {
        let of = |s: &str| call_at(s).map(|(n, i)| format!("{n} {i}")).unwrap_or_default();
        assert_eq!([of("=sum("), of("=SUM(1;2"), of("=IF(SUM(1;2);"), of("=IF(\"a;(\";(1+"), of("=SUM(1)"), of("=(1")], ["SUM 0", "SUM 1", "IF 1", "IF 1", "", ""]);
    }
}
