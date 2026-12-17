//! The expression language: evaluation.
//!
//! [`Data`] holds the input, the template's vars and derive rules and the
//! settings that formats use. Vars and derived fields are worked out when
//! first used, so they may refer to each other in any order; a cycle is an
//! error. [`Scope`] carries the loop items, page values and `@`.

use crate::expr::{Arg, BinOp, Expr, Part, Tpl, UnOp};
use crate::format::{self, Locale, Rounding};
use crate::value::{Value, compare, equal, parse_num};
use rust_decimal::Decimal;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

/// An error from evaluating an expression. `code` is E-EXPR (the
/// template is wrong), E-DATA (the input does not fit) or E-LIMIT.
#[derive(Debug, Clone, PartialEq)]
pub struct EvalError {
    pub code: &'static str,
    pub message: String,
}

impl EvalError {
    pub fn expr(m: impl Into<String>) -> EvalError {
        EvalError { code: "E-EXPR", message: m.into() }
    }
    pub fn data(m: impl Into<String>) -> EvalError {
        EvalError { code: "E-DATA", message: m.into() }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for EvalError {}

type R<T> = Result<T, EvalError>;

/// What formats and missing data follow.
#[derive(Debug, Clone)]
pub struct Settings {
    pub locale: &'static Locale,
    pub currency: String,
    pub timezone: String,
    pub rounding: Rounding,
    /// `options.missing: error`.
    pub strict: bool,
    pub empty_text: String,
    /// The render date, ISO (`2026-12-16`).
    pub render_date: String,
    /// Expression steps allowed in one render.
    pub max_steps: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            locale: format::locale("en-US").expect("en-US is built in"),
            currency: "USD".into(),
            timezone: "UTC".into(),
            rounding: Rounding::HalfUp,
            strict: false,
            empty_text: String::new(),
            render_date: "1970-01-01".into(),
            max_steps: 50_000_000,
        }
    }
}

/// One part of a derive key: `lines[]` is `lines`, each item.
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub name: String,
    pub each: bool,
}

/// Parses a derive key such as `lines[]` or `stops[].items[]`.
pub fn parse_derive_key(key: &str) -> Option<Vec<Seg>> {
    let mut out = Vec::new();
    for part in key.split('.') {
        let (name, each) = match part.strip_suffix("[]") {
            Some(n) => (n, true),
            None => (part, false),
        };
        if name.is_empty() || !name.chars().all(|c| c == '_' || c.is_alphanumeric()) {
            return None;
        }
        out.push(Seg { name: name.to_owned(), each });
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Fields added to every item at a path, in order.
#[derive(Debug, Clone)]
pub struct Derive {
    pub key: String,
    pub path: Vec<Seg>,
    pub fields: Vec<(String, Expr)>,
}

/// The input and everything worked out from it.
pub struct Data {
    pub settings: Settings,
    root: Value,
    vars: HashMap<String, Expr>,
    derive: Vec<Derive>,
    var_cache: RefCell<HashMap<String, Value>>,
    root_cache: RefCell<HashMap<String, Value>>,
    busy: RefCell<Vec<String>>,
    steps: Cell<u64>,
}

/// Where an expression is evaluated: loop items (innermost first), the
/// page it lands on.
#[derive(Clone, Default)]
pub struct Scope {
    frame: Option<Rc<Frame>>,
    page: Option<Rc<PageVals>>,
}

struct Frame {
    name: Option<String>,
    item: Value,
    index: usize,
    count: usize,
    group: Option<Value>,
    parent: Option<Rc<Frame>>,
}

/// Values known once the body is on pages.
#[derive(Debug, Clone, Default)]
pub struct PageVals {
    pub page: usize,
    pub pages: usize,
    /// `$acc`: an object of accumulators, each {page, before, to_date, total}.
    pub acc: Value,
}

impl Scope {
    pub fn root() -> Scope {
        Scope::default()
    }

    /// Inside a loop over a list: `name` (from `as`) and `@` are `item`.
    pub fn item(&self, name: Option<&str>, item: Value, index: usize, count: usize) -> Scope {
        Scope {
            frame: Some(Rc::new(Frame { name: name.map(str::to_owned), item, index, count, group: None, parent: self.frame.clone() })),
            page: self.page.clone(),
        }
    }

    /// Inside a group of a table's `group_by`: `$group.key`, `$group.items`.
    pub fn group(&self, key: Value, items: Value) -> Scope {
        let mut g = BTreeMap::new();
        g.insert("key".to_owned(), key);
        g.insert("items".to_owned(), items);
        let (index, count) = self.frame.as_ref().map_or((0, 1), |f| (f.index, f.count));
        Scope {
            frame: Some(Rc::new(Frame { name: None, item: self.current().unwrap_or_default(), index, count, group: Some(Value::obj(g)), parent: self.frame.clone() })),
            page: self.page.clone(),
        }
    }

    /// On a page: `$page`, `$pages`, `$acc`.
    pub fn page(&self, p: PageVals) -> Scope {
        Scope { frame: self.frame.clone(), page: Some(Rc::new(p)) }
    }

    /// The current item (`@`), if inside a loop.
    pub fn current(&self) -> Option<Value> {
        self.frame.as_ref().map(|f| f.item.clone())
    }

    pub fn page_vals(&self) -> Option<&PageVals> {
        self.page.as_deref()
    }
}

/// The text of a path expression, for messages.
pub fn path_text(e: &Expr) -> String {
    match e {
        Expr::Name(n) => n.clone(),
        Expr::Item => "@".into(),
        Expr::Var(v) => format!("${v}"),
        Expr::Member(b, n) => format!("{}.{n}", path_text(b)),
        Expr::Index(b, i) => match &**i {
            Expr::Num(n) => format!("{}[{n}]", path_text(b)),
            Expr::Str(s) => format!("{}[\"{s}\"]", path_text(b)),
            _ => format!("{}[…]", path_text(b)),
        },
        Expr::Call(n, _) => format!("{n}(…)"),
        _ => "the value".into(),
    }
}

fn num_arith(op: BinOp, a: Decimal, b: Decimal) -> R<Decimal> {
    let r = match op {
        BinOp::Add => a.checked_add(b),
        BinOp::Sub => a.checked_sub(b),
        BinOp::Mul => a.checked_mul(b),
        BinOp::Div => {
            if b.is_zero() {
                return Err(EvalError::data("division by zero"));
            }
            a.checked_div(b)
        }
        BinOp::Rem => {
            if b.is_zero() {
                return Err(EvalError::data("remainder of division by zero"));
            }
            a.checked_rem(b)
        }
        _ => unreachable!("not arithmetic"),
    };
    r.ok_or_else(|| EvalError::data("a number is too large"))
}

fn op_name(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        _ => "?",
    }
}

fn quote(v: &Value) -> String {
    match v {
        Value::Str(s) => format!("'{s}'"),
        other => format!("{} ({})", other.display("null"), other.kind()),
    }
}

/// The arguments of a call or filter. `first` is the value a filter is
/// applied to (`x | f(a)` is `f(x, a)`).
struct Args<'a> {
    first: Option<Value>,
    pos: Vec<&'a Expr>,
    named: Vec<(&'a str, &'a Expr)>,
    fname: &'a str,
}

