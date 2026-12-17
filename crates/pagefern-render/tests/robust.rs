//! Robustness: the samples with their input and template broken in many
//! small ways. A server takes both from clients, so whatever comes in, a
//! render must end with a PDF or with problems, never a panic or a hang.
//!
//! The changes come from a fixed seed, so a failure repeats. Each failure
//! prints the sample, the round and what was changed. More rounds:
//! `PAGEFERN_ROBUST_ROUNDS=2000 cargo test --release -p pagefern-render --test robust`;
//! another seed: `PAGEFERN_ROBUST_SEED=7`.

use pagefern_render::bundle::Bundle;
use pagefern_render::engine::{Engine, Env};
use pagefern_render::loader::{Cache, Policy};
use serde_json::{Value as J, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// xorshift64*: small, fast and the same everywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Every place in a value, as a path of keys and indexes.
fn places(v: &J, at: &mut Vec<Vec<J>>, path: &mut Vec<J>) {
    at.push(path.clone());
    match v {
        J::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                path.push(json!(i));
                places(x, at, path);
                path.pop();
            }
        }
        J::Object(m) => {
            for (k, x) in m {
                path.push(json!(k));
                places(x, at, path);
                path.pop();
            }
        }
        _ => {}
    }
}

fn at_mut<'a>(v: &'a mut J, path: &[J]) -> Option<&'a mut J> {
    let mut cur = v;
    for p in path {
        cur = match p {
            J::Number(n) => cur.get_mut(n.as_u64()? as usize)?,
            J::String(k) => cur.get_mut(k.as_str())?,
            _ => return None,
        };
    }
    Some(cur)
}

/// A value that tends to break code: odd numbers, long or odd text,
/// expressions, deep nesting, long lists.
fn odd(r: &mut Rng) -> J {
    match r.below(18) {
        0 => J::Null,
        1 => json!(true),
        2 => json!(0),
        3 => json!(-1),
        4 => json!(1e308),
        5 => json!(-1e-9),
        6 => json!(u64::MAX),
        7 => json!(""),
        8 => json!("x".repeat(5000)),
        9 => json!("₹१२३ தமிழ் العربية 😀\u{200d}\u{0}"),
        10 => json!("{{ a.b.c | currency }} {{ 1 / 0 }}"),
        11 => json!("not-a-date"),
        12 => json!("99999999999999999999.999999"),
        13 => json!([]),
        14 => json!({}),
        15 => {
            let mut v = json!(1);
            for _ in 0..100 {
                v = json!([v]);
            }
            v
        }
        16 => J::Array((0..2000).map(|i| json!(i)).collect()),
        _ => json!({ "type": "table", "each": "x", "columns": [] }),
    }
}

/// Changes `v` in one random place, and says what it did.
fn mutate(v: &mut J, r: &mut Rng) -> String {
    let mut all = Vec::new();
    places(v, &mut all, &mut Vec::new());
    let path = all[r.below(all.len())].clone();
    let shown = path.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".");
    let Some(node) = at_mut(v, &path) else { return String::new() };
    match r.below(5) {
        0 | 1 => {
            let o = odd(r);
            let d = format!("{shown} = {}", truncate(&o));
            *node = o;
            d
        }
        2 => match node {
            J::Object(m) if !m.is_empty() => {
                let k = m.keys().nth(r.below(m.len())).cloned().unwrap_or_default();
                m.remove(&k);
                format!("{shown}: removed {k}")
            }
            J::Array(a) if !a.is_empty() => {
                let i = r.below(a.len());
                a.remove(i);
                format!("{shown}: removed [{i}]")
            }
            _ => {
                *node = J::Null;
                format!("{shown} = null")
            }
        },
        3 => match node {
            J::Array(a) if !a.is_empty() => {
                let x = a[r.below(a.len())].clone();
                let n = 1 + r.below(60);
                a.extend(std::iter::repeat_n(x, n));
                format!("{shown}: one item repeated {n} more times")
            }
            J::Object(m) => {
                m.insert("type".into(), json!(["text", "table", "row", "group", "if", "repeat", "image", "qr", "summary", "list", "page_break", "barcode", "signature", "grid"][r.below(14)]));
                format!("{shown}: type changed")
            }
            _ => {
                let o = odd(r);
                let d = format!("{shown} = {}", truncate(&o));
                *node = o;
                d
            }
        },
        _ => {
            // A number made larger, smaller or negative.
            let n = node.as_f64().unwrap_or(1.0);
            let x = [n * 1000.0, -n, n / 1e6, 0.0][r.below(4)];
            *node = serde_json::Number::from_f64(x).map(J::Number).unwrap_or(J::Null);
            format!("{shown} = {x}")
        }
    }
}

