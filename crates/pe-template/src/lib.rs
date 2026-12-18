//! The Pagefern template format: values, the expression language,
//! formats for numbers, money and dates, the typed template model and
//! checks of input data.

pub mod eval;
pub mod expr;
pub mod format;
pub mod model;
pub mod schema;
pub mod theme;
pub mod value;

pub use eval::{Data, EvalError, PageVals, Scope, Settings};
pub use expr::{Expr, Tpl};
pub use model::{Diag, Template};
pub use value::Value;

/// How a render is run, beyond what the template says.
#[derive(Debug, Clone)]
pub struct RenderEnv {
    /// The render date (ISO), from --date or SOURCE_DATE_EPOCH.
    pub date: String,
    /// Expression steps allowed.
    pub max_steps: u64,
}

impl Default for RenderEnv {
    fn default() -> RenderEnv {
        RenderEnv { date: "1970-01-01".into(), max_steps: 50_000_000 }
    }
}

/// The settings a template's expressions run with.
pub fn settings(t: &Template, env: &RenderEnv) -> Settings {
    Settings {
        locale: format::locale(&t.locale).unwrap_or_else(|| format::locale("en-US").expect("built in")),
        currency: t.currency.clone(),
        timezone: t.timezone.clone(),
        rounding: t.options.rounding,
        strict: t.options.strict,
        empty_text: t.options.empty_text.clone(),
        render_date: env.date.clone(),
        max_steps: env.max_steps,
    }
}

/// Checks the input against the template's data schema, then binds it:
/// vars and derived fields are worked out on first use.
pub fn bind(t: &Template, input: &serde_json::Value, env: &RenderEnv) -> Result<Data, Vec<Diag>> {
    if let Some(s) = &t.data_schema {
        let problems = schema::check(s, input);
        if !problems.is_empty() {
            return Err(problems);
        }
    }
    if !input.is_object() {
        return Err(vec![Diag::new("E-DATA", "", "the input should be a JSON object")]);
    }
    Ok(Data::new(settings(t, env), Value::from_json(input), t.vars.clone(), t.derive.clone()))
}

/// Works out every var, so an error in one shows before layout starts.
pub fn compute_vars(t: &Template, d: &Data) -> Result<(), Vec<Diag>> {
    let mut out = Vec::new();
    for (name, _) in &t.vars {
        if let Err(e) = d.var(name) {
            out.push(Diag::new(e.code, format!("vars.{name}"), e.message));
        }
    }
    if out.is_empty() { Ok(()) } else { Err(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn load(sample: &str, input: &str) -> (Template, Data) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples").join(sample);
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
        let (t, d) = model::parse(&j);
        assert!(d.is_empty(), "{d:?}");
        let t = t.unwrap();
        let i: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(input)).unwrap()).unwrap();
        let data = bind(&t, &i, &RenderEnv { date: "2026-12-16".into(), ..RenderEnv::default() }).unwrap_or_else(|e| panic!("{e:#?}"));
        compute_vars(&t, &data).unwrap_or_else(|e| panic!("{e:#?}"));
        (t, data)
    }

    fn num(d: &Data, var: &str) -> rust_decimal::Decimal {
        d.var(var).unwrap().as_num().unwrap_or_else(|| panic!("${var} is not a number"))
    }

    fn dec(s: &str) -> rust_decimal::Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn sample_08_totals_match_expected() {
        let (_, d) = load("08-totals", "input.json");
        for (k, v) in [
            ("subtotal", "27845.00"),
            ("discount", "696.13"),
            ("taxable", "27148.87"),
            ("tax", "2038.73"),
            ("before_round", "29187.60"),
            ("grand_total", "29188"),
            ("round_off", "0.40"),
        ] {
            assert_eq!(num(&d, k), dec(v), "${k}");
        }
        let t = Tpl::parse("{{ $grand_total | currency }}|{{ $grand_total | words }}").unwrap();
        assert_eq!(d.text(&t, &Scope::root()).unwrap(), "₹29,188.00|Rupees Twenty-Nine Thousand One Hundred Eighty-Eight Only");
    }

    #[test]
    fn sample_10_invoice_totals_match_expected() {
        let (_, d) = load("10-invoice", "input.json");
        assert!(d.var("intra_state").unwrap().truthy());
        for (k, v) in [("taxable", "332412.50"), ("cgst", "12799.93"), ("sgst", "12799.93"), ("igst", "0"), ("before_round", "358012.36"), ("grand_total", "358012"), ("round_off", "-0.36")] {
            assert_eq!(num(&d, k), dec(v), "${k}");
        }
        assert_eq!(d.eval(&expr::parse("len(lines)").unwrap(), &Scope::root()).unwrap().display(""), "42");
        let (_, d) = load("10-invoice", "input-short.json");
        assert!(!d.var("intra_state").unwrap().truthy());
        for (k, v) in [("taxable", "42500.00"), ("igst", "2125.00"), ("before_round", "44625.00"), ("grand_total", "44625"), ("round_off", "0.00"), ("balance", "0.00")] {
            assert_eq!(num(&d, k), dec(v), "${k}");
        }
    }

    #[test]
    fn every_sample_input_binds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples");
        let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).collect();
        dirs.sort();
        for dir in dirs {
            let name = dir.file_name().unwrap().to_string_lossy().to_string();
            let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
            let t = model::parse(&j).0.unwrap();
            for (_, f) in &t.samples {
                load(&name, f);
            }
        }
    }
}
