//! The expression language ("Fern"): parsing.
//!
//! ```text
//! customer.name   items[0]   items[-1]   o["first name"]   @   @.qty
//! $grand_total    $acc.amount.page   $page   $render.date
//! + - * / %   == != < <= > >=   && || !   and or not
//! a ?? b      c ? x : y      f(x, y)     x | filter(arg, name: value)
//! ```
//! `|` binds last: `a * b | currency` formats the product.

use rust_decimal::Decimal;
use std::fmt;
use std::str::FromStr;

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Null,
    Bool(bool),
    Num(Decimal),
    Str(String),
    /// A bare name: a loop item named with `as`, else a key at the root of
    /// the input.
    Name(String),
    /// `@`, the current item.
    Item,
    /// `$name`: a var, or a value the engine provides ($page, $index...).
    Var(String),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Arg>),
    /// `value | name(args)`.
    Filter(Box<Expr>, String, Vec<Arg>),
    /// `[a, b]`
    List(Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Coalesce,
}

/// A syntax error, with the byte offset where it was found.
#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxError {
    pub at: usize,
    pub message: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at character {})", self.message, self.at + 1)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(Decimal),
    Str(String),
    Ident(String),
    Var(String),
    At,
    Op(&'static str),
    End,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

const OPS: [&str; 26] = [
    "??", "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "<", ">", "!", "?", ":", "(", ")", "[", "]", ".", ",", "|", "{", "}",
];

impl Lexer<'_> {
    fn err(&self, at: usize, m: impl Into<String>) -> SyntaxError {
        SyntaxError { at, message: m.into() }
    }

    fn next(&mut self) -> Result<(usize, Tok), SyntaxError> {
        let b = self.src.as_bytes();
        while self.pos < b.len() && (b[self.pos] as char).is_whitespace() {
            self.pos += 1;
        }
        let start = self.pos;
        if self.pos >= b.len() {
            return Ok((start, Tok::End));
        }
        let c = self.src[self.pos..].chars().next().unwrap_or('\0');
        if c.is_ascii_digit() {
            let mut end = self.pos;
            while end < b.len() && (b[end].is_ascii_digit() || b[end] == b'.' && end + 1 < b.len() && b[end + 1].is_ascii_digit()) {
                end += 1;
            }
            let text = &self.src[self.pos..end];
            self.pos = end;
            return Decimal::from_str(text).map(|d| (start, Tok::Num(d))).map_err(|_| self.err(start, format!("{text} is not a number")));
        }
        if c == '\'' || c == '"' {
            let mut out = String::new();
            let mut chars = self.src[self.pos + 1..].char_indices();
            loop {
                let Some((i, ch)) = chars.next() else {
                    return Err(self.err(start, "text in quotes is not closed"));
                };
                if ch == c {
                    self.pos += 1 + i + 1;
                    return Ok((start, Tok::Str(out)));
                }
                if ch == '\\' {
                    let Some((_, e)) = chars.next() else {
                        return Err(self.err(start, "text in quotes is not closed"));
                    };
                    out.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    out.push(ch);
                }
            }
        }
        if c == '$' || c == '_' || c.is_alphabetic() {
            let skip = usize::from(c == '$');
            let from = self.pos + skip;
            let end = self.src[from..].char_indices().find(|(_, ch)| !(*ch == '_' || ch.is_alphanumeric())).map_or(self.src.len(), |(i, _)| from + i);
            if end == self.pos + skip && skip == 1 {
                return Err(self.err(start, "a name must follow $"));
            }
            let name = self.src[self.pos + skip..end].to_owned();
            self.pos = end;
            return Ok((start, if skip == 1 { Tok::Var(name) } else { Tok::Ident(name) }));
        }
        if c == '@' {
            self.pos += 1;
            return Ok((start, Tok::At));
        }
        for op in OPS {
            if self.src[self.pos..].starts_with(op) {
                self.pos += op.len();
                return Ok((start, Tok::Op(op)));
            }
        }
        Err(self.err(start, format!("unexpected {c:?}")))
    }
}

struct Parser<'a> {
    lex: Lexer<'a>,
    tok: Tok,
    at: usize,
}

