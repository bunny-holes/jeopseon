//! Ported from Rouge 5.1.0 (`lib/rouge/regex_lexer.rb`; MIT, Copyright (c) 2012 Jeanine Adkisson): runs the lexers of
//! `data/rouge.jsonl`, with as much Ruby as their blocks and methods use.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{LazyLock, OnceLock};
use std::time::Instant;

use serde_json::Value as Json;

use super::pattern::{Groups, Pattern};
use super::value::{PatternRef, Value, Words};
use super::{Class, Tokens};

/// Where the tokens go. Lexers call each other, and all write to one place.
pub(crate) type Out = Rc<RefCell<Tokens>>;

/// A block of Ruby with the names it sees.
#[derive(Debug)]
pub(crate) struct Closure {
    tree: &'static Json,
    names: Names,
}

/// Why a block or a lexer does not go on.
#[derive(Debug)]
pub(crate) enum Stop {
    /// `next` and `return`, with a value.
    Return(Value),
    Break,
    /// `fallthrough!`: the next rule is tried.
    Fallthrough,
    /// Ruby would raise an error.
    Raise,
    /// It asks for what is not known here.
    Unknown,
    /// There is no time left.
    Late,
}

type Done<T> = Result<T, Stop>;

/// The names of a block, and those around it.
#[derive(Debug, Clone, Default)]
struct Names(Rc<Scope>);

#[derive(Debug, Default)]
struct Scope {
    own: RefCell<HashMap<String, Value>>,
    around: Option<Names>,
}

impl Names {
    fn inside(&self) -> Self {
        Self(Rc::new(Scope {
            own: RefCell::default(),
            around: Some(self.clone()),
        }))
    }

    fn get(&self, name: &str) -> Option<Value> {
        let own = self.0.own.borrow().get(name).cloned();
        own.or_else(|| self.0.around.as_ref()?.get(name))
    }

    /// Changes a name where it is known, else makes it one of this block.
    fn set(&self, name: &str, value: Value) {
        let mut scope = Some(self);
        while let Some(names) = scope {
            if let Some(known) = names.0.own.borrow_mut().get_mut(name) {
                *known = value;
                return;
            }
            scope = names.0.around.as_ref();
        }
        self.declare(name, value);
    }

    fn declare(&self, name: &str, value: Value) {
        self.0.own.borrow_mut().insert(name.to_owned(), value);
    }
}

/// The data of `data/rouge.jsonl`.
struct Data {
    pool: Vec<Json>,
    patterns: Vec<OnceLock<Option<Pattern>>>,
    words: Vec<OnceLock<Words>>,
    classes: Vec<Json>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    let mut lines = include_str!("../data/rouge.jsonl").lines();
    let parse = |line: &str| serde_json::from_str(line).unwrap_or_default();
    let pool: Vec<Json> = lines
        .by_ref()
        .take_while(|line| *line != "-")
        .map(parse)
        .collect();
    Data {
        patterns: pool.iter().map(|_| OnceLock::new()).collect(),
        words: pool.iter().map(|_| OnceLock::new()).collect(),
        pool,
        classes: lines.map(parse).collect(),
    }
});

type Places = HashMap<&'static str, usize>;

/// The places of the classes, by the name of the class and by the names of the language.
static NAMES: LazyLock<(Places, Places)> = LazyLock::new(|| {
    let (mut classes, mut names) = (HashMap::new(), HashMap::new());
    for (at, class) in DATA.classes.iter().enumerate() {
        classes.extend(class["name"].as_str().map(|name| (name, at)));
        let known = class["names"].as_array().into_iter().flatten();
        names.extend(known.filter_map(Json::as_str).map(|name| (name, at)));
    }
    (classes, names)
});

/// The main name of the lexer that `language` names.
pub(crate) fn tag(language: &str) -> Option<Class> {
    match language {
        "console" | "terminal" | "shell_session" | "shell-session" => Some("console"),
        "irb" | "pry" => Some("irb"),
        "plaintext" | "text" => Some("plaintext"),
        "escape" | "esc" => Some("escape"),
        _ => DATA.classes[*NAMES.1.get(language)?]["tag"].as_str(),
    }
}

pub(crate) fn pattern(at: usize) -> Done<&'static Pattern> {
    let pattern = DATA.patterns[at].get_or_init(|| {
        let of = &DATA.pool[at];
        Pattern::new(of[1].as_str()?, of[2].as_i64()?)
    });
    pattern.as_ref().ok_or(Stop::Unknown)
}

