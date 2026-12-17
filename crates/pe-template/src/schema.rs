//! Checks input data against the template's `data.schema`: the parts of
//! JSON Schema (2020-12) that input checks need. Each problem names the
//! place in the data, e.g. `lines[3].rate`.

use crate::format;
use crate::model::Diag;
use serde_json::Value as J;

/// Every way `data` breaks `schema`.
pub fn check(schema: &J, data: &J) -> Vec<Diag> {
    let mut out = Vec::new();
    let mut c = Checker { root: schema, out: &mut out, depth: 0 };
    c.check(schema, data, "");
    out
}

struct Checker<'a> {
    root: &'a J,
    out: &'a mut Vec<Diag>,
    depth: usize,
}

fn at(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

fn type_of(v: &J) -> &'static str {
    match v {
        J::Null => "null",
        J::Bool(_) => "boolean",
        J::Number(n) if n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0) => "integer",
        J::Number(_) => "number",
        J::String(_) => "string",
        J::Array(_) => "array",
        J::Object(_) => "object",
    }
}

fn type_ok(want: &str, v: &J) -> bool {
    let t = type_of(v);
    want == t || (want == "number" && t == "integer")
}

fn short(v: &J) -> String {
    let s = v.to_string();
    if s.chars().count() > 40 { format!("{}…", s.chars().take(39).collect::<String>()) } else { s }
}

impl Checker<'_> {
    fn err(&mut self, path: &str, msg: String) {
        let place = if path.is_empty() { "the input".to_owned() } else { path.to_owned() };
        self.out.push(Diag::new("E-DATA", place, msg));
    }

    /// Whether `data` passes `schema`, without reporting.
    fn passes(&mut self, schema: &J, data: &J, path: &str) -> bool {
        let mut tmp = Vec::new();
        let mut c = Checker { root: self.root, out: &mut tmp, depth: self.depth };
        c.check(schema, data, path);
        tmp.is_empty()
    }

    fn check(&mut self, schema: &J, data: &J, path: &str) {
        self.depth += 1;
        if self.depth > 64 {
            self.depth -= 1;
            return;
        }
        let Some(s) = schema.as_object() else {
            if schema == &J::Bool(false) {
                self.err(path, "is not allowed here".into());
            }
            self.depth -= 1;
            return;
        };
        if let Some(r) = s.get("$ref").and_then(J::as_str) {
            let target = r.strip_prefix("#/").map(|p| p.split('/').try_fold(self.root, |n, k| n.get(k)));
            match target.flatten() {
                Some(t) => self.check(t, data, path),
                None => self.err(path, format!("the data schema refers to {r}, which it does not define")),
            }
        }
        if let Some(t) = s.get("type") {
            let ok = match t {
                J::String(w) => type_ok(w, data),
                J::Array(a) => a.iter().filter_map(J::as_str).any(|w| type_ok(w, data)),
                _ => true,
            };
            if !ok {
                let want = match t {
                    J::Array(a) => a.iter().filter_map(J::as_str).collect::<Vec<_>>().join(" or "),
                    other => other.as_str().unwrap_or("?").to_owned(),
                };
                self.err(path, format!("should be {want}, but is {} ({})", type_of(data), short(data)));
                self.depth -= 1;
                return;
            }
        }
        if let Some(e) = s.get("enum").and_then(J::as_array)
            && !e.iter().any(|x| json_eq(x, data)) {
                self.err(path, format!("is {}, but should be one of {}", short(data), e.iter().map(short).collect::<Vec<_>>().join(", ")));
            }
        if let Some(c) = s.get("const")
            && !json_eq(c, data) {
                self.err(path, format!("should be {}", short(c)));
            }
        match data {
            J::Object(o) => {
                if let Some(req) = s.get("required").and_then(J::as_array) {
                    for k in req.iter().filter_map(J::as_str) {
                        if !o.contains_key(k) {
                            self.err(&at(path, k), "is required but not in the input".into());
                        }
                    }
                }
                let props = s.get("properties").and_then(J::as_object);
                for (k, v) in o {
                    let p = at(path, k);
                    if let Some(ps) = props.and_then(|p| p.get(k)) {
                        self.check(ps, v, &p);
                    } else if let Some(ap) = s.get("additionalProperties") {
                        if ap == &J::Bool(false) {
                            self.err(&p, "is not expected in the input".into());
                        } else if ap.is_object() {
                            self.check(ap, v, &p);
                        }
                    }
                }
            }
            J::Array(a) => {
                if let Some(n) = s.get("minItems").and_then(J::as_u64)
                    && (a.len() as u64) < n {
                        self.err(path, format!("has {} items, but needs at least {n}", a.len()));
                    }
                if let Some(n) = s.get("maxItems").and_then(J::as_u64)
                    && (a.len() as u64) > n {
                        self.err(path, format!("has {} items, but may have at most {n}", a.len()));
                    }
                if let Some(items) = s.get("items") {
                    for (i, v) in a.iter().enumerate() {
                        self.check(items, v, &format!("{path}[{i}]"));
                    }
                }
            }
            J::Number(n) => {
                let x = n.as_f64().unwrap_or(0.0);
                let bound = |k: &str| s.get(k).and_then(J::as_f64);
                if let Some(m) = bound("minimum").filter(|m| x < *m) {
                    self.err(path, format!("is {n}, but should be at least {m}"));
                }
                if let Some(m) = bound("maximum").filter(|m| x > *m) {
                    self.err(path, format!("is {n}, but should be at most {m}"));
                }
                if let Some(m) = bound("exclusiveMinimum").filter(|m| x <= *m) {
                    self.err(path, format!("is {n}, but should be more than {m}"));
                }
                if let Some(m) = bound("exclusiveMaximum").filter(|m| x >= *m) {
                    self.err(path, format!("is {n}, but should be less than {m}"));
                }
            }
            J::String(t) => {
                let len = t.chars().count() as u64;
                if let Some(m) = s.get("minLength").and_then(J::as_u64).filter(|m| len < *m) {
                    self.err(path, format!("is shorter than {m} characters"));
                }
                if let Some(m) = s.get("maxLength").and_then(J::as_u64).filter(|m| len > *m) {
                    self.err(path, format!("is longer than {m} characters"));
                }
                if let Some(p) = s.get("pattern").and_then(J::as_str) {
                    match regex::Regex::new(p) {
                        Ok(re) => {
                            if !re.is_match(t) {
                                self.err(path, format!("is {}, which does not match the pattern {p}", short(data)));
                            }
                        }
                        Err(_) => self.err(path, format!("the data schema's pattern {p} is not a valid pattern")),
                    }
                }
                match s.get("format").and_then(J::as_str) {
                    Some("date") if t.len() != 10 || format::parse_date(t, "UTC").is_none() => self.err(path, format!("is {}, but should be a date such as 2026-12-16", short(data))),
                    Some("date-time") if t.len() <= 10 || format::parse_date(t, "UTC").is_none() => {
                        self.err(path, format!("is {}, but should be a date and time such as 2026-12-16T10:30:00+05:30", short(data)))
                    }
                    Some("email") if !(t.contains('@') && !t.starts_with('@') && !t.ends_with('@')) => self.err(path, format!("is {}, which is not an email address", short(data))),
                    _ => {}
                }
            }
            _ => {}
        }
        if let Some(all) = s.get("allOf").and_then(J::as_array) {
            for x in all {
                self.check(x, data, path);
            }
        }
        if let Some(any) = s.get("anyOf").and_then(J::as_array)
            && !any.iter().any(|x| self.passes(x, data, path)) {
                self.err(path, "does not match any of the forms the data schema allows".into());
            }
        if let Some(one) = s.get("oneOf").and_then(J::as_array) {
            let n = one.iter().filter(|x| self.passes(x, data, path)).count();
            if n != 1 {
                self.err(path, if n == 0 { "does not match any of the forms the data schema allows".into() } else { "matches more than one of the forms the data schema allows".into() });
            }
        }
        if let Some(not) = s.get("not")
            && self.passes(not, data, path) {
                self.err(path, "has a form the data schema does not allow".into());
            }
        self.depth -= 1;
    }
}