impl<'a> Args<'a> {
    fn new(fname: &'a str, first: Option<Value>, args: &'a [Arg]) -> Args<'a> {
        let mut pos = Vec::new();
        let mut named = Vec::new();
        for a in args {
            match &a.name {
                Some(n) => named.push((n.as_str(), &a.value)),
                None => pos.push(&a.value),
            }
        }
        Args { first, pos, named, fname }
    }

    fn len(&self) -> usize {
        self.pos.len() + usize::from(self.first.is_some())
    }

    /// The expression of positional argument `i` (None for the filtered
    /// value or past the end).
    fn expr(&self, i: usize) -> Option<&'a Expr> {
        match self.first {
            Some(_) if i == 0 => None,
            Some(_) => self.pos.get(i - 1).copied(),
            None => self.pos.get(i).copied(),
        }
    }

    fn need(&self, n: usize) -> R<()> {
        if self.len() < n {
            return Err(EvalError::expr(format!("{} needs {n} argument{}", self.fname, if n == 1 { "" } else { "s" })));
        }
        Ok(())
    }
}

impl Data {
    pub fn new(settings: Settings, root: Value, vars: Vec<(String, Expr)>, derive: Vec<Derive>) -> Data {
        Data {
            settings,
            root,
            vars: vars.into_iter().collect(),
            derive,
            var_cache: RefCell::default(),
            root_cache: RefCell::default(),
            busy: RefCell::default(),
            steps: Cell::new(0),
        }
    }

    /// Steps used so far.
    pub fn steps(&self) -> u64 {
        self.steps.get()
    }

    pub fn has_var(&self, name: &str) -> bool {
        self.vars.contains_key(name)
    }

    /// The input with derived fields added (the whole document).
    pub fn root(&self) -> R<Value> {
        let Value::Obj(o) = &self.root else { return Ok(self.root.clone()) };
        let mut out = BTreeMap::new();
        for k in o.keys() {
            out.insert(k.clone(), self.root_value(k)?);
        }
        Ok(Value::obj(out))
    }

    /// A var's value.
    pub fn var(&self, name: &str) -> R<Value> {
        if let Some(v) = self.var_cache.borrow().get(name) {
            return Ok(v.clone());
        }
        let Some(e) = self.vars.get(name) else {
            return Err(EvalError::expr(format!("${name} is not a var of this template")));
        };
        let key = format!("${name}");
        self.enter(&key)?;
        let r = self.eval(e, &Scope::root());
        self.busy.borrow_mut().pop();
        let v = r.map_err(|e| EvalError { code: e.code, message: format!("in var {name}: {}", e.message) })?;
        self.var_cache.borrow_mut().insert(name.to_owned(), v.clone());
        Ok(v)
    }

    fn enter(&self, key: &str) -> R<()> {
        let mut busy = self.busy.borrow_mut();
        if let Some(at) = busy.iter().position(|b| b == key) {
            let mut chain: Vec<String> = busy[at..].to_vec();
            chain.push(key.to_owned());
            return Err(EvalError::expr(format!("values depend on each other in a circle: {}", chain.join(" → "))));
        }
        busy.push(key.to_owned());
        Ok(())
    }

    /// A key at the root of the input, with its derive rules applied.
    fn root_value(&self, name: &str) -> R<Value> {
        if let Some(v) = self.root_cache.borrow().get(name) {
            return Ok(v.clone());
        }
        let raw = self.root.get(name);
        let rules: Vec<&Derive> = self.derive.iter().filter(|d| d.path[0].name == name).collect();
        if rules.is_empty() {
            return Ok(raw);
        }
        self.enter(name)?;
        let mut v = raw;
        let mut result = Ok(());
        for d in rules {
            match self.apply_at(v.clone(), d.path[0].each, &d.path[1..], &d.fields) {
                Ok(n) => v = n,
                Err(e) => {
                    result = Err(EvalError { code: e.code, message: format!("in derive {}: {}", d.key, e.message) });
                    break;
                }
            }
        }
        self.busy.borrow_mut().pop();
        result?;
        self.root_cache.borrow_mut().insert(name.to_owned(), v.clone());
        Ok(v)
    }

