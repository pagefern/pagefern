//! `pagefern-render serve`: renders over HTTP.
//!
//! Templates come from the server's own folder; with
//! --allow-template-upload a request may also carry a template (JSON
//! only, no files). There is no login: it listens on 127.0.0.1 unless told
//! otherwise and is meant to sit behind the caller's gateway, with an
//! optional bearer token.

use pagefern_render::bundle::Bundle;
use pagefern_render::engine::{Engine, Env, MAX_INPUT, is_error, parse_date};
use pagefern_render::fonts::SystemFonts;
use pagefern_render::loader::{Cache, Policy};
use pagefern_render::{diag_line, diags_json, schema};
use pe_template::Diag;
use serde_json::{Value as J, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};

pub struct Config {
    pub templates: PathBuf,
    pub listen: String,
    pub token: Option<String>,
    pub jobs: usize,
    pub timeout: Duration,
    pub allow_upload: bool,
    pub env: Env,
    pub policy: Arc<Policy>,
    pub system: Option<SystemFonts>,
}

struct State {
    engines: BTreeMap<String, Arc<Engine>>,
    /// Engines for a theme other than a template's own, made when first asked for.
    themed: std::sync::Mutex<BTreeMap<(String, String), Arc<Engine>>>,
    cfg: Config,
    cache: Arc<Cache>,
    m: Metrics,
}

#[derive(Default)]
struct Metrics {
    requests: AtomicU64,
    renders: AtomicU64,
    failed: AtomicU64,
    timeouts: AtomicU64,
    pages: AtomicU64,
    micros: AtomicU64,
}

/// The templates in `dir`: each `.pft` file and each folder holding a
/// `template.json`. Ones that don't load are reported and left out.
pub fn load_all(dir: &Path, system: Option<&SystemFonts>, env: &Env) -> Result<BTreeMap<String, Arc<Engine>>, String> {
    let mut out = BTreeMap::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let is_bundle = p.extension().is_some_and(|e| e == "pft") || p.join("template.json").is_file();
        if !is_bundle {
            continue;
        }
        match Bundle::load(&p).map_err(|e| vec![Diag::new("E-TPL", "", e)]).and_then(|b| Engine::new(b, system, env)) {
            Ok(e) => {
                if out.contains_key(&e.bundle.name) {
                    eprintln!("skipped {}: another template is already called {}", p.display(), e.bundle.name);
                    continue;
                }
                out.insert(e.bundle.name.clone(), Arc::new(e));
            }
            Err(d) => {
                eprintln!("skipped {}:", p.display());
                for x in d.iter().filter(|x| is_error(x)) {
                    eprintln!("  {}", diag_line(x));
                }
            }
        }
    }
    Ok(out)
}

