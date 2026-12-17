//! Values the expression language works on: the input JSON, with every
//! number held as an exact decimal.

use rust_decimal::Decimal;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::str::FromStr;

/// A value from the input data or worked out by an expression.
#[derive(Debug, Clone, Default)]
pub enum Value {
    /// A path that does not exist in the data. Behaves as null, except
    /// that with `options.missing: error` using it is an error.
    Missing,
    #[default]
    Null,
    Bool(bool),
    Num(Decimal),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Obj(Rc<BTreeMap<String, Value>>),
}

impl Value {
    pub fn str(s: impl Into<Rc<str>>) -> Value {
        Value::Str(s.into())
    }

    pub fn list(v: Vec<Value>) -> Value {
        Value::List(Rc::new(v))
    }

    pub fn obj(v: BTreeMap<String, Value>) -> Value {
        Value::Obj(Rc::new(v))
    }

    /// The value of a JSON document. Numbers keep the digits they were
    /// written with as far as JSON allows (12.50 stays 12.50 only when sent
    /// as the string "12.50"; send money as strings).
    pub fn from_json(j: &serde_json::Value) -> Value {
        match j {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(*b),
            serde_json::Value::Number(n) => {
                let s = n.to_string();
                Decimal::from_str(&s)
                    .or_else(|_| Decimal::from_scientific(&s))
                    .map(Value::Num)
                    .unwrap_or_else(|_| Value::str(s))
            }
            serde_json::Value::String(s) => Value::str(s.as_str()),
            serde_json::Value::Array(a) => Value::list(a.iter().map(Value::from_json).collect()),
            serde_json::Value::Object(o) => Value::obj(o.iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect()),
        }
    }

    /// Back to JSON (numbers as JSON numbers where they fit).
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Value::Missing | Value::Null => serde_json::Value::Null,
            Value::Bool(b) => serde_json::Value::Bool(*b),
            Value::Num(d) => serde_json::from_str::<serde_json::Number>(&d.normalize().to_string())
                .map(serde_json::Value::Number)
                .unwrap_or_else(|_| serde_json::Value::String(d.to_string())),
            Value::Str(s) => serde_json::Value::String(s.to_string()),
            Value::List(l) => serde_json::Value::Array(l.iter().map(Value::to_json).collect()),
            Value::Obj(o) => serde_json::Value::Object(o.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null | Value::Missing)
    }

    /// Whether a condition holds: null, false, 0, "" and [] are false.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Missing | Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(d) => !d.is_zero(),
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Obj(_) => true,
        }
    }

    /// The number this value stands for: a number, or a string written as
    /// one ("880.00", " 12 ", "1e3").
    pub fn as_num(&self) -> Option<Decimal> {
        match self {
            Value::Num(d) => Some(*d),
            Value::Str(s) => parse_num(s),
            Value::Bool(_) | Value::Missing | Value::Null | Value::List(_) | Value::Obj(_) => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// A short name of the kind of value, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Missing => "missing",
            Value::Null => "null",
            Value::Bool(_) => "true/false",
            Value::Num(_) => "number",
            Value::Str(_) => "text",
            Value::List(_) => "list",
            Value::Obj(_) => "object",
        }
    }

    /// A member of an object (`Missing` when it has none).
    pub fn get(&self, key: &str) -> Value {
        match self {
            Value::Obj(o) => o.get(key).cloned().unwrap_or(Value::Missing),
            Value::List(l) if key == "length" => Value::Num(Decimal::from(l.len())),
            _ => Value::Missing,
        }
    }

    /// An element of a list; negative counts from the end.
    pub fn at(&self, i: i64) -> Value {
        match self {
            Value::List(l) => {
                let n = l.len() as i64;
                let i = if i < 0 { n + i } else { i };
                if (0..n).contains(&i) { l[i as usize].clone() } else { Value::Missing }
            }
            Value::Str(s) => {
                let chars: Vec<char> = s.chars().collect();
                let n = chars.len() as i64;
                let i = if i < 0 { n + i } else { i };
                if (0..n).contains(&i) { Value::str(chars[i as usize].to_string()) } else { Value::Missing }
            }
            _ => Value::Missing,
        }
    }

    /// Plain text for the value, as `{{ }}` prints it without a filter.
    pub fn display(&self, empty: &str) -> String {
        match self {
            Value::Missing | Value::Null => empty.to_owned(),
            Value::Bool(b) => b.to_string(),
            Value::Num(d) => d.to_string(),
            Value::Str(s) => s.to_string(),
            Value::List(l) => l.iter().map(|v| v.display(empty)).collect::<Vec<_>>().join(", "),
            Value::Obj(_) => self.to_json().to_string(),
        }
    }
}

/// A number written as text, or None.
pub fn parse_num(s: &str) -> Option<Decimal> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let t = t.strip_prefix('+').unwrap_or(t);
    Decimal::from_str(t).ok().or_else(|| if t.contains(['e', 'E']) { Decimal::from_scientific(t).ok() } else { None })
}

/// Equality as `==` sees it: numbers by value (also numbers written as
/// text), null equals null and missing, lists and objects member by member.
pub fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (x, y) if x.is_null() || y.is_null() => x.is_null() && y.is_null(),
        (Value::Num(x), Value::Num(y)) => x == y,
        (Value::Num(x), Value::Str(s)) | (Value::Str(s), Value::Num(x)) => parse_num(s) == Some(*x),
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::List(x), Value::List(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| equal(p, q)),
        (Value::Obj(x), Value::Obj(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|((k1, v1), (k2, v2))| k1 == k2 && equal(v1, v2)),
        _ => false,
    }
}

/// Order for sorting and `<`: nulls first, then numbers (also numbers
/// written as text) by value, then text, then everything else.
pub fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Missing | Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Num(_) => 2,
            Value::Str(s) if parse_num(s).is_some() => 2,
            Value::Str(_) => 3,
            Value::List(_) => 4,
            Value::Obj(_) => 5,
        }
    }
    let (ra, rb) = (rank(a), rank(b));
    if ra != rb {
        return ra.cmp(&rb);
    }
    match (a, b) {
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ if ra == 2 => a.as_num().cmp(&b.as_num()),
        (Value::Str(x), Value::Str(y)) => x.to_lowercase().cmp(&y.to_lowercase()).then_with(|| x.cmp(y)),
        (Value::List(x), Value::List(y)) => {
            for (p, q) in x.iter().zip(y.iter()) {
                let o = compare(p, q);
                if o != Ordering::Equal {
                    return o;
                }
            }
            x.len().cmp(&y.len())
        }
        _ => Ordering::Equal,
    }
}