    fn apply_at(&self, v: Value, each: bool, rest: &[Seg], fields: &[(String, Expr)]) -> R<Value> {
        if !each {
            return self.apply_item(v, 0, 1, rest, fields);
        }
        match &v {
            Value::List(l) => {
                let n = l.len();
                let mut out = Vec::with_capacity(n);
                for (i, item) in l.iter().enumerate() {
                    out.push(self.apply_item(item.clone(), i, n, rest, fields)?);
                }
                Ok(Value::list(out))
            }
            _ => Ok(v),
        }
    }

    fn apply_item(&self, item: Value, index: usize, count: usize, rest: &[Seg], fields: &[(String, Expr)]) -> R<Value> {
        let Value::Obj(o) = &item else { return Ok(item) };
        let mut obj: BTreeMap<String, Value> = (**o).clone();
        if let Some((seg, more)) = rest.split_first() {
            let child = obj.get(&seg.name).cloned().unwrap_or(Value::Missing);
            if !matches!(child, Value::Missing) {
                let n = self.apply_at(child, seg.each, more, fields)?;
                obj.insert(seg.name.clone(), n);
            }
            return Ok(Value::obj(obj));
        }
        for (k, e) in fields {
            let s = Scope::root().item(None, Value::obj(obj.clone()), index, count);
            let v = self.eval(e, &s).map_err(|err| EvalError { code: err.code, message: format!("field {k} of item {}: {}", index + 1, err.message) })?;
            obj.insert(k.clone(), v);
        }
        Ok(Value::obj(obj))
    }

    fn step(&self) -> R<()> {
        let n = self.steps.get() + 1;
        self.steps.set(n);
        if n > self.settings.max_steps {
            return Err(EvalError { code: "E-LIMIT", message: format!("expressions took more than {} steps", self.settings.max_steps) });
        }
        Ok(())
    }

    /// Evaluates an expression.
    pub fn eval(&self, e: &Expr, s: &Scope) -> R<Value> {
        self.ev(e, s, false)
    }

    /// Whether a condition holds.
    pub fn test(&self, e: &Expr, s: &Scope) -> R<bool> {
        Ok(self.eval(e, s)?.truthy())
    }

    /// The items of a list expression (`each`). Null gives no items.
    pub fn items(&self, e: &Expr, s: &Scope) -> R<Vec<Value>> {
        match self.eval(e, s)? {
            Value::List(l) => Ok((*l).clone()),
            Value::Null | Value::Missing => Ok(Vec::new()),
            other => Err(EvalError::data(format!("{} should be a list, but is {}", path_text(e), other.kind()))),
        }
    }

    /// The text of a template.
    pub fn text(&self, t: &Tpl, s: &Scope) -> R<String> {
        let mut out = String::new();
        for p in &t.parts {
            match p {
                Part::Lit(l) => out.push_str(l),
                Part::Expr(e) => out.push_str(&self.eval(e, s)?.display(&self.settings.empty_text)),
            }
        }
        Ok(out)
    }

    fn missing(&self, e: &Expr, v: Value, soft: bool) -> R<Value> {
        if matches!(v, Value::Missing) && self.settings.strict && !soft {
            return Err(EvalError::data(format!("{} is not in the input", path_text(e))));
        }
        Ok(v)
    }

    fn ev(&self, e: &Expr, s: &Scope, soft: bool) -> R<Value> {
        self.step()?;
        match e {
            Expr::Null => Ok(Value::Null),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Num(n) => Ok(Value::Num(*n)),
            Expr::Str(t) => Ok(Value::str(t.as_str())),
            Expr::List(items) => Ok(Value::list(items.iter().map(|x| self.ev(x, s, false)).collect::<R<Vec<_>>>()?)),
            Expr::Item => match s.current() {
                Some(v) => Ok(v),
                None => Err(EvalError::expr("@ is only defined inside a repeat, list, table or list function")),
            },
            Expr::Name(n) => {
                let mut f = s.frame.as_deref();
                while let Some(fr) = f {
                    if fr.name.as_deref() == Some(n.as_str()) {
                        return Ok(fr.item.clone());
                    }
                    f = fr.parent.as_deref();
                }
                let v = self.root_value(n)?;
                self.missing(e, v, soft)
            }
            Expr::Var(n) => self.var_value(n, s),
            Expr::Member(b, name) => {
                let base = self.ev(b, s, soft)?;
                let v = base.get(name);
                if base.is_null() {
                    return Ok(base);
                }
                self.missing(e, v, soft)
            }
            Expr::Index(b, i) => {
                let base = self.ev(b, s, soft)?;
                let idx = self.ev(i, s, false)?;
                if base.is_null() {
                    return Ok(base);
                }
                let v = match &idx {
                    Value::Str(k) => base.get(k),
                    other => match other.as_num().and_then(|d| i64::try_from(d.trunc()).ok()) {
                        Some(n) => base.at(n),
                        None => return Err(EvalError::expr(format!("{} cannot be used as an index", quote(other)))),
                    },
                };
                self.missing(e, v, soft)
            }
            Expr::Unary(op, x) => {
                let v = self.ev(x, s, false)?;
                match op {
                    UnOp::Not => Ok(Value::Bool(!v.truthy())),
                    UnOp::Neg => {
                        if v.is_null() {
                            return Ok(Value::Null);
                        }
                        match v.as_num() {
                            Some(d) => Ok(Value::Num(-d)),
                            None => Err(EvalError::data(format!("cannot make {} negative", quote(&v)))),
                        }
                    }
                }
            }
            Expr::Cond(c, a, b) => {
                if self.ev(c, s, false)?.truthy() {
                    self.ev(a, s, soft)
                } else {
                    self.ev(b, s, soft)
                }
            }
            Expr::Binary(op, a, b) => self.binary(*op, a, b, s),
            Expr::Call(name, args) => self.call(name, None, args, s),
            Expr::Filter(x, name, args) => {
                let soft_input = matches!(name.as_str(), "default");
                let v = self.ev(x, s, soft_input)?;
                self.filter(name, v, args, s)
            }
        }
    }

