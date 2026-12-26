//! What a formula's tree comes to (`packages/shared/src/formula/evaluate.ts`).
//! A list met where one value goes makes the formula run once an item, as in a
//! spreadsheet. A value is asked for in one of three ways, and a link answers
//! each differently: its node's value, its rows, or whichever it stands for.

use super::functions::{self, signature};
use super::parse::{Node, Op, Word};
use super::value::{Day, Fail, Got, Value, add, compare, num, subtract, text};
use crate::Key;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Refs,
    Links,
    Places,
    Descendants,
    Ancestors,
}

/// What formulas read of the nodes around them.
pub trait World {
    /// The node a formula is about.
    fn this(&self) -> Key;
    fn find(&self, id: &str) -> Option<Key>;
    fn value(&self, node: Key) -> Arg;
    fn is_formula(&self, node: Key) -> bool;
    fn rows(&self, node: Key) -> Vec<Key>;
    fn above(&self) -> Vec<Key>;
    /// A property's values, or a formula's list for it.
    fn field(&self, node: Key, field: &str) -> Vec<Value>;
    fn up(&self, levels: usize) -> Option<Key>;
    /// The nearest node above with a tag. `None` when the id is no tag's.
    fn tagged(&self, tag: Key) -> Option<Got<Key>>;
    fn source(&self, source: Source, of: Key, field: Option<&str>) -> Vec<Key>;
    fn today(&self) -> Day;
    /// The formula's own row as a text, where a formula builds that text.
    fn typed(&self) -> Option<Value> {
        None
    }
}

/// The property that is the Calendar day a node sits in.
pub const DAY: &str = "@day";

#[derive(Clone, Debug)]
pub struct List {
    pub items: Rc<[Value]>,
    /// The nodes the items are of, for a list of nodes.
    pub nodes: Option<Rc<[Key]>>,
}

#[derive(Clone, Debug)]
pub enum Arg {
    /// One value: whether it was written right here, and the node it is of.
    One { value: Value, direct: bool, from: Option<Key> },
    Many(List),
}

impl From<Value> for Arg {
    fn from(value: Value) -> Self {
        Self::One { value, direct: true, from: None }
    }
}

impl From<Fail> for Arg {
    fn from(f: Fail) -> Self {
        Value::Fail(f).into()
    }
}

impl Arg {
    pub fn read(value: Value) -> Self {
        Self::One { value, direct: false, from: None }
    }

    pub fn many(items: Vec<Value>) -> Self {
        Self::Many(List { items: items.into(), nodes: None })
    }

    /// The one value this is; a list is none.
    pub fn one(self) -> Value {
        match self {
            Self::One { value, .. } => value,
            Self::Many(_) => Fail::ListAsValue.into(),
        }
    }

    /// As it stands in a row: up to three items, or two and a count.
    pub fn show(&self) -> String {
        let l = match self {
            Self::One { value, .. } => return value.show(),
            Self::Many(l) => l,
        };
        let item = |i: usize| {
            let s = l.items[i].show();
            if s.chars().count() > 24 { s.chars().take(24).chain(['…']).collect() } else { s }
        };
        match l.items.len() {
            0 => "None".into(),
            1 => item(0),
            2 => format!("{} and {}", item(0), item(1)),
            3 => format!("{}, {} and {}", item(0), item(1), item(2)),
            n => format!("{}, {} and {} more", item(0), item(1), super::value::show_number((n - 2) as f64)),
        }
    }
}

impl List {
    pub fn pick(&self, at: &[usize]) -> Self {
        Self { items: at.iter().map(|i| self.items[*i].clone()).collect(), nodes: self.nodes.as_ref().map(|n| at.iter().map(|i| n[*i]).collect()) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ask {
    Value,
    List,
    Either,
}

/// A name LET gave a value.
struct Binding<'a> {
    name: &'a str,
    node: &'a Node,
    up: Scope<'a>,
    asked: [OnceCell<Arg>; 3],
}

type Scope<'a> = Option<Rc<Binding<'a>>>;

pub struct Eval<'a> {
    pub world: &'a dyn World,
    scope: RefCell<Scope<'a>>,
}

/// Runs something once, or once an item of the lists it asks for.
#[derive(Default)]
pub struct EachItem {
    length: Cell<Option<usize>>,
    differ: Cell<bool>,
    at: Cell<usize>,
}

impl EachItem {
    pub fn item(&self, arg: &Arg) -> Arg {
        let Arg::Many(l) = arg else { return arg.clone() };
        match self.length.get() {
            None => self.length.set(Some(l.items.len())),
            Some(n) if n != l.items.len() => self.differ.set(true),
            _ => {}
        }
        Arg::read(l.items.get(self.at.get()).cloned().unwrap_or(Value::Empty))
    }