fn words(at: usize) -> &'static Words {
    DATA.words[at].get_or_init(|| {
        let list = DATA.pool[at][1].as_array().into_iter().flatten();
        let list: Vec<&str> = list.filter_map(Json::as_str).collect();
        let set = list.iter().copied().collect();
        Words { list, set }
    })
}

/// The source of a pattern and its flags, as Ruby puts it into another.
fn source(at: usize) -> String {
    let of = &DATA.pool[at];
    let flags = of[2].as_i64().unwrap_or_default();
    let pick = |wanted: bool| {
        let letters = [(4, 'm'), (1, 'i'), (2, 'x')];
        let picked = letters
            .iter()
            .filter(move |(flag, _)| (flags & flag != 0) == wanted);
        picked.map(|(_, letter)| *letter).collect::<String>()
    };
    let (on, off) = (pick(true), pick(false));
    let minus = if off.is_empty() { "" } else { "-" };
    format!("(?{on}{minus}{off}:{})", of[1].as_str().unwrap_or_default())
}

/// The class of lexers of this name.
pub(crate) fn class(name: &str) -> Done<Value> {
    match name {
        "PlainText" => Ok(Value::Other("PlainText")),
        _ => NAMES
            .0
            .get(name)
            .map(|at| Value::Class(*at))
            .ok_or(Stop::Unknown),
    }
}

/// A state of a lexer: one of its class, or one a block made.
#[derive(Debug, Clone)]
enum State {
    Named(&'static str, &'static [Json]),
    Made(Rc<Vec<Rule>>),
}

/// A rule of a state a block made.
#[derive(Debug)]
enum Rule {
    Mixin(State),
    Plain(PatternRef, Class, Value),
    Block(PatternRef, Rc<Closure>),
}

/// How often a lexer may match nothing in a row.
const EMPTY_MATCHES: u32 = 5;

/// A lexer at work.
#[derive(Debug)]
pub(crate) struct Lexer {
    class: usize,
    out: Out,
    /// `None` before its first use.
    stack: RefCell<Option<Vec<State>>>,
    vars: RefCell<HashMap<String, Value>>,
    /// The match whose rule runs.
    found: RefCell<Rc<Groups>>,
    /// The rules of the states that are being made.
    making: RefCell<Vec<Vec<Rule>>>,
    depth: Cell<u32>,
}

/// The method that runs: which class of the chain it is of, and which of its modules.
#[derive(Debug, Clone, Copy)]
struct Frame<'a> {
    method: &'a str,
    level: usize,
}

/// The methods of Rouge itself that a class may not have its own of here.
const OWN: [&str; 12] = [
    "step",
    "stream_tokens",
    "token",
    "groups",
    "push",
    "pop!",
    "goto",
    "delegate",
    "recurse",
    "continue_lex",
    "lex",
    "get_state",
];

impl Lexer {
    /// A lexer by its main name.
    pub(crate) fn new(tag: &str, out: &Out) -> Done<Self> {
        let class = NAMES.1.get(tag).ok_or(Stop::Unknown)?;
        Self::of(*class, out)
    }

    fn of(class: usize, out: &Out) -> Done<Self> {
        let lexer = Self {
            class,
            out: out.clone(),
            stack: RefCell::new(None),
            vars: RefCell::default(),
            found: RefCell::default(),
            making: RefCell::default(),
            depth: Cell::new(0),
        };
        if lexer.methods().any(|(name, _)| OWN.contains(&name)) {
            return Err(Stop::Unknown);
        }
        let vars: Vec<_> = lexer
            .chain()
            .filter_map(|class| class["vars"].as_object())
            .flatten()
            .collect();
        let names = Names::default();
        for (name, value) in vars.into_iter().rev() {
            let value = lexer.eval_constant(value, &names)?;
            lexer.vars.borrow_mut().insert(name.clone(), value);
        }
        Ok(lexer)
    }

