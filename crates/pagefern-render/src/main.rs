//! pagefern-render: fills Pagefern PDF templates with JSON data.
//!
//! One self-contained program for servers: no PDFium, no browser, no
//! system fonts unless asked. The same template, data, version and --date
//! always give the same bytes.

mod bench;
mod serve;

use pagefern_render::bundle::Bundle;
use pagefern_render::engine::{Engine, Env, MAX_INPUT, Rendered, is_error, parse_date};
use pagefern_render::fonts::{self, SystemFonts};
use pagefern_render::loader::{Cache, Policy};
use pagefern_render::{diag_line, schema};
use pe_template::{Diag, Scope, Tpl};
use serde_json::{Value as J, json};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// One batch line: its file name, page count and laid-out pages, or what went wrong.
type BatchResult = Result<(String, usize, pe_layout::Doc), Vec<Diag>>;

const USAGE: &str = "pagefern-render: fill Pagefern PDF templates with JSON data

Usage:
  pagefern-render render TEMPLATE --data input.json -o out.pdf
  pagefern-render batch TEMPLATE --data invoices.jsonl --out-dir out/ [--name '{{ invoice.number }}.pdf'] [--jobs 8] [--merge all.pdf]
  pagefern-render validate TEMPLATE [--data input.json] [--format json]
  pagefern-render schema TEMPLATE
  pagefern-render themes TEMPLATE
  pagefern-render sample TEMPLATE [-o input.json]
  pagefern-render test TEMPLATE... [--out-dir pdfs/]
  pagefern-render bench TEMPLATE... [--data input.json] [--runs 20] [--scale 10] [--jobs 8] [--format json]
  pagefern-render pack FOLDER -o invoice.pft
  pagefern-render import FORM.pdf -o FOLDER|form.pft
  pagefern-render fonts [TEMPLATE] [--system-fonts]
  pagefern-render serve --templates FOLDER [--listen 127.0.0.1:8080] [--token SECRET] [--jobs 4]

TEMPLATE is a .pft bundle, a folder with template.json, or a template.json.
'-' reads data from stdin or writes the PDF to stdout.

Render options:
  --sample NAME          use a sample input packed with the template
  --theme NAME           use one of the template's themes (see the themes command)
  --date YYYY-MM-DD      the render date (default: SOURCE_DATE_EPOCH, else today)
  --strict               warnings stop the render
  --assets-dir DIR       pictures may also come from this folder (repeatable)
  --allow-net HOST       pictures may be fetched over https from HOST (repeatable,
                         *.example.com for subdomains); off by default
  --system-fonts         use installed fonts for families the template doesn't pack
  --max-pages N          page limit (default 1000)
  --max-steps N          expression steps per render (default 50000000)
  --pdf-a 2b|3b|off      write PDF/A-2b or PDF/A-3b, or plain PDF, whatever the template says
  --sign CERT            sign each PDF with a .p12/.pfx file, or a PEM file with the key
                         and certificates; into the template's signature field if it
                         has one, otherwise invisibly
  --sign-password-env V  the .p12 password is in environment variable V
                         (default PAGEFERN_SIGN_PASSWORD)
  --sign-password-file F the .p12 password is the first line of file F
  --sign-field NAME      the signature field to sign (default: the first)
  --sign-reason TEXT     the reason, when the field doesn't give one
  --sign-location TEXT   the place, when the field doesn't give one

Import makes a template from a PDF: its pages become the background and its
form fields become data fields in the same places, with an input.json holding
the values the form had. Check it in the designer, then render it like any
other template.

Bench options:
  --runs N               timed renders per template (default 20)
  --scale N              repeat every list in the input N times (default 1)
  --jobs N               also time renders on N threads at once
  --format json          print the results as JSON