    pub fn all(&self, run: impl Fn() -> Arg) -> Arg {
        let first = run();
        let Some(n) = self.length.get() else { return first };
        let mut items = if n > 0 { vec![first.one()] } else { vec![] };
        for i in 1..n {
            if self.differ.get() {
                break;
            }
            self.at.set(i);
            items.push(run().one());
        }
        if self.differ.get() { Fail::ListsDiffer.into() } else { Arg::many(items) }
    }
}

/// Whether a node of the tree names nodes by itself.
fn is_reference(n: &Node) -> bool {
    matches!(n, Node::Link(_) | Node::Ancestor(_) | Node::Word(_))
}

/// What stands for one node other than the formula's own.
fn names_one(n: &Node) -> bool {
    matches!(n, Node::Link(_) | Node::Ancestor(_) | Node::Word(Word::Parent))
}

impl<'a> Eval<'a> {
    pub fn run(world: &'a dyn World, body: Option<&'a Node>) -> Arg {
        let Some(body) = body else { return Fail::Parse.into() };
        let e = Self { world, scope: RefCell::new(None) };
        match e.ask(body, Ask::Value) {
            Arg::One { value: Value::Empty, .. } => num(0.0).into(),
            a => a,
        }
    }

    /// The same, where nothing is an empty text and no nought.
    pub fn text(world: &'a dyn World, body: &'a Node) -> Arg {
        Self { world, scope: RefCell::new(None) }.ask(body, Ask::Value)
    }

    pub fn ask(&self, node: &'a Node, ask: Ask) -> Arg {
        if *node == Node::Word(Word::This)
            && let Some(t) = self.world.typed()
        {
            return Arg::read(t);
        }
        match ask {
            Ask::Value => self.spread(node),
            Ask::List => match node {
                n if names_one(n) => self.on(n, |k| self.list_formula(k).unwrap_or_else(|| self.rows(k, None))),
                Node::Word(Word::This) => Fail::Cycle.into(),
                Node::Word(w) => self.word_list(*w, None),
                n => self.named(n, ask).unwrap_or_else(|| self.spread(n)),
            },
            Ask::Either => match node {
                n if names_one(n) => self.on(n, |k| if self.stands_for_rows(k) { self.rows(k, None) } else { self.linked(k) }),
                Node::Word(_) => self.ask(node, Ask::List),
                n => self.named(n, ask).unwrap_or_else(|| self.spread(n)),
            },
        }
    }

    fn spread(&self, node: &'a Node) -> Arg {
        match node {
            Node::Number(n) => num(*n).into(),
            Node::Text(s) => text(s.as_str()).into(),
            Node::Bool(b) => Value::Bool(*b).into(),
            Node::Missing => Value::Empty.into(),
            Node::Name => Fail::Name.into(),
            Node::OtherLink => Fail::NotBlock.into(),
            Node::Link(_) | Node::Ancestor(_) | Node::Word(Word::Parent) => self.on(node, |k| self.linked(k)),
            Node::Word(_) => self.ask(node, Ask::List),
            Node::UnknownField => Fail::UnknownField.into(),
            Node::FieldRef(_) => Fail::WrongType.into(),
            Node::Field { .. } | Node::Let { .. } | Node::Local(_) => self.named(node, Ask::Value).unwrap_or_else(|| Fail::Name.into()),
            Node::Call(name, args) => self.call(name, args),
            Node::Sign { minus, of } => self.each(&[self.spread(of)], |a| match &a[0] {
                Arg::One { value: Value::Fail(_), .. } => a[0].clone(),
                _ if !minus => a[0].clone(),
                a => self.number(a).map(|n| num(-n)).unwrap_or_else(Value::Fail).into(),
            }),
            Node::Percent(of) => self.each(&[self.spread(of)], |a| self.number(&a[0]).map(|n| num(n / 100.0)).unwrap_or_else(Value::Fail).into()),
            Node::Binary(op, a, b) => {
                let a = self.spread(a);
                if let Arg::One { value: Value::Fail(f), .. } = a {
                    return f.into();
                }
                self.each(&[a, self.spread(b)], |x| Value::from(self.binary(*op, &x[0], &x[1])).into())
            }
        }
    }