pub fn run(cfg: Config) -> Result<(), String> {
    let engines = load_all(&cfg.templates, cfg.system.as_ref(), &cfg.env)?;
    let server = Server::http(&cfg.listen).map_err(|e| format!("could not listen on {}: {e}", cfg.listen))?;
    eprintln!("pagefern-render {} listening on http://{} with {} template(s): {}", env!("CARGO_PKG_VERSION"), cfg.listen, engines.len(), engines.keys().cloned().collect::<Vec<_>>().join(", "));
    if cfg.token.is_none() && !cfg.listen.starts_with("127.") && !cfg.listen.starts_with("localhost") && !cfg.listen.starts_with("[::1]") {
        eprintln!("warning: listening beyond this machine with no --token; anyone who can reach it can render");
    }
    let jobs = cfg.jobs.max(1);
    let state = Arc::new(State { engines, themed: Default::default(), cfg, cache: Arc::new(Cache::default()), m: Metrics::default() });
    let server = Arc::new(server);
    let mut handles = Vec::new();
    for _ in 0..jobs {
        let (server, state) = (server.clone(), state.clone());
        handles.push(std::thread::spawn(move || {
            while let Ok(req) = server.recv() {
                handle(&state, req);
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    Ok(())
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("plain header")
}

fn json_response(status: u16, body: &J) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(serde_json::to_vec_pretty(body).unwrap_or_default()).with_status_code(status).with_header(header("Content-Type", "application/json"))
}

fn error(status: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json_response(status, &json!({ "error": message }))
}

fn handle(st: &State, mut req: Request) {
    st.m.requests.fetch_add(1, Relaxed);
    let url = req.url().to_owned();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let path = path.to_owned();
    let query: BTreeMap<String, String> = query.split('&').filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned()))).collect();
    let method = req.method().clone();
    if path == "/healthz" {
        let _ = req.respond(Response::from_string("ok\n"));
        return;
    }
    if let Some(token) = &st.cfg.token {
        let ok = req.headers().iter().any(|h| h.field.equiv("Authorization") && h.value.as_str().strip_prefix("Bearer ").is_some_and(|t| constant_eq(t.trim().as_bytes(), token.as_bytes())));
        if !ok {
            let _ = req.respond(error(401, "a bearer token is needed").with_header(header("WWW-Authenticate", "Bearer")));
            return;
        }
    }
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let resp = match (&method, parts.as_slice()) {
        (Method::Get, ["metrics"]) => Response::from_string(metrics(st)).with_header(header("Content-Type", "text/plain; version=0.0.4")),
        (Method::Get, ["v1", "templates"]) => {
            let list: Vec<J> = st.engines.values().map(|e| json!({ "name": e.bundle.name, "description": e.template.description, "samples": e.template.samples.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), "themes": e.template.themes.iter().map(|t| json!({ "name": t.key, "label": t.label })).collect::<Vec<_>>(), "theme": e.template.theme })).collect();
            json_response(200, &json!(list))
        }
        (Method::Get, ["v1", "templates", name, "schema"]) => match st.engines.get(*name) {
            Some(e) => json_response(200, &input_schema(e)),
            None => error(404, "no template by that name"),
        },
        (Method::Post, ["v1", "render" | "validate", rest @ ..]) => {
            let validate = parts[1] == "validate";
            let body = match read_body(&mut req) {
                Ok(b) => b,
                Err(r) => {
                    let _ = req.respond(r);
                    return;
                }
            };
            let (engine, input) = match rest {
                [name] => match st.engines.get(*name) {
                    Some(e) => match query.get("theme").filter(|t| e.template.theme.as_deref() != Some(t.as_str())) {
                        None => (e.clone(), body),
                        Some(t) => match themed(st, name, e, t) {
                            Ok(e) => (e, body),
                            Err(r) => {
                                let _ = req.respond(r);
                                return;
                            }
                        },
                    },
                    None => {
                        let _ = req.respond(error(404, "no template by that name"));
                        return;
                    }
                },
                [] if st.cfg.allow_upload => match uploaded(st, body) {
                    Ok(x) => x,
                    Err(r) => {
                        let _ = req.respond(r);
                        return;
                    }
                },
                [] => {
                    let _ = req.respond(error(403, "uploading a template is off (start the server with --allow-template-upload)"));
                    return;
                }
                _ => {
                    let _ = req.respond(error(404, "not found"));
                    return;
                }
            };
            let mut env = st.cfg.env.clone();
            if let Some(d) = query.get("date") {
                match parse_date(d) {
                    Some(d) => env.date = d,
                    None => {
                        let _ = req.respond(error(400, "date should be YYYY-MM-DD"));
                        return;
                    }
                }
            }
            if query.get("strict").is_some_and(|v| v == "1" || v == "true") {
                env.strict = true;
            }
            render(st, engine, input, env, validate)
        }
        (_, ["v1", ..]) | (_, ["metrics"]) => error(405, "method not allowed"),
        _ => error(404, "not found"),
    };
    let _ = req.respond(resp.with_chunked_threshold(usize::MAX));
}

fn read_body(req: &mut Request) -> Result<J, Response<std::io::Cursor<Vec<u8>>>> {
    if req.body_length().is_some_and(|n| n > MAX_INPUT) {
        return Err(error(413, "the input is larger than 20 MB"));
    }
    let mut buf = Vec::new();
    req.as_reader().take(MAX_INPUT as u64 + 1).read_to_end(&mut buf).map_err(|_| error(400, "the body could not be read"))?;
    if buf.len() > MAX_INPUT {
        return Err(error(413, "the input is larger than 20 MB"));
    }
    serde_json::from_slice(&buf).map_err(|e| error(400, &format!("the body is not JSON: {e}")))
}

/// A request that carries its own template: {"template": {...}, "data": {...}}.
type Reply = Response<std::io::Cursor<Vec<u8>>>;

/// The template in another of its themes (`?theme=`).
fn themed(st: &State, name: &str, e: &Engine, theme: &str) -> Result<Arc<Engine>, Reply> {
    if !e.template.themes.iter().any(|t| t.key == theme) {
        let names: Vec<&str> = e.template.themes.iter().map(|t| t.key.as_str()).collect();
        return Err(error(400, &format!("'{theme}' is not one of this template's themes ({})", if names.is_empty() { "it has none".to_owned() } else { names.join(", ") })));
    }
    let key = (name.to_owned(), theme.to_owned());
    if let Some(x) = st.themed.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return Ok(x.clone());
    }
    let mut env = st.cfg.env.clone();
    env.theme = Some(theme.to_owned());
    let b = Bundle { name: e.bundle.name.clone(), template: e.bundle.template.clone(), files: e.bundle.files.clone() };
    match Engine::new(b, st.cfg.system.as_ref(), &env) {
        Ok(x) => {
            let x = Arc::new(x);
            st.themed.lock().unwrap_or_else(|p| p.into_inner()).insert(key, x.clone());
            Ok(x)
        }
        Err(diags) => Err(json_response(422, &json!({ "errors": diags_json(diags.iter().filter(|d| is_error(d))) }))),
    }
}