impl Parser<'_> {
    fn bump(&mut self) -> Result<Tok, SyntaxError> {
        let (at, t) = self.lex.next()?;
        self.at = at;
        Ok(std::mem::replace(&mut self.tok, t))
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(&self.tok, Tok::Op(o) if *o == op)
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(&self.tok, Tok::Ident(i) if i == w)
    }

    fn expect(&mut self, op: &str) -> Result<(), SyntaxError> {
        if self.is_op(op) {
            self.bump()?;
            Ok(())
        } else {
            Err(SyntaxError { at: self.at, message: format!("expected {op} here") })
        }
    }

    // filter: ternary ('|' name args?)*
    fn filter(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.ternary()?;
        while self.is_op("|") {
            self.bump()?;
            let Tok::Ident(name) = self.bump()? else {
                return Err(SyntaxError { at: self.at, message: "a filter name must follow |".into() });
            };
            let args = if self.is_op("(") { self.args()? } else { Vec::new() };
            e = Expr::Filter(Box::new(e), name, args);
        }
        Ok(e)
    }

    fn ternary(&mut self) -> Result<Expr, SyntaxError> {
        let c = self.coalesce()?;
        if self.is_op("?") {
            self.bump()?;
            let a = self.filter()?;
            self.expect(":")?;
            let b = self.filter()?;
            return Ok(Expr::Cond(Box::new(c), Box::new(a), Box::new(b)));
        }
        Ok(c)
    }

    fn coalesce(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.or()?;
        while self.is_op("??") {
            self.bump()?;
            let r = self.or()?;
            e = Expr::Binary(BinOp::Coalesce, Box::new(e), Box::new(r));
        }
        Ok(e)
    }

    fn or(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.and()?;
        while self.is_op("||") || self.is_word("or") {
            self.bump()?;
            let r = self.and()?;
            e = Expr::Binary(BinOp::Or, Box::new(e), Box::new(r));
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.equality()?;
        while self.is_op("&&") || self.is_word("and") {
            self.bump()?;
            let r = self.equality()?;
            e = Expr::Binary(BinOp::And, Box::new(e), Box::new(r));
        }
        Ok(e)
    }

    fn equality(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.relation()?;
        loop {
            let op = if self.is_op("==") {
                BinOp::Eq
            } else if self.is_op("!=") {
                BinOp::Ne
            } else {
                return Ok(e);
            };
            self.bump()?;
            let r = self.relation()?;
            e = Expr::Binary(op, Box::new(e), Box::new(r));
        }
    }

    fn relation(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.additive()?;
        loop {
            let op = match &self.tok {
                Tok::Op("<") => BinOp::Lt,
                Tok::Op("<=") => BinOp::Le,
                Tok::Op(">") => BinOp::Gt,
                Tok::Op(">=") => BinOp::Ge,
                _ => return Ok(e),
            };
            self.bump()?;
            let r = self.additive()?;
            e = Expr::Binary(op, Box::new(e), Box::new(r));
        }
    }

    fn additive(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.multiplicative()?;
        loop {
            let op = match &self.tok {
                Tok::Op("+") => BinOp::Add,
                Tok::Op("-") => BinOp::Sub,
                _ => return Ok(e),
            };
            self.bump()?;
            let r = self.multiplicative()?;
            e = Expr::Binary(op, Box::new(e), Box::new(r));
        }
    }

    fn multiplicative(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.unary()?;
        loop {
            let op = match &self.tok {
                Tok::Op("*") => BinOp::Mul,
                Tok::Op("/") => BinOp::Div,
                Tok::Op("%") => BinOp::Rem,
                _ => return Ok(e),
            };
            self.bump()?;
            let r = self.unary()?;
            e = Expr::Binary(op, Box::new(e), Box::new(r));
        }
    }

    fn unary(&mut self) -> Result<Expr, SyntaxError> {
        if self.is_op("-") {
            self.bump()?;
            let e = self.unary()?;
            return Ok(match e {
                Expr::Num(d) => Expr::Num(-d),
                e => Expr::Unary(UnOp::Neg, Box::new(e)),
            });
        }
        if self.is_op("!") || self.is_word("not") {
            self.bump()?;
            let e = self.unary()?;
            return Ok(Expr::Unary(UnOp::Not, Box::new(e)));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, SyntaxError> {
        let mut e = self.primary()?;
        loop {
            if self.is_op(".") {
                self.bump()?;
                let at = self.at;
                match self.bump()? {
                    Tok::Ident(n) | Tok::Var(n) => e = Expr::Member(Box::new(e), n),
                    Tok::Num(d) => e = Expr::Index(Box::new(e), Box::new(Expr::Num(d))),
                    _ => return Err(SyntaxError { at, message: "a name must follow .".into() }),
                }
            } else if self.is_op("[") {
                self.bump()?;
                let i = self.filter()?;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(i));
            } else {
                return Ok(e);
            }
        }
    }

    fn args(&mut self) -> Result<Vec<Arg>, SyntaxError> {
        self.expect("(")?;
        let mut out = Vec::new();
        while !self.is_op(")") {
            // name: value
            let mut name = None;
            if let Tok::Ident(n) = &self.tok {
                let save = (self.lex.pos, self.tok.clone(), self.at);
                let n = n.clone();
                self.bump()?;
                if self.is_op(":") {
                    self.bump()?;
                    name = Some(n);
                } else {
                    (self.lex.pos, self.tok, self.at) = save;
                }
            }
            let value = self.filter()?;
            out.push(Arg { name, value });
            if self.is_op(",") {
                self.bump()?;
            } else {
                break;
            }
        }
        self.expect(")")?;
        Ok(out)
    }

    fn primary(&mut self) -> Result<Expr, SyntaxError> {
        let at = self.at;
        match self.bump()? {
            Tok::Num(d) => Ok(Expr::Num(d)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::At => Ok(Expr::Item),
            Tok::Var(v) => Ok(Expr::Var(v)),
            Tok::Ident(n) => match n.as_str() {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" => Ok(Expr::Null),
                _ if self.is_op("(") => {
                    let args = self.args()?;
                    Ok(Expr::Call(n, args))
                }
                _ => Ok(Expr::Name(n)),
            },
            Tok::Op("(") => {
                let e = self.filter()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op("[") => {
                let mut items = Vec::new();
                while !self.is_op("]") {
                    items.push(self.filter()?);
                    if self.is_op(",") {
                        self.bump()?;
                    } else {
                        break;
                    }
                }
                self.expect("]")?;
                Ok(Expr::List(items))
            }
            Tok::End => Err(SyntaxError { at, message: "the expression ends too soon".into() }),
            Tok::Op(o) => Err(SyntaxError { at, message: format!("unexpected {o}") }),
        }
    }
}

/// Parses a bare expression.
pub fn parse(src: &str) -> Result<Expr, SyntaxError> {
    let mut p = Parser { lex: Lexer { src, pos: 0 }, tok: Tok::End, at: 0 };
    p.bump()?;
    let e = p.filter()?;
    if p.tok != Tok::End {
        return Err(SyntaxError { at: p.at, message: "unexpected text after the expression".into() });
    }
    Ok(e)
}

/// A piece of a text template.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Lit(String),
    Expr(Expr),
}

/// A text template: literal text with `{{ expression }}` parts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tpl {
    pub parts: Vec<Part>,
    pub source: String,
}

impl Tpl {
    pub fn parse(src: &str) -> Result<Tpl, SyntaxError> {
        let mut parts = Vec::new();
        let mut rest = src;
        let mut offset = 0;
        while let Some(i) = rest.find("{{") {
            if i > 0 {
                parts.push(Part::Lit(rest[..i].to_owned()));
            }
            let after = &rest[i + 2..];
            let Some(j) = after.find("}}") else {
                return Err(SyntaxError { at: offset + i, message: "{{ is not closed with }}".into() });
            };
            let e = parse(&after[..j]).map_err(|e| SyntaxError { at: offset + i + 2 + e.at, message: e.message })?;
            parts.push(Part::Expr(e));
            offset += i + 2 + j + 2;
            rest = &after[j + 2..];
        }
        if !rest.is_empty() {
            parts.push(Part::Lit(rest.to_owned()));
        }
        Ok(Tpl { parts, source: src.to_owned() })
    }

    /// A template of literal text only.
    pub fn lit(s: &str) -> Tpl {
        Tpl { parts: if s.is_empty() { vec![] } else { vec![Part::Lit(s.to_owned())] }, source: s.to_owned() }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Whether any part reads one of these `$` names (e.g. `page`).
    pub fn uses_var(&self, names: &[&str]) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Expr(e) if uses_var(e, names)))
    }
}

