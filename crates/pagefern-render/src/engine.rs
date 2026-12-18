//! One loaded template, ready to render: the steps every command and the
//! server share.

use crate::bundle::Bundle;
use crate::fonts::{self, SystemFonts};
use crate::loader::{Cache, Loader, Policy};
use pe_layout::Doc;
use pe_template::{Data, Diag, RenderEnv, Scope, Template, Value, bind, compute_vars, model};
use pe_text::FontBook;

/// The largest input accepted.
pub const MAX_INPUT: usize = 20 << 20;

/// How renders run, beyond what the template says.
#[derive(Clone, Debug)]
pub struct Env {
    /// The render date, YYYY-MM-DD: `$render.date` and the PDF's date.
    pub date: String,
    pub max_steps: u64,
    pub max_pages: usize,
    /// Treat warnings as errors.
    pub strict: bool,
    /// Mark where each block lands (for the designer); the PDF is the same.
    pub trace: bool,
    /// Write PDF/A (or not) whatever the template asks.
    pub standard: Option<pe_template::model::PdfStandard>,
    /// Sign every PDF with this certificate.
    pub signer: Option<std::sync::Arc<crate::sign::Signer>>,
    /// Use this theme of the template rather than its own choice.
    pub theme: Option<String>,
}

impl Default for Env {
    fn default() -> Env {
        Env { date: today(), max_steps: 50_000_000, max_pages: 1000, strict: false, trace: false, standard: None, signer: None, theme: None }
    }
}

pub struct Engine {
    pub bundle: Bundle,
    pub template: Template,
    pub book: FontBook,
    /// Warnings about the template itself (unknown fonts and the like).
    pub notes: Vec<Diag>,
}

pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub warnings: Vec<Diag>,
}

pub fn is_error(d: &Diag) -> bool {
    d.code.starts_with('E')
}

impl Engine {
    pub fn new(mut bundle: Bundle, system: Option<&SystemFonts>, env: &Env) -> Result<Engine, Vec<Diag>> {
        if let Some(th) = &env.theme {
            bundle.template = pe_template::theme::with(&bundle.template, Some(th));
        }
        let (t, diags) = model::parse(&bundle.template);
        let Some(mut template) = t else {
            return Err(diags);
        };
        if diags.iter().any(is_error) {
            return Err(diags);
        }
        template.options.max_pages = template.options.max_pages.min(env.max_pages);
        if let Some(s) = env.standard {
            template.options.pdf.standard = s;
        }
        let (book, mut notes) = fonts::book(&template, &bundle, system)?;
        notes.splice(0..0, diags);
        Ok(Engine { bundle, template, book, notes })
    }

    fn render_env(env: &Env) -> RenderEnv {
        RenderEnv { date: env.date.clone(), max_steps: env.max_steps }
    }

    /// The input checked and bound, with every var worked out.
    pub fn bind(&self, input: &serde_json::Value, env: &Env) -> Result<Data, Vec<Diag>> {
        let data = bind(&self.template, input, &Engine::render_env(env))?;
        compute_vars(&self.template, &data)?;
        Ok(data)
    }

    /// The pages for `input`.
    pub fn layout(&self, input: &serde_json::Value, env: &Env, policy: &Policy, cache: &Cache) -> Result<Doc, Vec<Diag>> {
        let data = self.bind(input, env)?;
        let loader = Loader { bundle: &self.bundle, policy, cache };
        let mut doc = if env.trace {
            pe_layout::layout_traced(&self.template, &data, &self.book, &loader)?
        } else {
            pe_layout::layout(&self.template, &data, &self.book, &loader)?
        };
        doc.warnings.splice(0..0, self.notes.iter().cloned());
        if env.strict && !doc.warnings.is_empty() {
            return Err(doc.warnings);
        }
        Ok(doc)
    }

    pub fn write(&self, doc: &Doc, env: &Env) -> Result<Vec<u8>, Vec<Diag>> {
        let opts = pe_pdfwrite::Options { date: Some(env.date.clone()), producer: format!("Pagefern {}", env!("CARGO_PKG_VERSION")) };
        let pdf = pe_pdfwrite::write(doc, &self.book, &opts).map_err(|e| vec![Diag::new("E-LIMIT", "", format!("the PDF could not be written: {e}"))])?;
        match &env.signer {
            Some(s) => s.sign(&pdf, doc).map_err(|m| vec![Diag::new("E-SIGN", "", m)]),
            None => Ok(pdf),
        }
    }

    pub fn render(&self, input: &serde_json::Value, env: &Env, policy: &Policy, cache: &Cache) -> Result<Rendered, Vec<Diag>> {
        let doc = self.layout(input, env, policy, cache)?;
        let pdf = self.write(&doc, env)?;
        Ok(Rendered { pdf, pages: doc.pages.len(), warnings: doc.warnings })
    }

    /// A sample input of the bundle, by its name in `data.samples` (or
    /// its file name).
    pub fn sample(&self, name: &str) -> Option<(String, Result<serde_json::Value, String>)> {
        let file = self.template.samples.iter().find(|(k, f)| k == name || f == name).map(|(_, f)| f.clone())?;
        Some((file.clone(), self.read_json(&file)))
    }