    fn var_value(&self, n: &str, s: &Scope) -> R<Value> {
        let frame = s.frame.as_deref();
        let num = |x: usize| Value::Num(Decimal::from(x));
        fn in_loop<'f>(f: Option<&'f Frame>, n: &str) -> R<&'f Frame> {
            f.ok_or_else(|| EvalError::expr(format!("${n} is only defined inside a repeat, list or table")))
        }
        match n {
            "index" => return Ok(num(in_loop(frame, n)?.index)),
            "number" => return Ok(num(in_loop(frame, n)?.index + 1)),
            "count" => return Ok(num(in_loop(frame, n)?.count)),
            "first" => return Ok(Value::Bool(in_loop(frame, n)?.index == 0)),
            "last" => {
                let f = in_loop(frame, n)?;
                return Ok(Value::Bool(f.index + 1 == f.count));
            }
            "group" => {
                let mut f = frame;
                while let Some(fr) = f {
                    if let Some(g) = &fr.group {
                        return Ok(g.clone());
                    }
                    f = fr.parent.as_deref();
                }
                return Err(EvalError::expr("$group is only defined in a table's group_by header and footer"));
            }
            "page" | "pages" | "acc" => {
                let Some(p) = s.page.as_deref() else {
                    return Err(EvalError::expr(format!("${n} is only known once the body is on pages: use it in body text, a header, footer or fixed content")));
                };
                return Ok(match n {
                    "page" => num(p.page),
                    "pages" => num(p.pages),
                    _ => p.acc.clone(),
                });
            }
            "render" => {
                let mut o = BTreeMap::new();
                o.insert("date".to_owned(), Value::str(self.settings.render_date.as_str()));
                return Ok(Value::obj(o));
            }
            _ => {}
        }
        self.var(n)
    }

    fn binary(&self, op: BinOp, a: &Expr, b: &Expr, s: &Scope) -> R<Value> {
        match op {
            BinOp::And => {
                let x = self.ev(a, s, false)?;
                if !x.truthy() {
                    return Ok(Value::Bool(false));
                }
                return Ok(Value::Bool(self.ev(b, s, false)?.truthy()));
            }
            BinOp::Or => {
                let x = self.ev(a, s, false)?;
                if x.truthy() {
                    return Ok(Value::Bool(true));
                }
                return Ok(Value::Bool(self.ev(b, s, false)?.truthy()));
            }
            BinOp::Coalesce => {
                let x = self.ev(a, s, true)?;
                if !x.is_null() {
                    return Ok(x);
                }
                return self.ev(b, s, false);
            }
            _ => {}
        }
        let null_test = matches!(op, BinOp::Eq | BinOp::Ne) && (matches!(a, Expr::Null) || matches!(b, Expr::Null));
        let x = self.ev(a, s, null_test)?;
        let y = self.ev(b, s, null_test)?;
        match op {
            BinOp::Eq => Ok(Value::Bool(equal(&x, &y))),
            BinOp::Ne => Ok(Value::Bool(!equal(&x, &y))),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if x.is_null() || y.is_null() {
                    return Ok(Value::Bool(false));
                }
                let o = compare(&x, &y);
                Ok(Value::Bool(match op {
                    BinOp::Lt => o.is_lt(),
                    BinOp::Le => o.is_le(),
                    BinOp::Gt => o.is_gt(),
                    _ => o.is_ge(),
                }))
            }
            _ => {
                if x.is_null() || y.is_null() {
                    return Ok(Value::Null);
                }
                if let (Some(p), Some(q)) = (x.as_num(), y.as_num()) {
                    return Ok(Value::Num(num_arith(op, p, q)?));
                }
                if op == BinOp::Add {
                    if let (Value::List(p), Value::List(q)) = (&x, &y) {
                        return Ok(Value::list(p.iter().chain(q.iter()).cloned().collect()));
                    }
                    if matches!(x, Value::Str(_) | Value::Num(_)) && matches!(y, Value::Str(_) | Value::Num(_)) {
                        return Ok(Value::str(format!("{}{}", x.display(""), y.display(""))));
                    }
                }
                Err(EvalError::data(format!("cannot work out {} {} {}", quote(&x), op_name(op), quote(&y))))
            }
        }
    }

    fn arg(&self, a: &Args, i: usize, s: &Scope) -> R<Value> {
        if i == 0
            && let Some(v) = &a.first {
                return Ok(v.clone());
            }
        match a.expr(i) {
            Some(e) => self.ev(e, s, false),
            None => Ok(Value::Missing),
        }
    }

    fn named(&self, a: &Args, name: &str, s: &Scope) -> R<Option<Value>> {
        match a.named.iter().find(|(n, _)| *n == name) {
            Some((_, e)) => Ok(Some(self.ev(e, s, false)?)),
            None => Ok(None),
        }
    }

    fn list_arg(&self, a: &Args, s: &Scope) -> R<Vec<Value>> {
        a.need(1)?;
        match self.arg(a, 0, s)? {
            Value::List(l) => Ok((*l).clone()),
            Value::Null | Value::Missing => Ok(Vec::new()),
            other => Err(EvalError::data(format!("{} needs a list, but got {}", a.fname, quote(&other)))),
        }
    }

    /// Applies the lambda at argument `i` to each item, or gives the items
    /// themselves when there is none.
    fn mapped(&self, a: &Args, items: &[Value], i: usize, s: &Scope) -> R<Vec<Value>> {
        let Some(f) = a.expr(i) else { return Ok(items.to_vec()) };
        let n = items.len();
        items.iter().enumerate().map(|(k, it)| self.ev(f, &s.item(None, it.clone(), k, n), false)).collect()
    }

    fn whole(&self, v: &Value, what: &str) -> R<i64> {
        let d = v.as_num().ok_or_else(|| EvalError::expr(format!("{what} should be a whole number, got {}", quote(v))))?;
        i64::try_from(d.trunc()).map_err(|_| EvalError::expr(format!("{what} is too large")))
    }

    fn places(&self, a: &Args, i: usize, s: &Scope) -> R<Option<u32>> {
        let v = self.arg(a, i, s)?;
        if v.is_null() {
            return Ok(None);
        }
        let n = self.whole(&v, "places")?;
        if !(0..=12).contains(&n) {
            return Err(EvalError::expr("places should be from 0 to 12"));
        }
        Ok(Some(n as u32))
    }

    fn num_of(&self, v: &Value, fname: &str) -> R<Option<Decimal>> {
        if v.is_null() {
            return Ok(None);
        }
        match v.as_num() {
            Some(d) => Ok(Some(d)),
            None => Err(EvalError::data(format!("{fname} needs a number, but got {}", quote(v)))),
        }
    }

    fn date_of(&self, v: &Value, fname: &str) -> R<Option<format::DateTime>> {
        if v.is_null() {
            return Ok(None);
        }
        let t = v.display("");
        format::parse_date(&t, &self.settings.timezone)
            .map(Some)
            .ok_or_else(|| EvalError::data(format!("{fname} needs a date such as 2026-12-16, but got {}", quote(v))))
    }

    fn call(&self, name: &str, first: Option<Value>, args: &[Arg], s: &Scope) -> R<Value> {
        let a = Args::new(name, first, args);
        let num = |d: Decimal| Ok(Value::Num(d));
        match name {
            "sum" | "avg" => {
                let items = self.list_arg(&a, s)?;
                let vals = self.mapped(&a, &items, 1, s)?;
                let mut total = Decimal::ZERO;
                let mut n = 0u64;
                for v in &vals {
                    if let Some(d) = self.num_of(v, name)? {
                        total = total.checked_add(d).ok_or_else(|| EvalError::data("a sum is too large"))?;
                        n += 1;
                    }
                }
                if name == "avg" {
                    if n == 0 {
                        return Ok(Value::Null);
                    }
                    return num_arith(BinOp::Div, total, Decimal::from(n)).map(Value::Num);
                }
                num(total)
            }
            "count" => {
                let items = self.list_arg(&a, s)?;
                if a.expr(1).is_none() {
                    return num(Decimal::from(items.len()));
                }
                let vals = self.mapped(&a, &items, 1, s)?;
                num(Decimal::from(vals.iter().filter(|v| v.truthy()).count()))
            }
            "min" | "max" => {
                let first = self.arg(&a, 0, s)?;
                let vals: Vec<Value> = if let Value::List(l) = &first {
                    self.mapped(&a, l, 1, s)?
                } else {
                    (0..a.len()).map(|i| self.arg(&a, i, s)).collect::<R<_>>()?
                };
                let mut best: Option<Value> = None;
                for v in vals.into_iter().filter(|v| !v.is_null()) {
                    let better = match &best {
                        None => true,
                        Some(b) => {
                            let o = compare(&v, b);
                            if name == "min" { o.is_lt() } else { o.is_gt() }
                        }
                    };
                    if better {
                        best = Some(v);
                    }
                }
                Ok(match best {
                    Some(Value::Str(t)) => parse_num(&t).map(Value::Num).unwrap_or(Value::Str(t)),
                    Some(v) => v,
                    None => Value::Null,
                })
            }
            "any" | "all" => {
                let items = self.list_arg(&a, s)?;
                let vals = self.mapped(&a, &items, 1, s)?;
                Ok(Value::Bool(if name == "any" { vals.iter().any(Value::truthy) } else { vals.iter().all(Value::truthy) }))
            }
            "filter" => {
                let items = self.list_arg(&a, s)?;
                a.need(2)?;
                let keep = self.mapped(&a, &items, 1, s)?;
                Ok(Value::list(items.into_iter().zip(keep).filter(|(_, k)| k.truthy()).map(|(i, _)| i).collect()))
            }
            "map" => {
                let items = self.list_arg(&a, s)?;
                a.need(2)?;
                Ok(Value::list(self.mapped(&a, &items, 1, s)?))
            }
            "sort" => {
                let items = self.list_arg(&a, s)?;
                let keys = self.mapped(&a, &items, 1, s)?;
                let desc = match self.named(&a, "desc", s)? {
                    Some(v) => v.truthy(),
                    None => matches!(self.arg(&a, 2, s)?.as_str(), Some("desc")),
                };
                let mut pairs: Vec<(Value, Value)> = keys.into_iter().zip(items).collect();
                pairs.sort_by(|p, q| if desc { compare(&q.0, &p.0) } else { compare(&p.0, &q.0) });
                Ok(Value::list(pairs.into_iter().map(|(_, v)| v).collect()))
            }
            "group" => {
                let items = self.list_arg(&a, s)?;
                a.need(2)?;
                let keys = self.mapped(&a, &items, 1, s)?;
                let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
                for (k, it) in keys.into_iter().zip(items) {
                    let k = if matches!(k, Value::Missing) { Value::Null } else { k };
                    match groups.iter_mut().find(|(g, _)| equal(g, &k) && g.kind() == k.kind()) {
                        Some((_, v)) => v.push(it),
                        None => groups.push((k, vec![it])),
                    }
                }
                Ok(Value::list(
                    groups
                        .into_iter()
                        .map(|(k, v)| {
                            let mut o = BTreeMap::new();
                            o.insert("key".to_owned(), k);
                            o.insert("items".to_owned(), Value::list(v));
                            Value::obj(o)
                        })
                        .collect(),
                ))
            }
            "first" | "last" => {
                let items = self.list_arg(&a, s)?;
                let picked = if a.expr(1).is_some() {
                    let keep = self.mapped(&a, &items, 1, s)?;
                    items.into_iter().zip(keep).filter(|(_, k)| k.truthy()).map(|(i, _)| i).collect()
                } else {
                    items
                };
                let v = if name == "first" { picked.first() } else { picked.last() };
                Ok(v.cloned().unwrap_or(Value::Null))
            }
            "reverse" => {
                let mut items = self.list_arg(&a, s)?;
                items.reverse();
                Ok(Value::list(items))
            }
            "slice" => {
                let items = self.list_arg(&a, s)?;
                let n = items.len() as i64;
                let fix = |i: i64| if i < 0 { (n + i).max(0) } else { i.min(n) };
                let from = fix(match self.arg(&a, 1, s)? {
                    v if v.is_null() => 0,
                    v => self.whole(&v, "from")?,
                });
                let to = fix(match self.arg(&a, 2, s)? {
                    v if v.is_null() => n,
                    v => self.whole(&v, "to")?,
                });
                Ok(Value::list(if from < to { items[from as usize..to as usize].to_vec() } else { Vec::new() }))
            }
            "len" => {
                a.need(1)?;
                Ok(Value::Num(Decimal::from(match self.arg(&a, 0, s)? {
                    Value::List(l) => l.len(),
                    Value::Str(t) => t.chars().count(),
                    Value::Obj(o) => o.len(),
                    Value::Null | Value::Missing => 0,
                    v => v.display("").chars().count(),
                })))
            }
            "contains" => {
                a.need(2)?;
                let hay = self.arg(&a, 0, s)?;
                let needle = self.arg(&a, 1, s)?;
                Ok(Value::Bool(match &hay {
                    Value::List(l) => l.iter().any(|v| equal(v, &needle)),
                    Value::Str(t) => t.contains(&*needle.display("")),
                    Value::Obj(o) => o.contains_key(&*needle.display("")),
                    _ => false,
                }))
            }
            "join" => {
                let items = self.list_arg(&a, s)?;
                let sep = match self.arg(&a, 1, s)? {
                    v if v.is_null() => ", ".to_owned(),
                    v => v.display(""),
                };
                Ok(Value::str(items.iter().filter(|v| !v.is_null()).map(|v| v.display("")).collect::<Vec<_>>().join(&sep)))
            }
            "round" | "floor" | "ceil" => {
                a.need(1)?;
                let Some(d) = self.num_of(&self.arg(&a, 0, s)?, name)? else { return Ok(Value::Null) };
                let p = self.places(&a, 1, s)?.unwrap_or(0);
                num(match name {
                    "round" => self.settings.rounding.round(d, p),
                    "floor" => d.round_dp_with_strategy(p, rust_decimal::RoundingStrategy::ToNegativeInfinity),
                    _ => d.round_dp_with_strategy(p, rust_decimal::RoundingStrategy::ToPositiveInfinity),
                })
            }
            "abs" => {
                a.need(1)?;
                match self.num_of(&self.arg(&a, 0, s)?, name)? {
                    Some(d) => num(d.abs()),
                    None => Ok(Value::Null),
                }
            }
            "number" => {
                a.need(1)?;
                let v = self.arg(&a, 0, s)?;
                if v.is_null() {
                    return Ok(Value::Null);
                }
                match v.as_num() {
                    Some(d) => num(d),
                    None => Err(EvalError::data(format!("{} is not a number", quote(&v)))),
                }
            }
            "text" => {
                a.need(1)?;
                Ok(Value::str(self.arg(&a, 0, s)?.display("")))
            }
            "date" => {
                a.need(1)?;
                match self.date_of(&self.arg(&a, 0, s)?, name)? {
                    Some(d) => Ok(Value::str(format::iso(d))),
                    None => Ok(Value::Null),
                }
            }
            "today" => Ok(Value::str(self.settings.render_date.as_str())),
            "add_days" | "add_months" => {
                a.need(2)?;
                let Some(d) = self.date_of(&self.arg(&a, 0, s)?, name)? else { return Ok(Value::Null) };
                let n = self.arg(&a, 1, s)?;
                if n.is_null() {
                    return Ok(Value::str(format::iso(d)));
                }
                let n = self.whole(&n, "the count")?;
                let r = if name == "add_days" { format::DateTime { days: d.days + n, ..d } } else { format::add_months(d, n) };
                Ok(Value::str(format::iso(r)))
            }
            "days_between" => {
                a.need(2)?;
                let (Some(p), Some(q)) = (self.date_of(&self.arg(&a, 0, s)?, name)?, self.date_of(&self.arg(&a, 1, s)?, name)?) else {
                    return Ok(Value::Null);
                };
                num(Decimal::from(q.days - p.days))
            }
            _ if FILTERS.contains(&name) => {
                a.need(1)?;
                let v = self.arg(&a, 0, s)?;
                let rest: Vec<Arg> = args.iter().filter(|x| x.name.is_some()).cloned().chain(a.pos.iter().skip(1).map(|e| Arg { name: None, value: (*e).clone() })).collect();
                self.filter(name, v, &rest, s)
            }
            _ => Err(EvalError::expr(format!("there is no function called {name}"))),
        }
    }

    fn filter(&self, name: &str, v: Value, args: &[Arg], s: &Scope) -> R<Value> {
        let a = Args::new(name, Some(v.clone()), args);
        let loc = self.settings.locale;
        let rounding = self.settings.rounding;
        match name {
            "currency" => {
                let Some(d) = self.num_of(&v, name)? else { return Ok(Value::Null) };
                let mut code = self.settings.currency.clone();
                let mut places = None;
                for i in 1..a.len() {
                    match self.arg(&a, i, s)? {
                        Value::Str(c) if parse_num(&c).is_none() => code = c.to_string(),
                        p if !p.is_null() => places = Some(self.whole(&p, "places")?.clamp(0, 12) as u32),
                        _ => {}
                    }
                }
                if let Some(p) = self.named(&a, "places", s)? {
                    places = Some(self.whole(&p, "places")?.clamp(0, 12) as u32);
                }
                Ok(Value::str(format::currency(d, &code, places, loc, rounding)))
            }
            "number" => {
                let Some(d) = self.num_of(&v, name)? else { return Ok(Value::Null) };
                let places = match self.named(&a, "places", s)? {
                    Some(p) => Some(self.whole(&p, "places")?.clamp(0, 12) as u32),
                    None => self.places(&a, 1, s)?,
                };
                let grouping = self.named(&a, "grouping", s)?.is_none_or(|g| g.truthy());
                Ok(Value::str(format::number(d, places, grouping, loc, rounding)))
            }
            "percent" => {
                let Some(d) = self.num_of(&v, name)? else { return Ok(Value::Null) };
                let places = self.places(&a, 1, s)?;
                let n = format::number(d, places, true, loc, rounding);
                let sign = if loc.money_after { if loc.group == "." { "\u{00A0}%" } else { "\u{202F}%" } } else { "%" };
                Ok(Value::str(format!("{n}{sign}")))
            }
            "date" => {
                let Some(d) = self.date_of(&v, name)? else { return Ok(Value::Null) };
                let pattern = match self.arg(&a, 1, s)? {
                    p if p.is_null() => "d MMM yyyy".to_owned(),
                    p => p.display(""),
                };
                Ok(Value::str(format::date(d, &pattern, loc)))
            }
            "words" => {
                let Some(d) = self.num_of(&v, name)? else { return Ok(Value::Null) };
                let code = match self.arg(&a, 1, s)? {
                    c if c.is_null() => Some(self.settings.currency.clone()),
                    c => Some(c.display("")),
                };
                let indian = loc.indian || code.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("INR"));
                Ok(Value::str(format::words(d, code.as_deref(), indian, rounding)))
            }
            "default" => {
                if v.is_null() || matches!(&v, Value::Str(t) if t.is_empty()) {
                    return self.arg(&a, 1, s);
                }
                Ok(v)
            }
            "upper" | "lower" | "title" | "trim" => {
                if v.is_null() {
                    return Ok(Value::Null);
                }
                let t = v.display("");
                Ok(Value::str(match name {
                    "upper" => t.to_uppercase(),
                    "lower" => t.to_lowercase(),
                    "trim" => t.trim().to_owned(),
                    _ => title_case(&t),
                }))
            }
            "truncate" => {
                if v.is_null() {
                    return Ok(Value::Null);
                }
                a.need(2)?;
                let n = self.whole(&self.arg(&a, 1, s)?, "length")?.max(0) as usize;
                let end = match self.arg(&a, 2, s)? {
                    e if e.is_null() => "…".to_owned(),
                    e => e.display(""),
                };
                let t = v.display("");
                if t.chars().count() <= n {
                    return Ok(Value::str(t));
                }
                let keep = n.saturating_sub(end.chars().count());
                Ok(Value::str(format!("{}{end}", t.chars().take(keep).collect::<String>().trim_end())))
            }
            "pad" => {
                a.need(2)?;
                let n = self.whole(&self.arg(&a, 1, s)?, "width")?.max(0) as usize;
                let fill = match self.arg(&a, 2, s)? {
                    f if f.is_null() => ' ',
                    f => f.display("").chars().next().unwrap_or(' '),
                };
                let at_end = self.named(&a, "end", s)?.is_some_and(|e| e.truthy());
                let t = v.display(&self.settings.empty_text);
                let more = n.saturating_sub(t.chars().count());
                let pad: String = std::iter::repeat_n(fill, more).collect();
                Ok(Value::str(if at_end { format!("{t}{pad}") } else { format!("{pad}{t}") }))
            }
            "url" => {
                if v.is_null() {
                    return Ok(Value::Null);
                }
                Ok(Value::str(url_encode(&v.display(""))))
            }
            "json" => Ok(Value::str(v.to_json().to_string())),
            _ => self.call(name, Some(v), args, s),
        }
    }
}