Server options:
  --listen ADDR          default 127.0.0.1:8080
  --token SECRET         require 'Authorization: Bearer SECRET' (or set PAGEFERN_RENDER_TOKEN)
  --jobs N               requests handled at once (default: number of CPUs)
  --timeout SECONDS      time per render (default 30)
  --allow-template-upload  accept {\"template\": ..., \"data\": ...} at POST /v1/render

Exit codes: 0 done, 1 warnings with --strict, 2 errors.";

/// Command-line arguments: positionals and --options (repeatable).
struct Args {
    pos: Vec<String>,
    opts: BTreeMap<String, Vec<String>>,
}

const FLAGS: &[&str] = &["strict", "system-fonts", "allow-template-upload", "help", "version"];

impl Args {
    fn parse(raw: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut pos = Vec::new();
        let mut opts: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut it = raw.peekable();
        while let Some(a) = it.next() {
            let name = if a == "-o" {
                "out".to_owned()
            } else if a == "-h" {
                "help".to_owned()
            } else if let Some(n) = a.strip_prefix("--") {
                n.to_owned()
            } else {
                pos.push(a);
                continue;
            };
            let (name, inline) = match name.split_once('=') {
                Some((n, v)) => (n.to_owned(), Some(v.to_owned())),
                None => (name, None),
            };
            if FLAGS.contains(&name.as_str()) {
                opts.entry(name).or_default().push("1".into());
                continue;
            }
            let v = match inline {
                Some(v) => v,
                None => it.next().ok_or_else(|| format!("--{name} needs a value"))?,
            };
            opts.entry(name).or_default().push(v);
        }
        Ok(Args { pos, opts })
    }

    fn get(&self, k: &str) -> Option<&str> {
        self.opts.get(k).and_then(|v| v.last()).map(|s| s.as_str())
    }

    fn all(&self, k: &str) -> Vec<String> {
        self.opts.get(k).map(|v| v.iter().flat_map(|s| s.split(',')).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
    }

    fn flag(&self, k: &str) -> bool {
        self.opts.contains_key(k)
    }

    fn num(&self, k: &str, default: usize) -> Result<usize, String> {
        match self.get(k) {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("--{k} should be a number")),
        }
    }

    fn check(&self, allowed: &[&str]) -> Result<(), String> {
        for k in self.opts.keys() {
            if !allowed.contains(&k.as_str()) && !["help"].contains(&k.as_str()) {
                return Err(format!("--{k} is not an option of this command (see pagefern-render --help)"));
            }
        }
        Ok(())
    }
}

const RENDER_OPTS: &[&str] = &[
    "date", "theme", "strict", "assets-dir", "allow-net", "system-fonts", "max-pages", "max-steps", "pdf-a", "sign", "sign-password-env", "sign-password-file", "sign-field", "sign-reason",
    "sign-location",
];

fn env_of(a: &Args) -> Result<Env, String> {
    let mut env = Env::default();
    if let Some(d) = a.get("date") {
        env.date = parse_date(d).ok_or("--date should be YYYY-MM-DD")?;
    }
    env.strict = a.flag("strict");
    env.theme = a.get("theme").map(str::to_owned);
    env.max_pages = a.num("max-pages", 1000)?;
    env.max_steps = a.num("max-steps", 50_000_000)? as u64;
    if let Some(v) = a.get("pdf-a") {
        use pe_template::model::PdfStandard;
        env.standard = Some(match v {
            "2b" | "pdf-a-2b" => PdfStandard::PdfA2b,
            "3b" | "pdf-a-3b" => PdfStandard::PdfA3b,
            "off" | "none" => PdfStandard::None,
            _ => return Err("--pdf-a should be 2b, 3b or off".into()),
        });
    }
    env.signer = signer_of(a)?.map(Arc::new);
    Ok(env)
}

/// The certificate to sign with, from --sign. The password never goes on
/// the command line: it comes from a file or an environment variable.
fn signer_of(a: &Args) -> Result<Option<pagefern_render::sign::Signer>, String> {
    let Some(path) = a.get("sign") else {
        for k in ["sign-password-env", "sign-password-file", "sign-field", "sign-reason", "sign-location"] {
            if a.get(k).is_some() {
                return Err(format!("--{k} needs --sign CERTIFICATE"));
            }
        }
        return Ok(None);
    };
    let data = std::fs::read(path).map_err(|e| format!("can't read the certificate {path}: {e}"))?;
    let password = match (a.get("sign-password-file"), a.get("sign-password-env")) {
        (Some(_), Some(_)) => return Err("give --sign-password-file or --sign-password-env, not both".into()),
        (Some(f), None) => std::fs::read_to_string(f).map_err(|e| format!("can't read the password file {f}: {e}"))?.trim_end_matches(['\r', '\n']).to_owned(),
        (None, Some(v)) => std::env::var(v).map_err(|_| format!("the environment variable {v} (from --sign-password-env) is not set"))?,
        (None, None) => std::env::var("PAGEFERN_SIGN_PASSWORD").unwrap_or_default(),
    };
    let mut s = pagefern_render::sign::Signer::open(&data, &password).map_err(|e| format!("{path}: {e}"))?;
    s.field = a.get("sign-field").map(str::to_owned);
    s.reason = a.get("sign-reason").map(str::to_owned);
    s.location = a.get("sign-location").map(str::to_owned);
    s.time = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|v| v.trim().parse().ok());
    Ok(Some(s))
}

fn policy_of(a: &Args) -> Result<Policy, String> {
    Policy::new(a.all("assets-dir").into_iter().map(PathBuf::from).collect(), a.all("allow-net"))
}