    pub fn read_json(&self, file: &str) -> Result<serde_json::Value, String> {
        let b = self.bundle.file(file).ok_or_else(|| format!("{file} is not in the bundle"))?;
        serde_json::from_slice(b).map_err(|e| format!("{file}: {e}"))
    }

    /// Checks one sample against its expected values: each key is a var
    /// name, an expression, a text with {{ }} parts, or "$pages"; a list
    /// compared with a number is compared by its length. Returns the
    /// mismatches.
    pub fn check_expected(&self, data: &Data, pages: usize, expected: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
        let mut out = Vec::new();
        for (key, want) in expected {
            let got = if key == "$pages" {
                Ok(Value::Num(pages.into()))
            } else if key.contains("{{") {
                pe_template::Tpl::parse(key).map_err(|e| e.message).and_then(|t| data.text(&t, &Scope::root()).map(Value::str).map_err(|e| e.message))
            } else if data.has_var(key) {
                data.var(key).map_err(|e| e.message)
            } else {
                pe_template::expr::parse(key).map_err(|e| e.message).and_then(|e| data.eval(&e, &Scope::root()).map_err(|e| e.message))
            };
            match got {
                Err(e) => out.push(format!("{key}: {e}")),
                Ok(v) => {
                    if !same(&v, want) {
                        out.push(format!("{key}: expected {want}, got {}", show(&v)));
                    }
                }
            }
        }
        out
    }
}

fn show(v: &Value) -> String {
    match v {
        Value::List(l) => format!("a list of {}", l.len()),
        Value::Str(s) => format!("{:?}", &**s),
        v => v.display(""),
    }
}

fn same(v: &Value, want: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    match (v, want) {
        (Value::List(l), J::Number(n)) => n.as_u64() == Some(l.len() as u64),
        (Value::Bool(a), J::Bool(b)) => a == b,
        (Value::Null | Value::Missing, J::Null) => true,
        (v, J::String(_) | J::Number(_)) if v.as_num().is_some() => {
            let s = match want {
                J::String(s) => s.clone(),
                other => other.to_string(),
            };
            match pe_template::value::parse_num(&s) {
                Some(n) => v.as_num() == Some(n),
                None => v.display("") == s,
            }
        }
        (v, J::String(s)) => v.display("") == *s,
        (v, w) => pe_template::value::equal(v, &Value::from_json(w)),
    }
}

/// Today (UTC), or the date of SOURCE_DATE_EPOCH when it is set.
/// `v` with every list's items repeated `times` times (nested lists too):
/// long inputs for checking page breaks and for benchmarks.
pub fn repeat_lists(v: &serde_json::Value, times: usize) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        J::Array(a) => {
            let items: Vec<J> = a.iter().map(|x| repeat_lists(x, times)).collect();
            J::Array(items.iter().cycle().take(items.len() * times).cloned().collect())
        }
        J::Object(m) => J::Object(m.iter().map(|(k, x)| (k.clone(), repeat_lists(x, times))).collect()),
        other => other.clone(),
    }
}

/// Today's date, from SOURCE_DATE_EPOCH or the clock. WebAssembly has no
/// clock here (reading it panics), so there the date is 1970-01-01 and
/// callers must set `Env::date` themselves.
pub fn today() -> String {
    #[cfg(target_family = "wasm")]
    let secs = 0;
    #[cfg(not(target_family = "wasm"))]
    let secs = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0));
    date_of(secs)
}

/// The UTC date of a Unix time.
pub fn date_of(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

/// A YYYY-MM-DD date, checked.
pub fn parse_date(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: u32 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    ((1..=12).contains(&m) && d >= 1 && d <= days[m as usize - 1]).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(1_797_465_600), "2026-12-17");
        assert_eq!(date_of(951_782_400), "2000-02-29");
        assert_eq!(parse_date("2024-02-29").as_deref(), Some("2024-02-29"));
        assert!(parse_date("2023-02-29").is_none());
        assert!(parse_date("2023-13-01").is_none());
        assert!(parse_date("20230101").is_none());
    }

    /// The designer's traced layout marks blocks without changing the PDF.
    #[test]
    fn tracing_keeps_the_same_pdf() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples");
        let (policy, cache) = (Policy::new(Vec::new(), Vec::new()).unwrap(), Cache::default());
        for name in ["04-table-page-break", "10-invoice"] {
            let e = Engine::new(Bundle::load(&root.join(name)).unwrap(), None, &Env::default()).unwrap();
            let input = e.read_json("input.json").unwrap();
            let env = Env { date: "2026-12-16".into(), ..Env::default() };
            let plain = e.layout(&input, &env, &policy, &cache).unwrap();
            let traced = e.layout(&input, &Env { trace: true, ..env.clone() }, &policy, &cache).unwrap();
            let outlines = traced.pages.iter().flat_map(|p| &p.items).filter(|i| matches!(i, pe_layout::Item::Outline { .. })).count();
            assert!(outlines > 10, "{name}: {outlines} outlines");
            assert_eq!(e.write(&plain, &env).unwrap(), e.write(&traced, &env).unwrap(), "{name}");
        }
    }
}