fn uploaded(st: &State, body: J) -> Result<(Arc<Engine>, J), Reply> {
    let J::Object(mut m) = body else {
        return Err(error(400, "send {\"template\": {...}, \"data\": {...}}"));
    };
    let (Some(t), Some(d)) = (m.remove("template"), m.remove("data")) else {
        return Err(error(400, "send {\"template\": {...}, \"data\": {...}}"));
    };
    let b = Bundle { name: "uploaded".into(), template: t, files: BTreeMap::new() };
    match Engine::new(b, st.cfg.system.as_ref(), &st.cfg.env) {
        Ok(e) => Ok((Arc::new(e), d)),
        Err(diags) => Err(json_response(422, &json!({ "errors": diags_json(diags.iter().filter(|d| is_error(d))) }))),
    }
}

fn render(st: &State, engine: Arc<Engine>, input: J, env: Env, validate: bool) -> Response<std::io::Cursor<Vec<u8>>> {
    let started = Instant::now();
    let (tx, rx) = mpsc::channel();
    // The render runs on its own thread so a slow one can be answered
    // after the time limit (it then finishes and is thrown away).
    let (policy, cache) = (st.cfg.policy.clone(), st.cache.clone());
    let strict = env.strict;
    std::thread::spawn(move || {
        let r = if validate {
            engine.layout(&input, &env, &policy, &cache).map(|doc| (Vec::new(), doc.pages.len(), doc.warnings))
        } else {
            engine.render(&input, &env, &policy, &cache).map(|r| (r.pdf, r.pages, r.warnings))
        };
        let _ = tx.send(r);
    });
    let result = match rx.recv_timeout(st.cfg.timeout) {
        Ok(r) => r,
        Err(_) => {
            st.m.timeouts.fetch_add(1, Relaxed);
            return error(503, &format!("the render took longer than {} s", st.cfg.timeout.as_secs()));
        }
    };
    st.m.micros.fetch_add(started.elapsed().as_micros() as u64, Relaxed);
    match result {
        Ok((pdf, pages, warnings)) => {
            st.m.renders.fetch_add(1, Relaxed);
            st.m.pages.fetch_add(pages as u64, Relaxed);
            if validate {
                return json_response(200, &json!({ "ok": true, "pages": pages, "errors": [], "warnings": diags_json(warnings.iter()) }));
            }
            let mut w = serde_json::to_string(&diags_json(warnings.iter())).unwrap_or_default();
            if w.len() > 4000 {
                w = "[]".into();
            }
            Response::from_data(pdf)
                .with_header(header("Content-Type", "application/pdf"))
                .with_header(header("X-Pagefern-Pages", &pages.to_string()))
                .with_header(header("X-Pagefern-Warnings", &warnings.len().to_string()))
                .with_header(header("X-Pagefern-Warning-List", &ascii(&w)))
                .with_chunked_threshold(usize::MAX)
        }
        Err(diags) => {
            st.m.failed.fetch_add(1, Relaxed);
            let (errors, warnings): (Vec<&Diag>, Vec<&Diag>) = diags.iter().partition(|d| strict || is_error(d));
            json_response(422, &json!({ "ok": false, "errors": diags_json(errors.into_iter()), "warnings": diags_json(warnings.into_iter()) }))
        }
    }
}

/// Header values must be ASCII: other letters become \u escapes.
fn ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() && !c.is_ascii_control() {
            out.push(c);
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

fn input_schema(e: &Engine) -> J {
    let samples: Vec<J> = e.template.samples.iter().filter_map(|(_, f)| e.read_json(f).ok()).collect();
    schema::input_schema(e.template.data_schema.as_ref(), &samples).0
}

fn metrics(st: &State) -> String {
    let m = &st.m;
    format!(
        "# HELP pagefern_requests_total HTTP requests received.\n# TYPE pagefern_requests_total counter\npagefern_requests_total {}\n\
# HELP pagefern_renders_total Renders and validations that finished.\n# TYPE pagefern_renders_total counter\npagefern_renders_total {}\n\
# HELP pagefern_render_failures_total Renders stopped by errors.\n# TYPE pagefern_render_failures_total counter\npagefern_render_failures_total {}\n\
# HELP pagefern_render_timeouts_total Renders answered after the time limit.\n# TYPE pagefern_render_timeouts_total counter\npagefern_render_timeouts_total {}\n\
# HELP pagefern_pages_total Pages rendered.\n# TYPE pagefern_pages_total counter\npagefern_pages_total {}\n\
# HELP pagefern_render_seconds_total Time spent rendering.\n# TYPE pagefern_render_seconds_total counter\npagefern_render_seconds_total {:.6}\n\
# HELP pagefern_templates Templates loaded.\n# TYPE pagefern_templates gauge\npagefern_templates {}\n",
        m.requests.load(Relaxed),
        m.renders.load(Relaxed),
        m.failed.load(Relaxed),
        m.timeouts.load(Relaxed),
        m.pages.load(Relaxed),
        m.micros.load(Relaxed) as f64 / 1e6,
        st.engines.len()
    )
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
