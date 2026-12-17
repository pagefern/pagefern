//! The input a template needs: its declared JSON Schema, or one worked
//! out from its sample inputs; and an input.json skeleton from a schema.

use serde_json::{Map, Value as J, json};

/// The declared schema, or one inferred from `samples` (the bundle's
/// sample inputs). The bool says whether it was inferred.
pub fn input_schema(declared: Option<&J>, samples: &[J]) -> (J, bool) {
    if let Some(s) = declared {
        return (s.clone(), false);
    }
    let mut s = samples.iter().map(infer).reduce(merge).unwrap_or_else(|| json!({ "type": "object" }));
    if let J::Object(m) = &mut s {
        m.insert("$schema".into(), json!("https://json-schema.org/draft/2020-12/schema"));
        m.insert("description".into(), json!("Worked out from the template's sample inputs; declare data.schema in the template to fix it."));
    }
    (s, true)
}

fn infer(v: &J) -> J {
    match v {
        J::Null => json!({}),
        J::Bool(_) => json!({ "type": "boolean" }),
        J::Number(n) => {
            if n.is_i64() || n.is_u64() {
                json!({ "type": "integer" })
            } else {
                json!({ "type": "number" })
            }
        }
        J::String(s) => {
            if crate::engine::parse_date(s).is_some() {
                json!({ "type": "string", "format": "date" })
            } else {
                json!({ "type": "string" })
            }
        }
        J::Array(a) => match a.iter().map(infer).reduce(merge) {
            Some(items) => json!({ "type": "array", "items": items }),
            None => json!({ "type": "array" }),
        },
        J::Object(m) => {
            let props: Map<String, J> = m.iter().map(|(k, v)| (k.clone(), infer(v))).collect();
            let req: Vec<J> = m.iter().filter(|(_, v)| !v.is_null()).map(|(k, _)| J::String(k.clone())).collect();
            json!({ "type": "object", "properties": props, "required": req })
        }
    }
}

/// One schema that both inputs fit.
fn merge(a: J, b: J) -> J {
    let ty = |s: &J| s.get("type").and_then(|t| t.as_str()).map(str::to_owned);
    match (ty(&a), ty(&b)) {
        (None, _) => b,
        (_, None) => a,
        (Some(x), Some(y)) if x == "object" && y == "object" => {
            let pa = a.get("properties").and_then(|p| p.as_object()).cloned().unwrap_or_default();
            let pb = b.get("properties").and_then(|p| p.as_object()).cloned().unwrap_or_default();
            let mut props = pa.clone();
            for (k, v) in pb {
                let m = match props.remove(&k) {
                    Some(old) => merge(old, v),
                    None => v,
                };
                props.insert(k, m);
            }
            let ra: Vec<J> = a.get("required").and_then(|r| r.as_array()).cloned().unwrap_or_default();
            let rb: Vec<J> = b.get("required").and_then(|r| r.as_array()).cloned().unwrap_or_default();
            let req: Vec<J> = ra.into_iter().filter(|k| rb.contains(k)).collect();
            json!({ "type": "object", "properties": props, "required": req })
        }
        (Some(x), Some(y)) if x == "array" && y == "array" => match (a.get("items").cloned(), b.get("items").cloned()) {
            (Some(i), Some(j)) => json!({ "type": "array", "items": merge(i, j) }),
            (Some(i), None) | (None, Some(i)) => json!({ "type": "array", "items": i }),
            (None, None) => json!({ "type": "array" }),
        },
        (Some(x), Some(y)) if x == y => a,
        (Some(x), Some(y)) if (x == "integer" && y == "number") || (x == "number" && y == "integer") => json!({ "type": "number" }),
        (Some(x), Some(y)) => json!({ "type": [x, y] }),
    }
}

/// An input.json skeleton for a schema: every property with an empty or
/// example value, each list with one item.
pub fn skeleton(s: &J) -> J {
    skel(s, 0)
}

fn skel(s: &J, depth: usize) -> J {
    if depth > 32 {
        return J::Null;
    }
    for k in ["default", "const"] {
        if let Some(v) = s.get(k) {
            return v.clone();
        }
    }
    if let Some(v) = s.get("examples").and_then(|e| e.as_array()).and_then(|a| a.first()) {
        return v.clone();
    }
    if let Some(v) = s.get("enum").and_then(|e| e.as_array()).and_then(|a| a.first()) {
        return v.clone();
    }
    for k in ["oneOf", "anyOf", "allOf"] {
        if let Some(first) = s.get(k).and_then(|e| e.as_array()).and_then(|a| a.first()) {
            return skel(first, depth + 1);
        }
    }
    let ty = match s.get("type") {
        Some(J::String(t)) => t.as_str(),
        Some(J::Array(a)) => a.iter().filter_map(|t| t.as_str()).find(|t| *t != "null").unwrap_or("null"),
        _ if s.get("properties").is_some() => "object",
        _ if s.get("items").is_some() => "array",
        _ => "null",
    };
    match ty {
        "object" => {
            let mut m = Map::new();
            if let Some(p) = s.get("properties").and_then(|p| p.as_object()) {
                for (k, v) in p {
                    m.insert(k.clone(), skel(v, depth + 1));
                }
            }
            J::Object(m)
        }
        "array" => match s.get("items") {
            Some(i) => J::Array(vec![skel(i, depth + 1)]),
            None => J::Array(vec![]),
        },
        "string" => match s.get("format").and_then(|f| f.as_str()) {
            Some("date") => json!("2026-01-31"),
            Some("date-time") => json!("2026-01-31T09:00:00Z"),
            Some("email") => json!("name@example.com"),
            Some("uri") => json!("https://example.com/"),
            _ => json!(""),
        },
        "integer" | "number" => json!(0),
        "boolean" => json!(false),
        _ => J::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_and_skeletons() {
        let a = json!({ "n": "INV-1", "date": "2026-01-02", "lines": [{ "qty": 1, "rate": 2.5 }], "note": null });
        let b = json!({ "n": "INV-2", "date": "2026-01-03", "lines": [{ "qty": 2, "rate": 3, "hsn": "1234" }] });
        let (s, inferred) = input_schema(None, &[a, b]);
        assert!(inferred);
        assert_eq!(s["properties"]["date"]["format"], "date");
        assert_eq!(s["properties"]["lines"]["items"]["properties"]["rate"]["type"], "number");
        assert_eq!(s["required"], json!(["n", "date", "lines"]));
        let k = skeleton(&s);
        assert_eq!(k["lines"][0]["hsn"], "");
        assert_eq!(k["date"], "2026-01-31");
        assert_eq!(k["lines"][0]["qty"], 0);
    }
}