/// Whether `e` reads `$name` for any of `names`.
pub fn uses_var(e: &Expr, names: &[&str]) -> bool {
    let mut found = false;
    walk(e, &mut |x| {
        if let Expr::Var(v) = x {
            found |= names.contains(&v.as_str());
        }
    });
    found
}

/// Calls `f` on `e` and every expression inside it.
pub fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match e {
        Expr::Member(a, _) | Expr::Unary(_, a) => walk(a, f),
        Expr::Index(a, b) | Expr::Binary(_, a, b) => {
            walk(a, f);
            walk(b, f);
        }
        Expr::Cond(a, b, c) => {
            walk(a, f);
            walk(b, f);
            walk(c, f);
        }
        Expr::Call(_, args) => args.iter().for_each(|a| walk(&a.value, f)),
        Expr::Filter(a, _, args) => {
            walk(a, f);
            args.iter().for_each(|x| walk(&x.value, f));
        }
        Expr::List(items) => items.iter().for_each(|x| walk(x, f)),
        Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::Str(_) | Expr::Name(_) | Expr::Item | Expr::Var(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_bind_last() {
        let e = parse("l.qty * l.rate | currency").unwrap();
        assert!(matches!(e, Expr::Filter(ref inner, ref n, _) if n == "currency" && matches!(**inner, Expr::Binary(BinOp::Mul, _, _))));
    }

    #[test]
    fn named_args_and_members_after_calls() {
        parse("$balance | number(2, grouping: false)").unwrap();
        let e = parse("first(g.items).gst_pct").unwrap();
        assert!(matches!(e, Expr::Member(_, ref n) if n == "gst_pct"));
        parse("(l.discount_pct ?? 0) > 0 ? (l.discount_pct | percent(1)) : ''").unwrap();
        parse("!$intra_state").unwrap();
        parse("payment.upi_id != null && $balance > 0").unwrap();
        parse("items[-1]").unwrap();
        parse("o[\"first name\"]").unwrap();
        parse("stop.address | join('\\n')").unwrap();
    }

    #[test]
    fn templates_split_into_parts() {
        let t = Tpl::parse("Page {{ $page }} of {{ $pages }}").unwrap();
        assert_eq!(t.parts.len(), 4);
        assert!(t.uses_var(&["pages"]));
        assert!(Tpl::parse("{{ a").is_err());
        assert!(parse("a +").is_err());
    }
}