    /// Its class, and those above.
    fn chain(&self) -> impl Iterator<Item = &'static Json> + use<> {
        std::iter::successors(DATA.classes.get(self.class), |class| {
            let parent = class["parent"].as_str()?;
            DATA.classes.get(*NAMES.0.get(parent)?)
        })
    }

    /// Its methods, the nearest first.
    fn methods(&self) -> impl Iterator<Item = (&'static str, &'static Json)> {
        let modules = self
            .chain()
            .filter_map(|class| class["methods"].as_array())
            .flatten();
        modules
            .filter_map(Json::as_object)
            .flatten()
            .map(|(name, body)| (name.as_str(), body))
    }

    fn state(&self, name: &str) -> Done<State> {
        let found = self
            .chain()
            .find_map(|class| class["states"].as_object()?.get_key_value(name));
        let (name, rules) = found.ok_or(Stop::Raise)?;
        // A state Rouge itself cannot read has none.
        rules
            .as_array()
            .map(|rules| State::Named(name, rules))
            .ok_or(Stop::Unknown)
    }

    fn with_stack<T>(&self, run: impl FnOnce(&mut Vec<State>) -> T) -> Done<T> {
        if self.stack.borrow().is_none() {
            let root = self.state("root")?;
            *self.stack.borrow_mut() = Some(vec![root]);
        }
        let mut stack = self.stack.borrow_mut();
        Ok(run(stack.get_or_insert_default()))
    }

    /// Back to the beginning (`reset!`).
    pub(crate) fn reset(&self) -> Done<()> {
        self.call_own("reset!", Vec::new(), None, 0).map(|_| ())
    }

    fn reset_itself(&self) -> Done<()> {
        *self.stack.borrow_mut() = None;
        let classes: Vec<_> = self.chain().collect();
        for class in classes.into_iter().rev() {
            for start in class["start"].as_array().into_iter().flatten() {
                self.run(start, &Names::default(), Vec::new(), None)?;
            }
        }
        Ok(())
    }

    fn emit(&self, token: Class, text: &str) {
        self.out.borrow_mut().push(token, text);
    }

    /// All that the rule matched, as a token.
    fn emit_match(&self, token: Class) {
        self.emit(token, self.group(0).as_deref().unwrap_or_default());
    }

    /// Lexes a text of its own.
    pub(crate) fn lex(&self, text: &str) -> Done<()> {
        self.reset()?;
        self.continue_lex(text)
    }

    /// Goes on with more of the text.
    pub(crate) fn continue_lex(&self, text: &str) -> Done<()> {
        if self.depth.get() > 40 {
            return Err(Stop::Unknown);
        }
        self.depth.set(self.depth.get() + 1);
        let mut at = 0;
        let mut empty = 0;
        while at < text.len() {
            let until = self.out.borrow().until;
            if until.is_some_and(|until| Instant::now() >= until) {
                return Err(Stop::Late);
            }
            let state = self.with_stack(|stack| stack.last().cloned())?;
            let state = state.ok_or(Stop::Raise)?;
            if !self.step(&state, text, &mut at, &mut empty)? {
                let c = text[at..].chars().next().map_or(1, char::len_utf8);
                self.emit("err", &text[at..at + c]);
                at += c;
            }
        }
        self.depth.set(self.depth.get() - 1);
        Ok(())
    }

    fn step(&self, state: &State, text: &str, at: &mut usize, empty: &mut u32) -> Done<bool> {
        match state {
            State::Named(_, rules) => {
                for rule in *rules {
                    if let Some(mixin) = rule.as_str() {
                        if self.step(&self.state(mixin)?, text, at, empty)? {
                            return Ok(true);
                        }
                        continue;
                    }
                    let place = rule[0]
                        .as_u64()
                        .and_then(|place| usize::try_from(place).ok());
                    let pattern = pattern(place.ok_or(Stop::Unknown)?)?;
                    let run = |lexer: &Self| {
                        let Some(token) = rule[1].as_str() else {
                            let found = Value::Match(lexer.found.borrow().clone());
                            return lexer.run(&rule[1], &Names::default(), vec![found], None);
                        };
                        lexer.emit_match(token);
                        let next = rule.get(2);
                        let several = next.and_then(Json::as_array).into_iter().flatten();
                        for next in next.into_iter().chain(several).filter_map(Json::as_str) {
                            lexer.go(next)?;
                        }
                        Ok(Value::Nil)
                    };
                    if let Some(done) = self.try_rule(pattern, text, at, empty, run)? {
                        return Ok(done);
                    }
                }
            }
            State::Made(rules) => {
                for rule in rules.iter() {
                    let (pattern, closure) = match rule {
                        Rule::Mixin(state) => {
                            if self.step(state, text, at, empty)? {
                                return Ok(true);
                            }
                            continue;
                        }
                        Rule::Plain(pattern, ..) => (pattern, None),
                        Rule::Block(pattern, closure) => (pattern, Some(closure)),
                    };
                    let run = |lexer: &Self| {
                        if let Some(closure) = closure {
                            let found = Value::Match(lexer.found.borrow().clone());
                            return lexer.run(closure.tree, &closure.names, vec![found], None);
                        }
                        if let Rule::Plain(_, token, next) = rule {
                            lexer.emit_match(token);
                            match next {
                                Value::Symbol(next) => lexer.go(next)?,
                                Value::Nil => {}
                                _ => return Err(Stop::Unknown),
                            }
                        }
                        Ok(Value::Nil)
                    };
                    if let Some(done) = self.try_rule(pattern.get()?, text, at, empty, run)? {
                        return Ok(done);
                    }
                }
            }
        }
        Ok(false)
    }

    /// Tries a rule. `None` when it is not for what comes next.
    fn try_rule(
        &self,
        pattern: &Pattern,
        text: &str,
        at: &mut usize,
        empty: &mut u32,
        run: impl FnOnce(&Self) -> Done<Value>,
    ) -> Done<Option<bool>> {
        let Some(found) = pattern.at(text, *at).map_err(|()| Stop::Unknown)? else {
            return Ok(None);
        };
        let start = std::mem::replace(at, found.end);
        if start == *at {
            *empty += 1;
            if *empty > EMPTY_MATCHES {
                return Ok(Some(false));
            }
        } else {
            *empty = 0;
        }
        *self.found.borrow_mut() = Rc::new(found);
        match run(self) {
            Ok(_) | Err(Stop::Return(_)) => Ok(Some(true)),
            Err(Stop::Fallthrough) => {
                *at = start;
                Ok(None)
            }
            Err(stop) => Err(stop),
        }
    }

    fn group(&self, at: usize) -> Option<String> {
        self.found.borrow().all.get(at).cloned().flatten()
    }

    /// Where a rule says to go: into a state, `:push` or `:pop!`.
    fn go(&self, next: &str) -> Done<()> {
        match next {
            "pop!" => {
                let popped = self.with_stack(Vec::pop)?;
                popped.map(|_| ()).ok_or(Stop::Raise)
            }
            "push" => self.with_stack(|stack| {
                let last = stack.last().cloned();
                stack.extend(last);
            }),
            name => {
                let state = self.state(name)?;
                self.with_stack(|stack| stack.push(state))
            }
        }
    }

    fn eval_constant(&self, tree: &'static Json, names: &Names) -> Done<Value> {
        self.eval(tree, names, None)
    }

    /// Runs a `["fn", parameters, body]`.
    fn run(
        &self,
        tree: &'static Json,
        around: &Names,
        given: Vec<Value>,
        frame: Option<Frame<'_>>,
    ) -> Done<Value> {
        let names = around.inside();
        let mut given = given;
        if let ([Value::List(list)], Some(2..)) = (&given[..], tree[1].as_array().map(Vec::len)) {
            // Each pair of a hash comes as two.
            let pair = list.borrow().clone();
            given = pair;
        }
        let mut given = given.into_iter();
        for parameter in tree[1].as_array().into_iter().flatten() {
            let (name, default) = match parameter {
                Json::String(name) => (name.as_str(), None),
                other => (other[0].as_str().unwrap_or_default(), Some(&other[1])),
            };
            let value = match (given.next(), default) {
                (Some(value), _) => value,
                (None, Some(default)) => self.eval(default, &names, frame)?,
                (None, None) => Value::Nil,
            };
            names.declare(name, value);
        }
        self.eval(&tree[2], &names, frame)
    }

    /// Calls a method of the lexer: its own from `level` on, else what Rouge has.
    fn call_own(
        &self,
        name: &str,
        given: Vec<Value>,
        block: Option<Rc<Closure>>,
        level: usize,
    ) -> Done<Value> {
        let own = self.methods().filter(|(own, _)| *own == name).nth(level);
        if let Some((_, tree)) = own {
            let frame = Frame {
                method: name,
                level,
            };
            return match self.run(tree, &Names::default(), given, Some(frame)) {
                Err(Stop::Return(value)) => Ok(value),
                done => done,
            };
        }
        self.built_in(name, given, block)
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each method of Rouge")]
    fn built_in(&self, name: &str, given: Vec<Value>, block: Option<Rc<Closure>>) -> Done<Value> {
        let mut given = given.into_iter();
        let mut next = || given.next().unwrap_or(Value::Nil);
        match name {
            "token" => match (next(), next()) {
                (Value::Token(token), Value::Text(text)) => self.emit(token, &text),
                // A group that took no part.
                (Value::Token(_), Value::Nil) => {}
                (Value::Token(_), _) => return Err(Stop::Unknown),
                _ => return Err(Stop::Raise),
            },
            "groups" => {
                for (at, token) in given.enumerate() {
                    match token {
                        Value::Token(token) => {
                            self.emit(token, self.group(at + 1).as_deref().unwrap_or_default());
                        }
                        Value::Nil if self.group(at + 1).is_none_or(|group| group.is_empty()) => {}
                        _ => return Err(Stop::Unknown),
                    }
                }
            }
            "push" => match (next(), block) {
                (Value::Nil, None) => self.go("push")?,
                (Value::Nil, Some(block)) => {
                    let state = self.make(&block)?;
                    self.with_stack(|stack| stack.push(state))?;
                }
                (name, _) => {
                    let state = self.state(&name.name()?)?;
                    self.with_stack(|stack| stack.push(state))?;
                }
            },
            "pop!" => {
                let times = match next() {
                    Value::Nil => 1,
                    times => usize::try_from(times.int()?).map_err(|_| Stop::Raise)?,
                };
                let popped = self.with_stack(|stack| {
                    let left = stack.len().saturating_sub(times);
                    let some = !stack.is_empty();
                    stack.truncate(left);
                    some
                })?;
                if !popped {
                    return Err(Stop::Raise);
                }
            }
            "goto" => {
                let state = self.state(&next().name()?)?;
                self.with_stack(|stack| match stack.last_mut() {
                    Some(last) => {
                        *last = state;
                        Ok(())
                    }
                    None => Err(Stop::Raise),
                })??;
            }
            "delegate" => {
                let to = next();
                let text = match next() {
                    Value::Text(text) => text.to_string(),
                    Value::Nil => self.group(0).unwrap_or_default(),
                    _ => return Err(Stop::Unknown),
                };
                match to {
                    Value::Lexer(lexer) => lexer.continue_lex(&text)?,
                    Value::Itself => {
                        let found = self.found.borrow().clone();
                        self.continue_lex(&text)?;
                        *self.found.borrow_mut() = found;
                    }
                    Value::Class(class) => {
                        let lexer = Self::of(class, &self.out)?;
                        lexer.depth.set(self.depth.get());
                        lexer.lex(&text)?;
                    }
                    Value::Other("PlainText") => self.emit("", &text),
                    Value::Plain(token) => self.emit(token, &text),
                    _ => return Err(Stop::Unknown),
                }
            }
            "recurse" => {
                let given = vec![Value::Class(self.class), next()];
                return self.built_in("delegate", given, None);
            }
            "reset!" => self.reset_itself()?,
            "reset_stack" => {
                let root = self.state("root")?;
                *self.stack.borrow_mut() = Some(vec![root]);
            }
            "fallthrough!" => return Err(Stop::Fallthrough),
            "raise" => return Err(Stop::Raise),
            "state?" => {
                let name = next().name()?;
                let last = self.with_stack(|stack| stack.last().map(State::name))?;
                return Ok(Value::Bool(last.ok_or(Stop::Raise)? == Some(&*name)));
            }
            // Only how high it is.
            "stack" => {
                let height = self.with_stack(|stack| stack.len())?;
                return Ok(Value::list(vec![Value::Nil; height]));
            }
            "state" => {
                let last = self.with_stack(|stack| stack.last().map(State::name))?;
                let name = last.ok_or(Stop::Raise)?.ok_or(Stop::Unknown)?;
                return Ok(Value::Symbol(name.into()));
            }
            // A copy has the same stack, so that it goes on where this one is.
            "clone" => return Ok(Value::Itself),
            "in_state?" => {
                let name = next().name()?;
                let any =
                    |stack: &mut Vec<State>| stack.iter().any(|state| state.name() == Some(&*name));
                return self.with_stack(any).map(Value::Bool);
            }
            "options" => return Ok(Value::Map(Rc::default())),
            // No lexer here is given any option.
            "lexer_option" => return Ok(Value::Nil),
            "lambda" | "proc" => return block.map(Value::Closure).ok_or(Stop::Unknown),
            "instance_variable_defined?" => {
                let name = next().name()?;
                return Ok(Value::Bool(self.vars.borrow().contains_key(&*name)));
            }
            "rule" => {
                let Value::Pattern(pattern) = next() else {
                    return Err(Stop::Unknown);
                };
                let rule = match (next(), block) {
                    (Value::Token(token), None) => Rule::Plain(pattern, token, next()),
                    (Value::Nil, Some(block)) => Rule::Block(pattern, block),
                    _ => return Err(Stop::Unknown),
                };
                self.add_rule(rule)?;
            }
            "mixin" => {
                let state = self.state(&next().name()?)?;
                self.add_rule(Rule::Mixin(state))?;
            }
            _ => return Err(Stop::Unknown),
        }
        Ok(Value::Nil)
    }

    fn add_rule(&self, rule: Rule) -> Done<()> {
        let mut making = self.making.borrow_mut();
        making.last_mut().ok_or(Stop::Unknown)?.push(rule);
        Ok(())
    }

    /// The state a block describes.
    fn make(&self, block: &Closure) -> Done<State> {
        self.making.borrow_mut().push(Vec::new());
        let made = self.run(block.tree, &block.names, Vec::new(), None);
        let rules = self.making.borrow_mut().pop().unwrap_or_default();
        made.map(|_| State::Made(Rc::new(rules)))
    }

    /// What the class says of `name` (`self.class.keywords`).
    fn class_value(&self, name: &str) -> Done<Value> {
        let value = self
            .chain()
            .find_map(|class| class["values"].as_object()?.get(name));
        self.eval_constant(value.ok_or(Stop::Unknown)?, &Names::default())
    }

    fn eval_all(
        &self,
        trees: &'static [Json],
        names: &Names,
        frame: Option<Frame<'_>>,
    ) -> Done<Vec<Value>> {
        trees
            .iter()
            .map(|tree| self.eval(tree, names, frame))
            .collect()
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each kind of tree")]
    fn eval(&self, tree: &'static Json, names: &Names, frame: Option<Frame<'_>>) -> Done<Value> {
        let parts = match tree {
            Json::Null => return Ok(Value::Nil),
            Json::Bool(value) => return Ok(Value::Bool(*value)),
            Json::Number(number) => return number.as_i64().map(Value::Int).ok_or(Stop::Unknown),
            Json::Array(parts) => parts.as_slice(),
            _ => return Err(Stop::Unknown),
        };
        let eval = |at: usize| self.eval(&tree[at], names, frame);
        let word = |at: usize| tree[at].as_str().ok_or(Stop::Unknown);
        Ok(
            match parts.first().and_then(Json::as_str).ok_or(Stop::Unknown)? {
                "s" => Value::text(word(1)?),
                ":" => Value::Symbol(word(1)?.into()),
                "t" => Value::Token(word(1)?),
                "k" => {
                    let at = tree[1].as_u64().and_then(|at| usize::try_from(at).ok());
                    let at = at.ok_or(Stop::Unknown)?;
                    if DATA.pool[at][0] == "re" {
                        Value::Pattern(PatternRef::Shared(at))
                    } else {
                        Value::Words(words(at))
                    }
                }
                "L" => class(word(1)?)?,
                "C" => Value::Other(word(1)?),
                "new" => self.instance(&class(word(1)?)?, &[])?,
                "do" => {
                    let mut last = Value::Nil;
                    for part in &parts[1..] {
                        last = self.eval(part, names, frame)?;
                    }
                    last
                }
                "v" => names.get(word(1)?).unwrap_or(Value::Nil),
                "v=" => {
                    let value = eval(2)?;
                    names.set(word(1)?, value.clone());
                    value
                }
                "@" => self
                    .vars
                    .borrow()
                    .get(word(1)?)
                    .cloned()
                    .unwrap_or(Value::Nil),
                "@?" => Value::Bool(self.vars.borrow().contains_key(word(1)?)),
                "@=" => {
                    let value = eval(2)?;
                    self.vars
                        .borrow_mut()
                        .insert(word(1)?.to_owned(), value.clone());
                    value
                }
                "m=" => {
                    let values = match eval(2)? {
                        Value::List(list) => list.borrow().clone(),
                        value => vec![value],
                    };
                    let targets = tree[1].as_array().into_iter().flatten();
                    for (at, target) in targets.enumerate() {
                        let value = values.get(at).cloned().unwrap_or(Value::Nil);
                        let name = target[1].as_str().ok_or(Stop::Unknown)?;
                        if target[0] == "v=" {
                            names.set(name, value);
                        } else {
                            self.vars.borrow_mut().insert(name.to_owned(), value);
                        }
                    }
                    Value::Nil
                }
                "if" => eval(if eval(1)?.truthy() { 2 } else { 3 })?,
                "and" => {
                    let left = eval(1)?;
                    if left.truthy() { eval(2)? } else { left }
                }
                "or" => {
                    let left = eval(1)?;
                    if left.truthy() { left } else { eval(2)? }
                }
                "case" => {
                    let subject = eval(1)?;
                    for when in tree[2].as_array().into_iter().flatten() {
                        for case in when[0].as_array().into_iter().flatten() {
                            let case = self.eval(case, names, frame)?;
                            if case.matches(&subject)? {
                                return self.eval(&when[1], names, frame);
                            }
                        }
                    }
                    eval(3)?
                }
                "while" => {
                    let mut rounds = 0;
                    while eval(1)?.truthy() {
                        rounds += 1;
                        match eval(2) {
                            Err(Stop::Break) => break,
                            Err(stop) => return Err(stop),
                            Ok(_) if rounds > 100_000 => return Err(Stop::Unknown),
                            Ok(_) => {}
                        }
                    }
                    Value::Nil
                }
                "next" | "return" => return Err(Stop::Return(eval(1)?)),
                "break" => return Err(Stop::Break),
                "[]" => Value::list(self.eval_all(&parts[1..], names, frame)?),
                "{}" => {
                    let mut pairs = Vec::new();
                    for pair in &parts[1..] {
                        let key = self.eval(&pair[0], names, frame)?;
                        pairs.push((key, self.eval(&pair[1], names, frame)?));
                    }
                    Value::Map(Rc::new(RefCell::new(pairs)))
                }
                ".." => {
                    let end = match eval(2)? {
                        Value::Nil => None,
                        end => Some(end.int()?),
                    };
                    Value::Range(eval(1)?.int()?, end, tree[3] == true)
                }
                "str" | "sym" => {
                    let mut text = String::new();
                    for part in &parts[1..] {
                        text.push_str(&self.eval(part, names, frame)?.shown()?);
                    }
                    if parts[0] == "sym" {
                        Value::Symbol(text.into())
                    } else {
                        Value::text(&text)
                    }
                }
                "re" => {
                    let mut source = String::new();
                    for part in tree[1].as_array().into_iter().flatten() {
                        match self.eval(part, names, frame)? {
                            Value::Pattern(PatternRef::Shared(at)) => {
                                source.push_str(&self::source(at));
                            }
                            part => source.push_str(&part.shown()?),
                        }
                    }
                    let flags = tree[2].as_i64().unwrap_or_default();
                    let pattern = Pattern::new(&source, flags).ok_or(Stop::Unknown)?;
                    Value::Pattern(PatternRef::Own(Rc::new(pattern)))
                }
                "cv" => self.class_value(word(1)?)?,
                "fn" => Value::Closure(Rc::new(Closure {
                    tree,
                    names: names.clone(),
                })),
                "super" => {
                    let frame = frame.ok_or(Stop::Unknown)?;
                    self.call_own(frame.method, Vec::new(), None, frame.level + 1)?
                }
                "call" => return self.call(tree, names, frame),
                _ => return Err(Stop::Unknown),
            },
        )
    }

    /// `Class.new(options)`.
    fn instance(&self, class: &Value, given: &[Value]) -> Done<Value> {
        Ok(match (class, given.first()) {
            (Value::Class(class), _) => {
                let lexer = Self::of(*class, &self.out)?;
                lexer.depth.set(self.depth.get() + 1);
                Value::Lexer(Rc::new(lexer))
            }
            (_, Some(Value::Map(options))) => {
                let options = options.borrow();
                let token = options.iter().find_map(|(_, value)| match value {
                    Value::Token(token) => Some(*token),
                    _ => None,
                });
                Value::Plain(token.unwrap_or_default())
            }
            _ => Value::Plain(""),
        })
    }

    /// `Lexer.find_fancy`: a lexer for the language of a block, or for what the code looks like.
    fn find(&self, language: &str, code: &str) -> Done<Value> {
        if language.contains('?') {
            return Err(Stop::Unknown);
        }
        if language == "guess" {
            return if looks_like_nothing(code) {
                Ok(Value::Plain(""))
            } else {
                Err(Stop::Unknown)
            };
        }
        match tag(language) {
            Some("plaintext") => Ok(Value::Plain("")),
            None => Ok(Value::Nil),
            Some(tag) => {
                let class = NAMES.1.get(tag).ok_or(Stop::Unknown)?;
                self.instance(&Value::Class(*class), &[])
            }
        }
    }

    /// `["call", receiver, name, arguments, block]`.
    fn call(&self, tree: &'static Json, names: &Names, frame: Option<Frame<'_>>) -> Done<Value> {
        let name = tree[2].as_str().ok_or(Stop::Unknown)?;
        let arguments = tree[3].as_array().map_or(&[][..], Vec::as_slice);
        let block = match tree.get(4) {
            Some(block) if block[0] == "fn" => Some(Rc::new(Closure {
                tree: block,
                names: names.clone(),
            })),
            Some(_) => return Err(Stop::Unknown),
            None => None,
        };
        let receiver = &tree[1];
        if receiver[0] == "me" || receiver[0] == "self" {
            let given = self.eval_all(arguments, names, frame)?;
            if name == "token" && given.len() == 1 {
                let Value::Token(token) = given[0] else {
                    return Err(Stop::Raise);
                };
                self.emit_match(token);
                return Ok(Value::Nil);
            }
            return self.call_own(name, given, block, 0);
        }
        let of = self.eval(receiver, names, frame)?;
        let given = self.eval_all(arguments, names, frame)?;
        if name == "downcase!" && receiver[0] == "v" {
            let lower = Value::text(&of.str()?.to_lowercase());
            names.set(receiver[1].as_str().ok_or(Stop::Unknown)?, lower);
            return Ok(Value::Nil);
        }
        let each = |closure: &Closure, given: Vec<Value>| match self.run(
            closure.tree,
            &closure.names,
            given,
            None,
        ) {
            Err(Stop::Return(value)) => Ok(value),
            done => done,
        };
        match (&of, name, block) {
            (Value::Closure(closure), "call" | "[]", None) => each(closure, given),
            (Value::Lexer(_), "nil?" | "nil!" | "!", None) => of.call(name, &given),
            (Value::Lexer(lexer), _, block) => lexer.call_own(name, given, block, 0),
            (Value::Class(_) | Value::Other("PlainText"), "new", None) => {
                self.instance(&of, &given)
            }
            (Value::Other("Lexer"), "guess_by_mimetype", None) => {
                let wanted = given.first().ok_or(Stop::Unknown)?.str()?;
                let mut found = DATA.classes.iter().enumerate().filter(|(_, class)| {
                    let mut mimes = class["mimes"].as_array().into_iter().flatten();
                    mimes.any(|mime| mime == &*wanted)
                });
                match (found.next(), found.next()) {
                    (None, _) => Ok(Value::Other("PlainText")),
                    (Some((at, _)), None) if &*wanted != "text/plain" => Ok(Value::Class(at)),
                    _ => Err(Stop::Unknown),
                }
            }
            (Value::Other("Lexer"), "find_fancy", None) => {
                let language = given.first().ok_or(Stop::Unknown)?.str()?;
                let code = given.get(1).map_or(Ok("".into()), Value::str)?;
                self.find(&language, &code)
            }
            (_, "tap", Some(block)) => {
                each(&block, vec![of.clone()])?;
                Ok(of)
            }
            (_, "each" | "any?" | "all?", Some(block)) => {
                let any = name == "any?";
                for item in of.items()? {
                    let true_of_it = each(&block, vec![item])?.truthy();
                    if name != "each" && true_of_it == any {
                        return Ok(Value::Bool(any));
                    }
                }
                Ok(if name == "each" {
                    of
                } else {
                    Value::Bool(!any)
                })
            }
            (_, _, Some(_)) => Err(Stop::Unknown),
            (_, _, None) => of.call(name, &given),
        }
    }
}

impl State {
    fn name(&self) -> Option<&'static str> {
        match self {
            Self::Named(name, _) => Some(name),
            Self::Made(_) => None,
        }
    }
}

/// Whether no lexer would know the code for its own, so that it is plain text.
fn looks_like_nothing(code: &str) -> bool {
    const MARKS: [&str; 26] = [
        "#!",
        "#lang",
        "#compdef",
        "#autoload",
        "#spc",
        "#option",
        "#amk",
        "<?",
        "<!",
        "html",
        "biml",
        "index: ",
        "diff",
        "+++",
        "%!",
        "%pdf",
        "%fdf",
        "%yaml",
        "-*-",
        "vim:",
        "vi:",
        "ex:",
        "\\document",
        "\\input",
        "\\relax",
        "\\provides",
    ];
    let code = code.to_lowercase();
    !MARKS.iter().any(|mark| code.contains(mark))
}