fn truncate(v: &J) -> String {
    let s = v.to_string();
    if s.chars().count() > 40 { format!("{}…", s.chars().take(40).collect::<String>()) } else { s }
}

fn samples() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples");
    let mut d: Vec<PathBuf> = std::fs::read_dir(root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.join("template.json").exists()).collect();
    d.sort();
    d
}

fn env() -> Env {
    // Limits a server would set, so a broken input can't run for long.
    Env { date: "2026-12-16".into(), max_steps: 2_000_000, max_pages: 40, ..Env::default() }
}

/// Renders on a thread with a server worker's stack, with a time limit.
/// `Ok` says whether the render gave a PDF; `Err` holds what went wrong:
/// a panic or a hang.
fn render_guarded(bundle: Bundle, input: J) -> Result<bool, String> {
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let env = env();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Engine::new(bundle, None, &env).is_ok_and(|e| e.render(&input, &env, &Policy::default(), &Cache::default()).is_ok())
            }));
            let _ = tx.send(r.map_err(|p| p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
        })
        .unwrap();
    match rx.recv_timeout(Duration::from_secs(if cfg!(debug_assertions) { 60 } else { 10 })) {
        Ok(Ok(made)) => {
            let _ = handle.join();
            Ok(made)
        }
        Ok(Err(msg)) => Err(format!("panicked: {msg}")),
        Err(mpsc::RecvTimeoutError::Timeout) => Err("did not finish in time".into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("the render thread died".into()),
    }
}

fn rounds() -> usize {
    std::env::var("PAGEFERN_ROBUST_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 12 } else { 120 })
}

fn seed() -> u64 {
    std::env::var("PAGEFERN_ROBUST_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

fn check(broken_template: bool) {
    let mut failures = Vec::new();
    let (mut made, mut refused) = (0, 0);
    for dir in samples() {
        let base = Bundle::load(&dir).unwrap();
        let engine = Engine::new(Bundle { name: base.name.clone(), template: base.template.clone(), files: base.files.clone() }, None, &env()).unwrap();
        let (_, file) = engine.template.samples.first().cloned().unwrap();
        let input = engine.read_json(&file).unwrap();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut r = Rng(seed().wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ name.len() as u64 ^ (broken_template as u64) << 40 | 1);
        for round in 0..rounds() {
            let (mut tpl, mut data) = (base.template.clone(), input.clone());
            // One to three changes a round.
            let mut what = Vec::new();
            for _ in 0..1 + r.below(3) {
                what.push(if broken_template { mutate(&mut tpl, &mut r) } else { mutate(&mut data, &mut r) });
            }
            let bundle = Bundle { name: base.name.clone(), template: tpl, files: base.files.clone() };
            match render_guarded(bundle, data) {
                Ok(true) => made += 1,
                Ok(false) => refused += 1,
                Err(e) => failures.push(format!("{name} round {round} ({}): {e}", what.join("; "))),
            }
            if failures.len() >= 20 {
                break;
            }
        }
    }
    eprintln!("{made} renders made a PDF, {refused} stopped with problems, {} failed", failures.len());
    assert!(failures.is_empty(), "{} broken {} made the engine fail:\n{}", failures.len(), if broken_template { "templates" } else { "inputs" }, failures.join("\n"));
}

#[test]
fn broken_inputs_never_panic_or_hang() {
    check(false);
}

#[test]
fn broken_templates_never_panic_or_hang() {
    check(true);
}

#[test]
fn the_changes_repeat_for_a_seed() {
    let v = json!({ "a": [1, 2, { "b": "c" }], "d": { "e": 5 } });
    let run = |seed| {
        let mut r = Rng(seed);
        let mut x = v.clone();
        (0..5).map(|_| mutate(&mut x, &mut r)).collect::<Vec<_>>()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}