fn system_of(a: &Args) -> Option<SystemFonts> {
    a.flag("system-fonts").then(SystemFonts::scan)
}


/// A failure with its exit code.
struct Fail(u8, String);

impl From<String> for Fail {
    fn from(s: String) -> Fail {
        Fail(2, s)
    }
}

fn diag_fail(d: &[Diag]) -> Fail {
    let code = if d.iter().any(is_error) { 2 } else { 1 };
    Fail(code, d.iter().map(diag_line).collect::<Vec<_>>().join("\n"))
}

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pagefern-render: {e}");
            return ExitCode::from(2);
        }
    };
    if args.flag("version") || args.pos.first().is_some_and(|c| c == "version") {
        println!("pagefern-render {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Some(cmd) = args.pos.first().cloned().filter(|_| !args.flag("help")) else {
        println!("{USAGE}");
        return if args.flag("help") || args.pos.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    };
    let r = match cmd.as_str() {
        "render" => cmd_render(&args),
        "batch" => cmd_batch(&args),
        "validate" => cmd_validate(&args),
        "schema" => cmd_schema(&args),
        "themes" => cmd_themes(&args),
        "sample" => cmd_sample(&args),
        "test" => cmd_test(&args),
        "bench" => cmd_bench(&args),
        "pack" => cmd_pack(&args),
        "import" => cmd_import(&args),
        "fonts" => cmd_fonts(&args),
        "serve" => cmd_serve(&args),
        "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(Fail(2, format!("there is no command {other:?} (see pagefern-render --help)"))),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn template_arg(a: &Args) -> Result<&str, Fail> {
    a.pos.get(1).map(|s| s.as_str()).ok_or_else(|| Fail(2, "name a template: a .pft file, a folder or a template.json".into()))
}

fn load(a: &Args, env: &Env, system: Option<&SystemFonts>) -> Result<Engine, Fail> {
    let b = Bundle::load(Path::new(template_arg(a)?))?;
    let e = Engine::new(b, system, env).map_err(|d| diag_fail(&d))?;
    Ok(e)
}

fn read_input(path: &str) -> Result<J, String> {
    let mut buf = Vec::new();
    if path == "-" {
        std::io::stdin().lock().take(MAX_INPUT as u64 + 1).read_to_end(&mut buf).map_err(|e| format!("stdin: {e}"))?;
    } else {
        let f = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        f.take(MAX_INPUT as u64 + 1).read_to_end(&mut buf).map_err(|e| format!("{path}: {e}"))?;
    }
    if buf.len() > MAX_INPUT {
        return Err(format!("{path}: larger than {} MB", MAX_INPUT >> 20));
    }
    serde_json::from_slice(&buf).map_err(|e| format!("{path}: not JSON: {e}"))
}

/// The input named by --data or --sample (or the template's first sample).
fn input_of(a: &Args, e: &Engine) -> Result<(String, J), Fail> {
    if let Some(d) = a.get("data") {
        return Ok((d.to_owned(), read_input(d)?));
    }
    let name = match a.get("sample") {
        Some(s) => s.to_owned(),
        None => e.template.samples.first().map(|(k, _)| k.clone()).ok_or_else(|| Fail(2, "give the data with --data input.json (the template has no samples)".into()))?,
    };
    let (file, j) = e.sample(&name).ok_or_else(|| Fail(2, format!("the template has no sample called {name}")))?;
    Ok((file, j?))
}

fn write_out(path: &str, bytes: &[u8]) -> Result<(), String> {
    if path == "-" {
        let mut o = std::io::stdout().lock();
        o.write_all(bytes).and_then(|_| o.flush()).map_err(|e| format!("stdout: {e}"))
    } else {
        std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))
    }
}

fn print_warnings(w: &[Diag]) {
    for d in w {
        eprintln!("warning: {}", diag_line(d));
    }
}

fn cmd_render(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["data", "sample", "out"]].concat())?;
    let env = env_of(a)?;
    let system = system_of(a);
    let e = load(a, &env, system.as_ref())?;
    let (_, input) = input_of(a, &e)?;
    let policy = policy_of(a)?;
    let Rendered { pdf, pages, warnings } = e.render(&input, &env, &policy, &Cache::default()).map_err(|d| diag_fail(&d))?;
    let out = a.get("out").map(str::to_owned).unwrap_or_else(|| format!("{}.pdf", e.bundle.name));
    write_out(&out, &pdf)?;
    print_warnings(&warnings);
    if out != "-" {
        eprintln!("wrote {out}: {pages} page{}", if pages == 1 { "" } else { "s" });
    }
    Ok(())
}