/// `$` names the engine provides; vars cannot use them.
pub const RESERVED: &[&str] = &["index", "number", "count", "first", "last", "group", "page", "pages", "acc", "render"];

const FILTERS: &[&str] = &["currency", "percent", "words", "default", "upper", "lower", "title", "trim", "truncate", "pad", "url", "json"];

fn title_case(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut start = true;
    for c in t.chars() {
        if c.is_alphanumeric() || c == '\'' {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

fn url_encode(t: &str) -> String {
    let mut out = String::new();
    for b in t.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::parse;

    fn data(json: &str, vars: &[(&str, &str)], strict: bool) -> Data {
        let root = Value::from_json(&serde_json::from_str(json).unwrap());
        let settings = Settings {
            locale: format::locale("en-IN").unwrap(),
            currency: "INR".into(),
            timezone: "Asia/Kolkata".into(),
            strict,
            render_date: "2026-12-16".into(),
            ..Settings::default()
        };
        Data::new(settings, root, vars.iter().map(|(n, e)| (n.to_string(), parse(e).unwrap())).collect(), Vec::new())
    }

    fn ev(d: &Data, src: &str) -> Value {
        d.eval(&parse(src).unwrap(), &Scope::root()).unwrap()
    }

    fn txt(d: &Data, src: &str) -> String {
        d.text(&Tpl::parse(src).unwrap(), &Scope::root()).unwrap()
    }

    #[test]
    fn arithmetic_is_exact() {
        let d = data(r#"{"a": "0.1", "b": 0.2, "q": 3, "r": "880.00"}"#, &[], false);
        assert_eq!(ev(&d, "a + b").display(""), "0.3");
        assert_eq!(ev(&d, "q * r").display(""), "2640.00");
        assert_eq!(txt(&d, "{{ q * r | currency }}"), "₹2,640.00");
        assert_eq!(txt(&d, "{{ 'x' + q }}"), "x3");
        assert!(ev(&d, "nope + 1").is_null());
        assert!(d.eval(&parse("1 / 0").unwrap(), &Scope::root()).is_err());
    }

    #[test]
    fn lists_and_lambdas() {
        let d = data(
            r#"{"lines": [{"qty": 2, "rate": "10.50", "g": 5}, {"qty": 1, "rate": "4", "g": 18}, {"qty": 3, "rate": "1", "g": 5}]}"#,
            &[("total", "sum(lines, @.qty * @.rate)"), ("groups", "group(lines, @.g)")],
            false,
        );
        assert_eq!(ev(&d, "$total").display(""), "28.00");
        assert_eq!(ev(&d, "count(lines, @.g == 5)").display(""), "2");
        assert_eq!(ev(&d, "len($groups)").display(""), "2");
        assert_eq!(ev(&d, "first($groups).key").display(""), "5");
        assert_eq!(ev(&d, "max(lines, @.rate)").display(""), "10.50");
        assert_eq!(ev(&d, "join(map(sort(lines, @.rate), @.qty), '-')").display(""), "3-1-2");
        assert_eq!(ev(&d, "lines | sum(@.qty)").display(""), "6");
        assert!(ev(&d, "any(lines, @.g > 12)").truthy());
        assert!(!ev(&d, "all(lines, @.g > 12)").truthy());
    }

    #[test]
    fn missing_data_in_strict_mode() {
        let d = data(r#"{"a": {"b": 1}, "n": null}"#, &[], true);
        assert!(d.eval(&parse("a.c").unwrap(), &Scope::root()).is_err());
        assert!(d.eval(&parse("a.c + 1").unwrap(), &Scope::root()).is_err());
        assert_eq!(ev(&d, "a.c ?? 'x'").display(""), "x");
        assert!(ev(&d, "a.c == null").truthy());
        assert!(ev(&d, "zz != null").display("") == "false");
        assert_eq!(ev(&d, "a.c | default('d')").display(""), "d");
        assert!(ev(&d, "n").is_null());
        let lenient = data(r#"{"a": {}}"#, &[], false);
        assert_eq!(txt(&lenient, "[{{ a.b.c }}]"), "[]");
    }

    #[test]
    fn vars_in_any_order_and_cycles() {
        let d = data("{}", &[("b", "$a + 1"), ("a", "2"), ("x", "$y"), ("y", "$x")], false);
        assert_eq!(ev(&d, "$b").display(""), "3");
        let err = d.eval(&parse("$x").unwrap(), &Scope::root()).unwrap_err();
        assert!(err.message.contains("circle"), "{err}");
    }

    #[test]
    fn filters() {
        let d = data(r#"{"d": "2026-12-16", "n": "5", "s": "hello world"}"#, &[], false);
        assert_eq!(txt(&d, "{{ d | date('EEE, d MMM yyyy') }}"), "Wed, 16 Dec 2026");
        assert_eq!(txt(&d, "{{ add_days(d, 30) | date }}"), "15 Jan 2027");
        assert_eq!(txt(&d, "{{ days_between(d, $render.date) }}"), "0");
        assert_eq!(txt(&d, "{{ n | percent(1) }}"), "5.0%");
        assert_eq!(txt(&d, "{{ s | title }} {{ s | upper }}"), "Hello World HELLO WORLD");
        assert_eq!(txt(&d, "{{ s | truncate(8) }}"), "hello w…");
        assert_eq!(txt(&d, "{{ n | pad(3, '0') }}"), "005");
        assert_eq!(txt(&d, "{{ s | url }}"), "hello%20world");
        assert_eq!(txt(&d, "{{ 1234567.5 | number(2, grouping: false) }}"), "1234567.50");
        assert_eq!(txt(&d, "{{ 29188 | words }}"), "Rupees Twenty-Nine Thousand One Hundred Eighty-Eight Only");
        assert_eq!(txt(&d, "{{ currency(12, 'USD') }}"), "US$12.00");
        assert_eq!(txt(&d, "{{ number('12.5') + 1 }}"), "13.5");
    }

    #[test]
    fn derive_adds_fields_in_order() {
        let root = Value::from_json(&serde_json::json!({"lines": [{"q": 2, "r": "3"}, {"q": 1, "r": "5"}], "pct": 10}));
        let derive = vec![Derive {
            key: "lines[]".into(),
            path: parse_derive_key("lines[]").unwrap(),
            fields: vec![("amt".into(), parse("@.q * @.r").unwrap()), ("tax".into(), parse("@.amt * $pct / 100").unwrap())],
        }];
        let d = Data::new(Settings::default(), root, vec![("pct".into(), parse("pct").unwrap()), ("total".into(), parse("sum(lines, @.tax)").unwrap())], derive);
        assert_eq!(ev(&d, "$total").display(""), "1.10");
        assert_eq!(parse_derive_key("stops[].items[]").unwrap().len(), 2);
        assert!(parse_derive_key("a..b").is_none());
    }

    #[test]
    fn loop_scope() {
        let d = data(r#"{"rows": [1, 2, 3]}"#, &[], false);
        let items = d.items(&parse("rows").unwrap(), &Scope::root()).unwrap();
        let s = Scope::root().item(Some("r"), items[1].clone(), 1, 3);
        assert_eq!(d.text(&Tpl::parse("{{ $number }}/{{ $count }} {{ r }} {{ @ }} {{ $last }}").unwrap(), &s).unwrap(), "2/3 2 2 false");
        let p = s.page(PageVals { page: 2, pages: 5, acc: Value::Null });
        assert_eq!(d.text(&Tpl::parse("Page {{ $page }} of {{ $pages }}").unwrap(), &p).unwrap(), "Page 2 of 5");
        assert!(d.eval(&parse("$page").unwrap(), &s).is_err());
    }
}
