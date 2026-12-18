//! Themes: one template, several looks, the same data.
//!
//! A template may name its colours once in `colors` (`"accent": "#0e7490"`)
//! and use them anywhere a colour goes as `"@accent"`. Each entry of
//! `themes` changes some of those colours, merges keys into named `styles`
//! (fonts, sizes, weights), replaces `vars` (so a theme can switch parts of
//! the layout on and off) and may set the page `margin`. `theme` picks the
//! one to use; with none picked, the first theme is used.
//!
//! The theme is applied to the template's JSON before it is read, so the
//! rest of the engine never sees colour names or themes.

use serde_json::{Map, Value as J};

/// Keys whose string values are colours.
const COLOR_KEYS: &[&str] = &["color", "background", "stripe"];

/// A theme's key, label and description, in the template's order.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeInfo {
    pub key: String,
    pub label: String,
    pub description: String,
}

/// The themes a template offers.
pub fn list(json: &J) -> Vec<ThemeInfo> {
    let Some(t) = json.get("themes").and_then(J::as_object) else { return Vec::new() };
    t.iter()
        .map(|(k, v)| ThemeInfo {
            key: k.clone(),
            label: v.get("label").and_then(J::as_str).unwrap_or(k).to_owned(),
            description: v.get("description").and_then(J::as_str).unwrap_or_default().to_owned(),
        })
        .collect()
}

/// The theme a template uses: its `theme`, or else its first theme.
pub fn chosen(json: &J) -> Option<String> {
    json.get("theme").and_then(J::as_str).map(str::to_owned).or_else(|| list(json).into_iter().next().map(|t| t.key))
}

/// The template with `theme` set to `key` (or the default theme, with None).
pub fn with(json: &J, key: Option<&str>) -> J {
    let mut j = json.clone();
    if let (Some(k), Some(m)) = (key, j.as_object_mut()) {
        m.insert("theme".into(), J::String(k.to_owned()));
    }
    j
}

/// The template's JSON with its theme applied and colour names replaced.
/// Errors are (path, message).
pub fn apply(json: &J) -> Result<J, Vec<(String, String)>> {
    let mut errs = Vec::new();
    let Some(top) = json.as_object() else { return Ok(json.clone()) };
    if !top.contains_key("themes") && !top.contains_key("colors") && !top.contains_key("theme") {
        return Ok(json.clone());
    }
    let mut out: Map<String, J> = top.clone();
    out.remove("themes");
    out.remove("theme");
    let mut colors: Map<String, J> = Map::new();
    match top.get("colors") {
        Some(J::Object(c)) => colors = c.clone(),
        Some(_) => errs.push(("colors".into(), "should be an object of colour names, such as { \"accent\": \"#0e7490\" }".into())),
        None => {}
    }
    out.remove("colors");

    let themes = match top.get("themes") {
        Some(J::Object(t)) => t.clone(),
        Some(_) => {
            errs.push(("themes".into(), "should be an object of themes by name".into()));
            Map::new()
        }
        None => Map::new(),
    };
    let pick = match top.get("theme") {
        Some(J::String(s)) => Some(s.clone()),
        Some(J::Null) | None => themes.keys().next().cloned(),
        Some(_) => {
            errs.push(("theme".into(), "should be the name of one of the themes".into()));
            None
        }
    };
    if let Some(name) = &pick {
        match themes.get(name) {
            None => {
                let names: Vec<&str> = themes.keys().map(String::as_str).collect();
                let list = if names.is_empty() { "the template has none".to_owned() } else { names.join(", ") };
                errs.push(("theme".into(), format!("'{name}' is not one of the template's themes ({list})")));
            }
            Some(J::Object(th)) => {
                let p = format!("themes.{name}");
                for k in th.keys() {
                    if !["label", "description", "colors", "styles", "vars", "margin"].contains(&k.as_str()) {
                        errs.push((format!("{p}.{k}"), "is not something a theme can set (label, description, colors, styles, vars, margin)".into()));
                    }
                }
                if let Some(c) = th.get("colors") {
                    match c.as_object() {
                        Some(c) => colors.extend(c.clone()),
                        None => errs.push((format!("{p}.colors"), "should be an object of colour names".into())),
                    }
                }
                if let Some(s) = th.get("styles") {
                    match s.as_object() {
                        Some(s) => {
                            let styles = out.entry("styles").or_insert_with(|| J::Object(Map::new()));
                            if let Some(base) = styles.as_object_mut() {
                                for (name, over) in s {
                                    merge_style(base.entry(name.clone()).or_insert_with(|| J::Object(Map::new())), over);
                                }
                            }
                        }
                        None => errs.push((format!("{p}.styles"), "should be an object of styles by name".into())),
                    }
                }
                if let Some(v) = th.get("vars") {
                    match v.as_object() {
                        Some(v) => {
                            let vars = out.entry("vars").or_insert_with(|| J::Object(Map::new()));
                            if let Some(vars) = vars.as_object_mut() {
                                for (k, x) in v {
                                    vars.insert(k.clone(), x.clone());
                                }
                            }
                        }
                        None => errs.push((format!("{p}.vars"), "should be an object of vars by name".into())),
                    }
                }
                if let Some(m) = th.get("margin")
                    && let Some(page) = out.get_mut("page").and_then(J::as_object_mut)
                {
                    page.insert("margin".into(), m.clone());
                }
            }
            Some(_) => errs.push((format!("themes.{name}"), "should be an object".into())),
        }
    }
    for (k, v) in &colors {
        if !v.as_str().is_some_and(|s| crate::model::parse_color(s).is_some()) {
            errs.push((format!("colors.{k}"), "should be a colour such as #0e7490".into()));
        }
    }
    let mut j = J::Object(out);
    replace(&mut j, "", None, &colors, &mut errs);
    if errs.is_empty() { Ok(j) } else { Err(errs) }
}