/// A file name from a --name text: no folders, nothing hidden.
fn safe_name(s: &str) -> String {
    let mut n: String = s.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c }).collect();
    n = n.trim().trim_start_matches('.').to_owned();
    if n.is_empty() {
        n = "document".into();
    }
    if !n.to_ascii_lowercase().ends_with(".pdf") {
        n.push_str(".pdf");
    }
    n
}

fn cmd_batch(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["data", "out-dir", "name", "jobs", "merge"]].concat())?;
    let env = env_of(a)?;
    let system = system_of(a);
    let e = load(a, &env, system.as_ref())?;
    let policy = policy_of(a)?;
    let data = a.get("data").ok_or("give the inputs with --data inputs.jsonl (one JSON object per line)".to_string())?;
    let mut text = String::new();
    if data == "-" {
        std::io::stdin().read_to_string(&mut text).map_err(|e| format!("stdin: {e}"))?;
    } else {
        text = std::fs::read_to_string(data).map_err(|e| format!("{data}: {e}"))?;
    }
    let lines: Vec<(usize, &str)> = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty()).collect();
    let merge = a.get("merge");
    let out_dir = a.get("out-dir").map(PathBuf::from);
    if out_dir.is_none() && merge.is_none() {
        return Err(Fail(2, "give --out-dir for one PDF per line, or --merge all.pdf for one file".into()));
    }
    if let Some(d) = &out_dir {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let name_tpl = match a.get("name") {
        Some(n) => Some(Tpl::parse(n).map_err(|e| format!("--name: {}", e.message))?),
        None => None,
    };
    let jobs = a.num("jobs", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))?.clamp(1, 256);
    let width = lines.last().map(|(n, _)| n.to_string().len()).unwrap_or(1).max(4);
    let cache = Cache::default();
    let next = AtomicUsize::new(0);
    let used = Mutex::new(HashSet::new());
    let results: Mutex<Vec<(usize, BatchResult)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.min(lines.len().max(1)) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(line, src)) = lines.get(i) else { break };
                    let r = (|| -> Result<(String, usize, pe_layout::Doc), Vec<Diag>> {
                        let input: J = serde_json::from_str(src).map_err(|err| vec![Diag::new("E-DATA", "", format!("not JSON: {err}"))])?;
                        let name = match &name_tpl {
                            Some(t) => {
                                let d = e.bind(&input, &env)?;
                                safe_name(&d.text(t, &Scope::root()).map_err(|err| vec![Diag::new(err.code, "--name", err.message)])?)
                            }
                            None => format!("{line:0width$}.pdf"),
                        };
                        let doc = e.layout(&input, &env, &policy, &cache)?;
                        let mut name = name;
                        {
                            let mut u = used.lock().unwrap();
                            let stem = name.trim_end_matches(".pdf").to_owned();
                            let mut k = 2;
                            while !u.insert(name.to_lowercase()) {
                                name = format!("{stem}-{k}.pdf");
                                k += 1;
                            }
                        }
                        if let Some(dir) = &out_dir {
                            let pdf = e.write(&doc, &env)?;
                            std::fs::write(dir.join(&name), pdf).map_err(|err| vec![Diag::new("E-LIMIT", "", format!("{name}: {err}"))])?;
                        }
                        let pages = doc.pages.len();
                        let keep = if merge.is_some() { doc } else { pe_layout::Doc { pages: Vec::new(), assets: Vec::new(), bookmarks: Vec::new(), meta: Default::default(), warnings: doc.warnings } };
                        Ok((name, pages, keep))
                    })();
                    results.lock().unwrap().push((line, r));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(l, _)| *l);
    let (mut ok, mut failed, mut pages) = (0, 0, 0);
    let mut merged: Option<pe_layout::Doc> = None;
    for (line, r) in results {
        match r {
            Ok((name, n, doc)) => {
                ok += 1;
                pages += n;
                for w in &doc.warnings {
                    eprintln!("line {line} ({name}): warning: {}", diag_line(w));
                }
                if merge.is_some() {
                    match &mut merged {
                        None => merged = Some(doc),
                        Some(m) => m.append(doc),
                    }
                }
            }
            Err(d) => {
                failed += 1;
                for x in &d {
                    eprintln!("line {line}: {}", diag_line(x));
                }
            }
        }
    }
    if let (Some(path), Some(doc)) = (merge, &merged) {
        let pdf = e.write(doc, &env).map_err(|d| diag_fail(&d))?;
        write_out(path, &pdf)?;
        eprintln!("wrote {path}: {} pages", doc.pages.len());
    }
    eprintln!("rendered {ok} of {} ({pages} pages){}", ok + failed, if failed > 0 { format!(", {failed} failed") } else { String::new() });
    if failed > 0 { Err(Fail(2, String::new())) } else { Ok(()) }
}