    fn each(&self, args: &[Arg], run: impl Fn(&[Arg]) -> Arg) -> Arg {
        let items = EachItem::default();
        items.all(|| run(&args.iter().map(|a| items.item(a)).collect::<Vec<_>>()))
    }

    fn named(&self, node: &'a Node, ask: Ask) -> Option<Arg> {
        Some(match node {
            Node::Field { of, field, own } => self.field(of, field, *own, ask),
            Node::Let { names, values, body } => {
                let mut scope = self.scope.borrow().clone();
                for (name, node) in names.iter().zip(values) {
                    scope = Some(Rc::new(Binding { name, node, up: scope, asked: Default::default() }));
                }
                self.within(scope, || self.ask(body, ask))
            }
            Node::Local(name) => match self.bound(name) {
                Some(b) => b.asked[ask as usize].get_or_init(|| self.within(b.up.clone(), || self.ask(b.node, ask))).clone(),
                None => Fail::Name.into(),
            },
            _ => return None,
        })
    }

    fn bound(&self, name: &str) -> Scope<'a> {
        let mut at = self.scope.borrow().clone();
        while let Some(b) = &at {
            if b.name == name {
                break;
            }
            at = b.up.clone();
        }
        at
    }

    fn within<T>(&self, scope: Scope<'a>, run: impl FnOnce() -> T) -> T {
        let outer = self.scope.replace(scope);
        let out = run();
        self.scope.replace(outer);
        out
    }

    pub fn field(&self, of: &'a Node, field: &str, own: bool, ask: Ask) -> Arg {
        if let Node::Local(name) = of {
            let Some(b) = self.bound(name) else { return Fail::Name.into() };
            if is_reference(b.node) || matches!(b.node, Node::Local(_)) {
                return self.within(b.up.clone(), || self.field(b.node, field, own, ask));
            }
            return self.field_on(&self.ask(of, Ask::List), field, own);
        }
        if !is_reference(of) {
            return self.field_on(&self.ask(of, Ask::List), field, own);
        }
        if let Node::Word(w) = of
            && w.is_list()
        {
            return if own { Fail::ListAsValue.into() } else { self.word_list(*w, Some(field)) };
        }
        self.on(of, |k| {
            let one = || Arg::read(self.world.field(k, field).into_iter().next().unwrap_or(Value::Empty));
            if own || *of == Node::Word(Word::This) {
                let all = if ask == Ask::Value { vec![] } else { self.world.field(k, field) };
                return if all.len() < 2 { one() } else { Arg::many(all) };
            }
            if let Some(list) = self.list_formula(k) {
                return self.field_on(&list, field, own);
            }
            if ask != Ask::Value && (ask == Ask::List || self.stands_for_rows(k)) { self.rows(k, Some(field)) } else { one() }
        })
    }

    fn field_on(&self, owner: &Arg, field: &str, own: bool) -> Arg {
        match owner {
            Arg::One { value: Value::Fail(f), .. } => (*f).into(),
            Arg::One { .. } => Fail::NotANode.into(),
            Arg::Many(_) if own => Fail::ListAsValue.into(),
            Arg::Many(List { nodes: None, .. }) => Fail::NotNodes.into(),
            Arg::Many(List { nodes: Some(nodes), .. }) => self.of_nodes(nodes.to_vec(), Some(field)),
        }
    }