fn merge_style(base: &mut J, over: &J) {
    match (base, over) {
        (J::Object(b), J::Object(o)) => {
            for (k, v) in o {
                if v.is_null() {
                    b.remove(k);
                } else {
                    b.insert(k.clone(), v.clone());
                }
            }
        }
        (b, o) => *b = o.clone(),
    }
}

/// Replaces `"@name"` in colour keys, everywhere but the data schema.
fn replace(j: &mut J, path: &str, key: Option<&str>, colors: &Map<String, J>, errs: &mut Vec<(String, String)>) {
    match j {
        J::Object(m) => {
            for (k, v) in m.iter_mut() {
                if path.is_empty() && k == "data" {
                    continue;
                }
                let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                replace(v, &p, Some(k), colors, errs);
            }
        }
        J::Array(a) => {
            for (i, v) in a.iter_mut().enumerate() {
                replace(v, &format!("{path}[{i}]"), key, colors, errs);
            }
        }
        J::String(s) if key.is_some_and(|k| COLOR_KEYS.contains(&k)) => {
            if let Some(name) = s.strip_prefix('@') {
                match colors.get(name).and_then(J::as_str) {
                    Some(c) => *s = c.to_owned(),
                    None => {
                        let mut names: Vec<&str> = colors.keys().map(String::as_str).collect();
                        names.sort();
                        errs.push((path.to_owned(), format!("'@{name}' is not one of the template's colours ({})", if names.is_empty() { "it has none".to_owned() } else { names.join(", ") })));
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t() -> J {
        json!({
            "format": "pagefern-template/1",
            "colors": { "accent": "#0e7490", "ink": "#1f2328" },
            "styles": { "title": { "size": 18, "color": "@accent", "weight": "bold" } },
            "vars": { "band": "true" },
            "themes": {
                "teal": { "label": "Teal" },
                "ink": { "label": "Ink", "colors": { "accent": "#111111" }, "styles": { "title": { "font": "Serif", "weight": null } }, "vars": { "band": "false" }, "margin": 40 }
            },
            "page": { "size": "A4", "margin": 28 },
            "data": { "schema": { "properties": { "color": { "type": "string", "default": "@accent" } } } },
            "body": [ { "type": "text", "text": "Hi", "background": "@accent", "border": { "color": "@ink" } } ]
        })
    }

    #[test]
    fn first_theme_by_default() {
        let j = apply(&t()).unwrap();
        assert_eq!(j["styles"]["title"]["color"], "#0e7490");
        assert_eq!(j["body"][0]["background"], "#0e7490");
        assert_eq!(j["body"][0]["border"]["color"], "#1f2328");
        assert!(j.get("themes").is_none() && j.get("colors").is_none());
        // The data schema is the input's, not the template's.
        assert_eq!(j["data"]["schema"]["properties"]["color"]["default"], "@accent");
    }

    #[test]
    fn a_theme_changes_colours_styles_vars_and_margin() {
        let j = apply(&with(&t(), Some("ink"))).unwrap();
        assert_eq!(j["styles"]["title"], json!({ "size": 18, "color": "#111111", "font": "Serif" }));
        assert_eq!(j["vars"]["band"], "false");
        assert_eq!(j["page"]["margin"], 40);
        assert_eq!(list(&t()).iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["Teal", "Ink"]);
    }

    #[test]
    fn unknown_names_are_errors() {
        let e = apply(&with(&t(), Some("pink"))).unwrap_err();
        assert!(e[0].1.contains("teal, ink"), "{e:?}");
        let mut bad = t();
        bad["body"][0]["background"] = json!("@paper");
        let e = apply(&bad).unwrap_err();
        assert_eq!(e[0].0, "body[0].background");
        assert!(e[0].1.contains("accent, ink"), "{e:?}");
    }

    #[test]
    fn plain_templates_are_untouched() {
        let j = json!({ "format": "pagefern-template/1", "body": [{ "type": "text", "text": "@me", "background": "#ffffff" }] });
        assert_eq!(apply(&j).unwrap(), j);
    }
}