fn cmd_validate(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["data", "sample", "format"]].concat())?;
    let json_out = match a.get("format") {
        None | Some("text") => false,
        Some("json") => true,
        Some(_) => return Err(Fail(2, "--format should be text or json".into())),
    };
    let mut env = env_of(a)?;
    let strict = env.strict;
    env.strict = false;
    let system = system_of(a);
    let mut errors: Vec<(String, Diag)> = Vec::new();
    let mut warnings: Vec<(String, Diag)> = Vec::new();
    let mut checked = Vec::new();
    match Bundle::load(Path::new(template_arg(a)?)).map_err(|e| vec![Diag::new("E-TPL", "", e)]).and_then(|b| Engine::new(b, system.as_ref(), &env)) {
        Err(d) => {
            for x in d {
                if is_error(&x) { errors.push(("template".into(), x)) } else { warnings.push(("template".into(), x)) }
            }
        }
        Ok(e) => {
            let policy = policy_of(a)?;
            let cache = Cache::default();
            let inputs: Vec<(String, Result<J, String>)> = if let Some(d) = a.get("data") {
                vec![(d.to_owned(), read_input(d))]
            } else if let Some(s) = a.get("sample") {
                vec![e.sample(s).ok_or_else(|| Fail(2, format!("the template has no sample called {s}")))?]
            } else {
                e.template.samples.iter().map(|(_, f)| (f.clone(), e.read_json(f))).collect()
            };
            if inputs.is_empty() {
                warnings.extend(e.notes.iter().map(|d| ("template".to_owned(), d.clone())));
            }
            for (name, input) in inputs {
                checked.push(name.clone());
                let input = match input {
                    Ok(i) => i,
                    Err(m) => {
                        errors.push((name, Diag::new("E-DATA", "", m)));
                        continue;
                    }
                };
                match e.layout(&input, &env, &policy, &cache) {
                    Ok(doc) => warnings.extend(doc.warnings.into_iter().map(|d| (name.clone(), d))),
                    Err(d) => {
                        for x in d {
                            if is_error(&x) { errors.push((name.clone(), x)) } else { warnings.push((name.clone(), x)) }
                        }
                    }
                }
            }
        }
    }
    let code = if !errors.is_empty() { 2 } else if strict && !warnings.is_empty() { 1 } else { 0 };
    if json_out {
        let one = |(n, d): &(String, Diag)| json!({ "input": n, "code": d.code, "path": d.path, "message": d.message });
        let out = json!({ "ok": code == 0, "checked": checked, "errors": errors.iter().map(one).collect::<Vec<_>>(), "warnings": warnings.iter().map(one).collect::<Vec<_>>() });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        for (n, d) in &errors {
            println!("error ({n}): {}", diag_line(d));
        }
        for (n, d) in &warnings {
            println!("warning ({n}): {}", diag_line(d));
        }
        if errors.is_empty() {
            let what = if checked.is_empty() { "the template".to_owned() } else { format!("the template with {}", checked.join(", ")) };
            println!("ok: {what} ({} warning{})", warnings.len(), if warnings.len() == 1 { "" } else { "s" });
        }
    }
    if code == 0 { Ok(()) } else { Err(Fail(code, String::new())) }
}

fn sample_inputs(e: &Engine) -> Vec<J> {
    e.template.samples.iter().filter_map(|(_, f)| e.read_json(f).ok()).collect()
}

fn cmd_schema(a: &Args) -> Result<(), Fail> {
    a.check(&["out"])?;
    let e = load(a, &Env::default(), None)?;
    let (s, inferred) = schema::input_schema(e.template.data_schema.as_ref(), &sample_inputs(&e));
    if inferred {
        eprintln!("note: the template declares no data.schema; this one is worked out from its sample inputs");
    }
    let text = serde_json::to_string_pretty(&s).unwrap_or_default() + "\n";
    write_out(a.get("out").unwrap_or("-"), text.as_bytes())?;
    Ok(())
}

/// The template's themes, its own choice marked.
fn cmd_themes(a: &Args) -> Result<(), Fail> {
    a.check(&[])?;
    let e = load(a, &Env::default(), None)?;
    if e.template.themes.is_empty() {
        println!("{} has no themes", e.bundle.name);
        return Ok(());
    }
    let w = e.template.themes.iter().map(|t| t.key.chars().count()).max().unwrap_or(0);
    let used = e.template.theme.clone().unwrap_or_else(|| e.template.themes[0].key.clone());
    for t in &e.template.themes {
        let mark = if used == t.key { "*" } else { " " };
        let about = if t.description.is_empty() { t.label.clone() } else { format!("{}: {}", t.label, t.description) };
        println!("{mark} {:w$}  {about}", t.key);
    }
    Ok(())
}

