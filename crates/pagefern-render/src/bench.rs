//! `pagefern-render bench`: how long templates take to render.
//!
//! Each template's input is rendered once to warm up, then `--runs` times
//! in a row, timing the layout (binding the data, breaking pages) and the
//! PDF writing apart. With `--jobs N`, the same renders then run on N
//! threads at once to show the throughput a server would get.

use pagefern_render::engine::{Engine, Env, repeat_lists};
use pagefern_render::loader::{Cache, Policy};
use serde_json::{Value as J, json};
use std::time::{Duration, Instant};

/// The timings of one template and input.
pub struct Report {
    pub label: String,
    pub pages: usize,
    pub bytes: usize,
    pub layout: Stats,
    pub write: Stats,
    pub total: Stats,
    /// Renders a second on `jobs` threads, when more than one.
    pub throughput: Option<(usize, f64)>,
}

/// The spread of a set of timings.
pub struct Stats {
    pub min: Duration,
    pub median: Duration,
    pub p95: Duration,
}

impl Stats {
    fn of(mut t: Vec<Duration>) -> Stats {
        t.sort();
        let at = |q: f64| t[((t.len() - 1) as f64 * q).round() as usize];
        Stats { min: t[0], median: at(0.5), p95: at(0.95) }
    }

    fn json(&self) -> J {
        json!({ "min_ms": ms(self.min), "median_ms": ms(self.median), "p95_ms": ms(self.p95) })
    }
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 1e5).round() / 100.0
}

/// Times `runs` renders of `input` (lists repeated `scale` times).
/// How many times to grow the lists, render, and render side by side.
#[derive(Clone, Copy)]
pub struct Plan {
    pub scale: usize,
    pub runs: usize,
    pub jobs: usize,
}

pub fn run(e: &Engine, label: String, input: &J, plan: &Plan, env: &Env, policy: &Policy) -> Result<Report, String> {
    let Plan { scale, runs, jobs } = *plan;
    let input = if scale > 1 { repeat_lists(input, scale) } else { input.clone() };
    let cache = Cache::default();
    let fail = |d: Vec<pe_template::Diag>| d.iter().map(pagefern_render::diag_line).collect::<Vec<_>>().join("; ");
    // Warm up: pictures are read into the cache and the code paged in.
    let doc = e.layout(&input, env, policy, &cache).map_err(fail)?;
    let pdf = e.write(&doc, env).map_err(fail)?;
    let (pages, bytes) = (doc.pages.len(), pdf.len());
    let (mut layout, mut write, mut total) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..runs.max(1) {
        let t0 = Instant::now();
        let doc = e.layout(&input, env, policy, &cache).map_err(fail)?;
        let t1 = Instant::now();
        let pdf = e.write(&doc, env).map_err(fail)?;
        let t2 = Instant::now();
        std::hint::black_box(pdf);
        layout.push(t1 - t0);
        write.push(t2 - t1);
        total.push(t2 - t0);
    }
    let throughput = if jobs > 1 {
        let each = runs.max(1);
        let start = Instant::now();
        let failed = std::thread::scope(|s| {
            let handles: Vec<_> = (0..jobs)
                .map(|_| {
                    s.spawn(|| {
                        for _ in 0..each {
                            if e.render(&input, env, policy, &cache).is_err() {
                                return true;
                            }
                        }
                        false
                    })
                })
                .collect();
            handles.into_iter().any(|h| h.join().unwrap_or(true))
        });
        if failed {
            return Err(format!("{label}: a render failed on another thread"));
        }
        Some((jobs, (jobs * each) as f64 / start.elapsed().as_secs_f64()))
    } else {
        None
    };
    Ok(Report { label, pages, bytes, layout: Stats::of(layout), write: Stats::of(write), total: Stats::of(total), throughput })
}

/// One line of the text report.
pub fn line(r: &Report) -> String {
    let mut s = format!(
        "{}: {} page{}, {} KB; layout {:.2} ms, write {:.2} ms, total {:.2} ms (p95 {:.2}, min {:.2}); {:.0} renders/s",
        r.label,
        r.pages,
        if r.pages == 1 { "" } else { "s" },
        r.bytes.div_ceil(1024),
        ms(r.layout.median),
        ms(r.write.median),
        ms(r.total.median),
        ms(r.total.p95),
        ms(r.total.min),
        1.0 / r.total.median.as_secs_f64().max(1e-9),
    );
    if let Some((jobs, rate)) = r.throughput {
        s.push_str(&format!(", {rate:.0} renders/s on {jobs} threads ({:.0} pages/s)", rate * r.pages as f64));
    }
    s
}

pub fn to_json(r: &Report) -> J {
    let mut o = json!({
        "label": r.label,
        "pages": r.pages,
        "bytes": r.bytes,
        "layout": r.layout.json(),
        "write": r.write.json(),
        "total": r.total.json(),
    });
    if let Some((jobs, rate)) = r.throughput {
        o["threads"] = json!(jobs);
        o["renders_per_second"] = json!((rate * 10.0).round() / 10.0);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_pick_the_middle_and_the_tail() {
        let t: Vec<Duration> = (1..=100).rev().map(Duration::from_millis).collect();
        let s = Stats::of(t);
        assert_eq!(s.min, Duration::from_millis(1));
        assert_eq!(s.median, Duration::from_millis(51));
        assert_eq!(s.p95, Duration::from_millis(95));
    }
}