    /// A list of nodes, or of a property on each. The formula's own row is never in it.
    pub fn of_nodes(&self, mut nodes: Vec<Key>, field: Option<&str>) -> Arg {
        nodes.retain(|k| *k != self.world.this());
        match field {
            Some(f) => Arg::many(nodes.iter().map(|k| self.world.field(*k, f).into_iter().next().unwrap_or(Value::Empty)).collect()),
            None => Arg::Many(List { items: nodes.iter().map(|k| self.world.value(*k).one()).collect(), nodes: Some(nodes.into()) }),
        }
    }

    fn rows(&self, of: Key, field: Option<&str>) -> Arg {
        self.of_nodes(self.world.rows(of), field)
    }

    fn word_list(&self, w: Word, field: Option<&str>) -> Arg {
        let this = self.world.this();
        let nodes = match w {
            Word::Children => self.world.rows(this),
            Word::Ancestors => self.world.source(Source::Ancestors, this, None),
            Word::Siblings => match self.world.up(1) {
                Some(p) => self.world.rows(p),
                None => return Fail::NoAncestor.into(),
            },
            _ => self.world.above(),
        };
        self.of_nodes(nodes, field)
    }

    fn on(&self, of: &'a Node, then: impl FnOnce(Key) -> Arg) -> Arg {
        self.node(of).map_or_else(Arg::from, then)
    }

    /// The one node a link, a word or ANCESTOR names.
    pub fn node(&self, of: &'a Node) -> Got<Key> {
        match of {
            Node::Link(id) => self.world.find(id).ok_or(Fail::Trashed),
            Node::Word(Word::This) => Ok(self.world.this()),
            Node::Word(Word::Parent) => self.world.up(1).ok_or(Fail::NoAncestor),
            Node::Word(_) => Err(Fail::ListAsValue),
            Node::Ancestor(args) => {
                let [arg] = args.as_slice() else { return Err(Fail::Arguments) };
                if let Node::Link(id) = arg
                    && let Some(found) = self.world.find(id).and_then(|k| self.world.tagged(k))
                {
                    return found;
                }
                let levels = match self.spread(arg) {
                    Arg::Many(_) => return Err(Fail::ListAsValue),
                    one => self.number(&one)?,
                };
                if levels.fract() != 0.0 || levels < 1.0 {
                    return Err(Fail::NotALevel);
                }
                self.world.up(levels as usize).ok_or(Fail::NoAncestor)
            }
            Node::Local(name) => {
                let b = self.bound(name).ok_or(Fail::Name)?;
                self.within(b.up.clone(), || self.node(b.node))
            }
            n => match self.spread(n) {
                Arg::Many(_) => Err(Fail::ListAsValue),
                Arg::One { value: Value::Fail(f), .. } => Err(f),
                Arg::One { .. } => Err(Fail::NotANode),
            },
        }
    }

    fn call(&self, name: &'a str, args: &'a [Node]) -> Arg {
        let Some(s) = signature(name) else { return Fail::Name.into() };
        let (least, most) = functions::arity(s);
        if args.len() < least || args.len() > most {
            return Fail::Arguments.into();
        }
        let call = Call { eval: self, args, whole: s.whole, asked: RefCell::default(), each: EachItem::default() };
        if s.whole { functions::list(name, &call) } else { call.each.all(|| Value::from(functions::one(name, &call)).into()) }
    }

    fn linked(&self, k: Key) -> Arg {
        match self.world.value(k) {
            Arg::One { value, .. } => Arg::One { value, direct: false, from: Some(k) },
            list => list,
        }
    }

    fn list_formula(&self, k: Key) -> Option<Arg> {
        if !self.world.is_formula(k) {
            return None;
        }
        let v = self.world.value(k);
        matches!(v, Arg::Many(_) | Arg::One { value: Value::Fail(Fail::Cycle), .. }).then_some(v)
    }

    /// A node that says no number, day or yes, and works nothing out: a name for its rows.
    fn stands_for_rows(&self, k: Key) -> bool {
        !self.world.is_formula(k) && matches!(self.world.value(k), Arg::One { value: Value::Text(_) | Value::Empty, .. })
    }