fn json_eq(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Number(x), J::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_places_in_the_data() {
        let schema = json!({
            "type": "object",
            "required": ["invoice", "lines"],
            "properties": {
                "invoice": {"type": "object", "properties": {"date": {"type": "string", "format": "date"}}},
                "lines": {"type": "array", "minItems": 1, "items": {"$ref": "#/$defs/line"}}
            },
            "$defs": {"line": {"type": "object", "required": ["qty"], "properties": {
                "qty": {"type": "number", "exclusiveMinimum": 0},
                "rate": {"type": "string", "pattern": "^[0-9]+(\\.[0-9]{1,2})?$"},
                "gst": {"enum": [0, 5, 12, 18, 28]}
            }}}
        });
        let ok = json!({"invoice": {"date": "2026-12-16"}, "lines": [{"qty": 1, "rate": "12.50", "gst": 18}]});
        assert!(check(&schema, &ok).is_empty());
        let bad = json!({"invoice": {"date": "16/12/2026"}, "lines": [{"qty": 0, "rate": "12.505", "gst": 7}, {}]});
        let d = check(&schema, &bad);
        let paths: Vec<&str> = d.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["invoice.date", "lines[0].qty", "lines[0].rate", "lines[0].gst", "lines[1].qty"], "{d:#?}");
        assert_eq!(check(&schema, &json!({}))[0].path, "invoice");
    }
}