fn cmd_sample(a: &Args) -> Result<(), Fail> {
    a.check(&["out"])?;
    let e = load(a, &Env::default(), None)?;
    let (s, _) = schema::input_schema(e.template.data_schema.as_ref(), &sample_inputs(&e));
    let text = serde_json::to_string_pretty(&schema::skeleton(&s)).unwrap_or_default() + "\n";
    write_out(a.get("out").unwrap_or("-"), text.as_bytes())?;
    Ok(())
}

/// Renders every sample of each template twice: no errors, the same bytes
/// both times, and the values in expected.json.
fn cmd_test(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["out-dir"]].concat())?;
    let mut env = env_of(a)?;
    if a.get("date").is_none() {
        env.date = "2026-12-16".into();
    }
    let system = system_of(a);
    let policy = policy_of(a)?;
    let out_dir = a.get("out-dir").map(PathBuf::from);
    if let Some(d) = &out_dir {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    if a.pos.len() < 2 {
        return Err(Fail(2, "name one or more templates to test".into()));
    }
    let (mut passed, mut failed) = (0, 0);
    for path in &a.pos[1..] {
        let mut fail = |what: String| {
            failed += 1;
            println!("FAIL {what}");
        };
        let engine = Bundle::load(Path::new(path)).map_err(|e| vec![Diag::new("E-TPL", "", e)]).and_then(|b| Engine::new(b, system.as_ref(), &env));
        let e = match engine {
            Ok(e) => e,
            Err(d) => {
                fail(format!("{path}: {}", d.iter().map(diag_line).collect::<Vec<_>>().join("; ")));
                continue;
            }
        };
        if e.template.samples.is_empty() {
            fail(format!("{path}: the template has no samples (data.samples) to test"));
            continue;
        }
        let expected = match e.bundle.file("expected.json") {
            None => None,
            Some(b) => match serde_json::from_slice::<J>(b) {
                Ok(J::Object(m)) => Some(m),
                _ => {
                    fail(format!("{path}: expected.json is not a JSON object"));
                    continue;
                }
            },
        };
        let files: Vec<&str> = e.template.samples.iter().map(|(_, f)| f.as_str()).collect();
        // expected.json holds values for every sample by file name, or for
        // the first sample only.
        let per_file = expected.as_ref().is_some_and(|m| m.keys().all(|k| files.contains(&k.as_str())));
        let cache = Cache::default();
        for (i, (_, file)) in e.template.samples.iter().enumerate() {
            let label = format!("{}/{file}", e.bundle.name);
            let input = match e.read_json(file) {
                Ok(j) => j,
                Err(m) => {
                    fail(format!("{label}: {m}"));
                    continue;
                }
            };
            let first = e.render(&input, &env, &policy, &cache);
            let second = e.render(&input, &env, &policy, &cache);
            let r = match (first, second) {
                (Err(d), _) | (_, Err(d)) => {
                    fail(format!("{label}: {}", d.iter().map(diag_line).collect::<Vec<_>>().join("; ")));
                    continue;
                }
                (Ok(a), Ok(b)) => {
                    if a.pdf != b.pdf {
                        fail(format!("{label}: two renders gave different bytes"));
                        continue;
                    }
                    a
                }
            };
            let want = match &expected {
                Some(m) if per_file => m.get(file.as_str()).and_then(|v| v.as_object()).cloned(),
                Some(m) if i == 0 => Some(m.clone()),
                _ => None,
            };
            let mut problems = Vec::new();
            if let Some(w) = &want {
                match e.bind(&input, &env) {
                    Ok(d) => problems = e.check_expected(&d, r.pages, w),
                    Err(d) => problems = d.iter().map(diag_line).collect(),
                }
            }
            if let Some(d) = &out_dir {
                let n = format!("{}--{}.pdf", e.bundle.name, file.trim_end_matches(".json").replace('/', "_"));
                std::fs::write(d.join(n), &r.pdf).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            if problems.is_empty() {
                passed += 1;
                let checks = want.map(|w| format!(", {} expected value{} match", w.len(), if w.len() == 1 { "" } else { "s" })).unwrap_or_default();
                println!("ok   {label}: {} page{}, {} warning{}{checks}", r.pages, if r.pages == 1 { "" } else { "s" }, r.warnings.len(), if r.warnings.len() == 1 { "" } else { "s" });
                for w in &r.warnings {
                    println!("       warning: {}", diag_line(w));
                }
            } else {
                fail(format!("{label}:\n       {}", problems.join("\n       ")));
            }
        }
        // Every other theme: each sample renders, the same bytes twice.
        if env.theme.is_some() {
            continue;
        }
        let used = e.template.theme.clone().or_else(|| e.template.themes.first().map(|t| t.key.clone()));
        for th in e.template.themes.iter().filter(|t| used.as_ref() != Some(&t.key)) {
            let mut tenv = env.clone();
            tenv.theme = Some(th.key.clone());
            let b = Bundle { name: e.bundle.name.clone(), template: e.bundle.template.clone(), files: e.bundle.files.clone() };
            let te = match Engine::new(b, system.as_ref(), &tenv) {
                Ok(x) => x,
                Err(d) => {
                    fail(format!("{} theme {}: {}", e.bundle.name, th.key, d.iter().map(diag_line).collect::<Vec<_>>().join("; ")));
                    continue;
                }
            };
            for (_, file) in &te.template.samples {
                let label = format!("{}/{file} theme {}", e.bundle.name, th.key);
                let r = te.read_json(file).map_err(|m| vec![Diag::new("E-DATA", "", m)]).and_then(|input| {
                    let a = te.render(&input, &tenv, &policy, &cache)?;
                    let b = te.render(&input, &tenv, &policy, &cache)?;
                    Ok((a, b))
                });
                match r {
                    Err(d) => fail(format!("{label}: {}", d.iter().map(diag_line).collect::<Vec<_>>().join("; "))),
                    Ok((a, b)) if a.pdf != b.pdf => fail(format!("{label}: two renders gave different bytes")),
                    Ok((a, _)) => {
                        if let Some(d) = &out_dir {
                            let n = format!("{}--{}--{}.pdf", e.bundle.name, file.trim_end_matches(".json").replace('/', "_"), th.key);
                            std::fs::write(d.join(n), &a.pdf).map_err(|e| format!("{}: {e}", d.display()))?;
                        }
                        passed += 1;
                        println!("ok   {label}: {} page{}, {} warning{}", a.pages, if a.pages == 1 { "" } else { "s" }, a.warnings.len(), if a.warnings.len() == 1 { "" } else { "s" });
                    }
                }
            }
        }
    }
    println!("{passed} passed, {failed} failed");
    if failed > 0 { Err(Fail(2, String::new())) } else { Ok(()) }
}

fn cmd_bench(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["data", "sample", "runs", "scale", "jobs", "format"]].concat())?;
    let mut env = env_of(a)?;
    if a.get("date").is_none() {
        env.date = "2026-12-16".into();
    }
    let system = system_of(a);
    let policy = policy_of(a)?;
    let runs = a.num("runs", 20)?.clamp(1, 100_000);
    let scale = a.num("scale", 1)?.clamp(1, 10_000);
    let jobs = a.num("jobs", 1)?.clamp(1, 256);
    let json_out = match a.get("format") {
        None | Some("text") => false,
        Some("json") => true,
        Some(f) => return Err(Fail(2, format!("--format should be text or json, not {f}"))),
    };
    if a.pos.len() < 2 {
        return Err(Fail(2, "name one or more templates to time".into()));
    }
    let mut out = Vec::new();
    for path in &a.pos[1..] {
        let b = Bundle::load(Path::new(path))?;
        let e = Engine::new(b, system.as_ref(), &env).map_err(|d| diag_fail(&d))?;
        let (file, input) = input_of(a, &e)?;
        let label = format!("{}/{}{}", e.bundle.name, file, if scale > 1 { format!(" x{scale}") } else { String::new() });
        let r = bench::run(&e, label, &input, &bench::Plan { scale, runs, jobs }, &env, &policy)?;
        if json_out {
            out.push(bench::to_json(&r));
        } else {
            println!("{}", bench::line(&r));
        }
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&J::Array(out)).unwrap_or_default());
    }
    Ok(())
}