    /// A number, or what is wrong: a link to a list's name says a list was given.
    pub fn number(&self, a: &Arg) -> Got<f64> {
        let Arg::One { value, from, .. } = a else { return Err(Fail::ListAsValue) };
        value.number().map_err(|f| if f == Fail::NotNumber && from.is_some_and(|k| !self.world.rows(k).is_empty()) { Fail::ListAsValue } else { f })
    }

    fn binary(&self, op: Op, x: &Arg, y: &Arg) -> Got<Value> {
        let (Arg::One { value: a, .. }, Arg::One { value: b, .. }) = (x, y) else { return Err(Fail::ListAsValue) };
        if let Value::Fail(f) = a {
            return Err(*f);
        }
        if let Value::Fail(f) = b {
            return Err(*f);
        }
        let test = |t: fn(std::cmp::Ordering) -> bool| compare(a, b).map(|c| Value::Bool(t(c)));
        match op {
            Op::Join => return Ok(text(a.write() + &b.write())),
            Op::Equal => return test(std::cmp::Ordering::is_eq),
            Op::Unequal => return test(std::cmp::Ordering::is_ne),
            Op::Less => return test(std::cmp::Ordering::is_lt),
            Op::More => return test(std::cmp::Ordering::is_gt),
            Op::AtMost => return test(std::cmp::Ordering::is_le),
            Op::AtLeast => return test(std::cmp::Ordering::is_ge),
            _ => {}
        }
        match (a, b, op) {
            (Value::Date(a), Value::Date(b), Op::Subtract) => return Ok(num(subtract(a.number(), b.number()))),
            (Value::Date(_), Value::Date(_), _) => return Err(Fail::WrongType),
            (Value::Date(d), _, Op::Add) => return Ok(Day::from_number(d.number() + self.number(y)?, d.minutes.is_some())),
            (Value::Date(d), _, Op::Subtract) => return Ok(Day::from_number(d.number() - self.number(y)?, d.minutes.is_some())),
            (_, Value::Date(d), Op::Add) => return Ok(Day::from_number(d.number() + self.number(x)?, d.minutes.is_some())),
            (Value::Date(_), _, _) | (_, Value::Date(_), _) => return Err(Fail::WrongType),
            _ => {}
        }
        let (a, b) = (self.number(x)?, self.number(y)?);
        Ok(num(match op {
            Op::Add => add(a, b),
            Op::Subtract => subtract(a, b),
            Op::Multiply => a * b,
            Op::Divide if b == 0.0 => return Err(Fail::DivZero),
            Op::Divide => a / b,
            _ => a.powf(b),
        }))
    }
}

/// A function's arguments, each worked out when it is first asked for.
pub struct Call<'e, 'a> {
    pub eval: &'e Eval<'a>,
    pub args: &'a [Node],
    whole: bool,
    asked: RefCell<Vec<((usize, Ask), Arg)>>,
    each: EachItem,
}

impl<'a> Call<'_, 'a> {
    /// Whether an argument was written: `ROUND(1;)` has an empty second one.
    pub fn has(&self, i: usize) -> bool {
        self.args.get(i).is_some_and(|a| *a != Node::Missing)
    }

    pub fn arg(&self, i: usize) -> &'a Node {
        self.args.get(i).unwrap_or(&Node::Missing)
    }

    pub fn ask(&self, i: usize, ask: Ask) -> Arg {
        if let Some((_, a)) = self.asked.borrow().iter().find(|(k, _)| *k == (i, ask)) {
            return a.clone();
        }
        let got = self.eval.ask(self.arg(i), ask);
        self.asked.borrow_mut().push(((i, ask), got.clone()));
        got
    }

    /// The one value an argument is, for the item at hand.
    pub fn value(&self, i: usize) -> Value {
        let a = self.ask(i, Ask::Value);
        if self.whole { a.one() } else { self.each.item(&a).one() }
    }

    /// An argument as a list, a single value as a list of it.
    pub fn list(&self, i: usize) -> Got<List> {
        match self.ask(i, Ask::List) {
            Arg::Many(l) => Ok(l),
            Arg::One { value: Value::Fail(f), .. } => Err(f),
            Arg::One { value, .. } => Ok(List { items: Rc::new([value]), nodes: None }),
        }
    }
}