fn cmd_pack(a: &Args) -> Result<(), Fail> {
    a.check(&["out", "system-fonts"])?;
    let src = template_arg(a)?;
    let out = a.get("out").ok_or_else(|| Fail(2, "give the bundle's name with -o invoice.pft".into()))?;
    let b = Bundle::load(Path::new(src))?;
    let bytes = b.to_zip()?;
    // Check what was packed, as the server will read it.
    let packed = Bundle::from_zip(std::io::Cursor::new(&bytes), b.name.clone())?;
    let e = Engine::new(packed, None, &Env::default()).map_err(|d| diag_fail(&d))?;
    for (k, f) in &e.template.samples {
        if e.bundle.file(f).is_none() {
            eprintln!("warning: the sample {k} ({f}) is not in the folder");
        }
    }
    print_warnings(&e.notes);
    write_out(out, &bytes)?;
    eprintln!("wrote {out}: template.json and {} file{}", b.files.len(), if b.files.len() == 1 { "" } else { "s" });
    Ok(())
}

fn cmd_import(a: &Args) -> Result<(), Fail> {
    a.check(&["out"])?;
    let src = a.pos.get(1).ok_or_else(|| Fail(2, "name the PDF to make a template from".into()))?;
    let out = a.get("out").ok_or_else(|| Fail(2, "give a folder or a .pft file with -o".into()))?;
    let data = std::fs::read(src).map_err(|e| format!("{src}: {e}"))?;
    let file = Path::new(src).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let im = pagefern_render::import::from_pdf(&data, &file).map_err(|e| format!("{src}: {e}"))?;
    // Render the sample once, so a template that can't render is never written.
    let packed = Bundle { name: im.bundle.name.clone(), template: im.bundle.template.clone(), files: im.bundle.files.clone() };
    let e = Engine::new(packed, None, &Env::default()).map_err(|d| diag_fail(&d))?;
    let (_, input) = e.sample("sample").ok_or_else(|| Fail(2, "the made template has no sample".into()))?;
    let r = e.render(&input?, &Env::default(), &Policy::new(Vec::new(), Vec::new())?, &Cache::default()).map_err(|d| diag_fail(&d))?;
    print_warnings(&r.warnings);
    let outp = Path::new(out);
    if out.ends_with(".pft") {
        write_out(out, &im.bundle.to_zip()?)?;
    } else {
        if outp.join("template.json").exists() {
            return Err(Fail(2, format!("{out} already holds a template.json; pick a new folder")));
        }
        std::fs::create_dir_all(outp.join("assets")).map_err(|e| format!("{out}: {e}"))?;
        std::fs::write(outp.join("template.json"), pagefern_render::import::pretty(&im.bundle.template)).map_err(|e| format!("{out}: {e}"))?;
        for (k, v) in &im.bundle.files {
            std::fs::write(outp.join(k), v.as_slice()).map_err(|e| format!("{out}/{k}: {e}"))?;
        }
    }
    eprintln!(
        "wrote {out}: {} page{}, {} field{} (fill input.json and render it)",
        im.pages,
        if im.pages == 1 { "" } else { "s" },
        im.fields,
        if im.fields == 1 { "" } else { "s" }
    );
    for n in &im.notes {
        eprintln!("note: {n}");
    }
    Ok(())
}

fn cmd_fonts(a: &Args) -> Result<(), Fail> {
    a.check(&["system-fonts"])?;
    let system = system_of(a);
    let book = if a.pos.len() > 1 { load(a, &Env::default(), system.as_ref())?.book } else { pe_text::FontBook::new() };
    println!("Fonts a render can use:");
    for l in fonts::describe(&book) {
        println!("  {l}");
    }
    if let Some(s) = &system {
        println!("Installed fonts (used with --system-fonts when a template names them):");
        for n in s.names() {
            println!("  {n}");
        }
    }
    Ok(())
}

fn cmd_serve(a: &Args) -> Result<(), Fail> {
    a.check(&[RENDER_OPTS, &["templates", "listen", "token", "jobs", "timeout", "allow-template-upload"]].concat())?;
    let templates = a.get("templates").map(PathBuf::from).or_else(|| a.pos.get(1).map(PathBuf::from)).ok_or_else(|| Fail(2, "give the templates folder with --templates DIR".into()))?;
    let token = a.get("token").map(str::to_owned).or_else(|| std::env::var("PAGEFERN_RENDER_TOKEN").ok()).filter(|t| !t.is_empty());
    let cfg = serve::Config {
        templates,
        listen: a.get("listen").unwrap_or("127.0.0.1:8080").to_owned(),
        token,
        jobs: a.num("jobs", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))?,
        timeout: std::time::Duration::from_secs(a.num("timeout", 30)? as u64),
        allow_upload: a.flag("allow-template-upload"),
        env: env_of(a)?,
        policy: Arc::new(policy_of(a)?),
        system: system_of(a),
    };
    serve::run(cfg)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_and_names() {
        let a = Args::parse(["render", "t.pft", "--data=x.json", "-o", "out.pdf", "--allow-net", "a.com,b.com", "--allow-net", "c.com", "--strict"].into_iter().map(String::from)).unwrap();
        assert_eq!(a.pos, ["render", "t.pft"]);
        assert_eq!(a.get("data"), Some("x.json"));
        assert_eq!(a.get("out"), Some("out.pdf"));
        assert_eq!(a.all("allow-net"), ["a.com", "b.com", "c.com"]);
        assert!(a.flag("strict"));
        assert!(Args::parse(["--data"].into_iter().map(String::from)).is_err());
        assert_eq!(safe_name("INV/2026/001"), "INV_2026_001.pdf");
        assert_eq!(safe_name("../x.pdf"), "_x.pdf");
        assert_eq!(safe_name(""), "document.pdf");
    }
}
