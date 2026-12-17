//! The binary, driven as a user would: the samples as golden tests,
//! packing, batches, exit codes and the HTTP server.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pagefern-render"));
    c.env_remove("SOURCE_DATE_EPOCH").env_remove("PAGEFERN_RENDER_TOKEN").env_remove("PAGEFERN_SIGN_PASSWORD");
    c
}

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples")
}

fn sample(name: &str) -> PathBuf {
    samples().join(name)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pagefern-render-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(c: &mut Command) -> Output {
    let o = c.output().unwrap();
    eprintln!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    o
}

#[test]
fn every_sample_passes_the_test_command() {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(samples()).unwrap().map(|e| e.unwrap().path()).collect();
    dirs.sort();
    assert_eq!(dirs.len(), 13);
    let o = run(bin().arg("test").args(&dirs));
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("18 passed, 0 failed"), "{out}");
    assert!(out.contains("08-totals/input.json: 1 page, 0 warnings, 9 expected values match"), "{out}");
    assert!(out.contains("10-invoice/input.json: 3 pages"), "{out}");
}

#[test]
fn pack_render_and_stdout_agree() {
    let d = tmp("pack");
    let pft = d.join("invoice.pft");
    assert!(run(bin().arg("pack").arg(sample("10-invoice")).arg("-o").arg(&pft)).status.success());
    let again = d.join("again.pft");
    assert!(run(bin().arg("pack").arg(sample("10-invoice")).arg("-o").arg(&again)).status.success());
    assert_eq!(std::fs::read(&pft).unwrap(), std::fs::read(&again).unwrap(), "packing is repeatable");

    let a = d.join("a.pdf");
    assert!(run(bin().args(["render"]).arg(&pft).args(["--sample", "one_page_paid", "--date", "2026-12-16", "-o"]).arg(&a)).status.success());
    let mut child = bin().arg("render").arg(sample("10-invoice")).args(["--data", "-", "-o", "-", "--date", "2026-12-16"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&std::fs::read(sample("10-invoice/input-short.json")).unwrap()).unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success());
    assert_eq!(std::fs::read(&a).unwrap(), o.stdout, "the folder and the .pft render the same bytes");

    let other = d.join("b.pdf");
    assert!(run(bin().arg("render").arg(&pft).args(["--sample", "one_page_paid", "--date", "2026-12-17", "-o"]).arg(&other)).status.success());
    assert_ne!(std::fs::read(&a).unwrap(), std::fs::read(&other).unwrap(), "the date is part of the output");
}

#[test]
fn exit_codes() {
    let d = tmp("codes");
    let bad = d.join("bad.json");
    std::fs::write(&bad, r#"{"invoice": {}}"#).unwrap();
    let o = run(bin().arg("validate").arg(sample("10-invoice")).arg("--data").arg(&bad).args(["--format", "json"]));
    assert_eq!(o.status.code(), Some(2));
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(j["ok"], false);
    assert!(j["errors"].as_array().unwrap().iter().any(|e| e["path"] == "lines"));
    assert_eq!(run(bin().arg("validate").arg(sample("07-conditional"))).status.code(), Some(0));
    assert_eq!(run(bin().arg("render").arg(sample("10-invoice")).arg("--data").arg(&bad).arg("-o").arg(d.join("x.pdf"))).status.code(), Some(2));
    assert!(!d.join("x.pdf").exists());
    assert_eq!(run(bin().arg("nonsense")).status.code(), Some(2));
    assert_eq!(run(bin().args(["render", "x.pft", "--bogus", "1"])).status.code(), Some(2));
}

#[test]
fn batch_names_and_merges() {
    let d = tmp("batch");
    let mut input: serde_json::Value = serde_json::from_slice(&std::fs::read(sample("10-invoice/input-short.json")).unwrap()).unwrap();
    let mut lines = String::new();
    for n in ["A/1", "A/2", "A/2"] {
        input["invoice"]["number"] = n.into();
        lines += &format!("{input}\n");
    }
    lines += "{oops\n";
    std::fs::write(d.join("in.jsonl"), lines).unwrap();
    let o = run(bin().arg("batch").arg(sample("10-invoice")).arg("--data").arg(d.join("in.jsonl")).arg("--out-dir").arg(d.join("out")).args(["--name", "{{ invoice.number }}", "--jobs", "2", "--merge"]).arg(d.join("all.pdf")));
    assert_eq!(o.status.code(), Some(2), "one line is not JSON");
    let mut names: Vec<String> = std::fs::read_dir(d.join("out")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["A_1.pdf", "A_2-2.pdf", "A_2.pdf"]);
    let all = std::fs::read(d.join("all.pdf")).unwrap();
    assert!(all.starts_with(b"%PDF-1.7"));
    assert!(String::from_utf8_lossy(&o.stderr).contains("rendered 3 of 4 (3 pages), 1 failed"));
}

#[test]
fn schema_and_sample() {
    let o = run(bin().arg("schema").arg(sample("01-text-field")));
    assert!(o.status.success());
    let s: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(s["type"], "object");
    let o = run(bin().arg("sample").arg(sample("10-invoice")));
    let k: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(k["lines"].is_array());
}

#[test]
fn pictures_by_url_need_an_allowed_host() {
    // Sample 05 has a picture by URL. Without --allow-net it shows its
    // placeholder and the render still works.
    let d = tmp("net");
    assert!(run(bin().arg("render").arg(sample("05-image")).arg("-o").arg(d.join("a.pdf"))).status.success());
}

fn http(port: u16, req: &str, body: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).unwrap();
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&buf[..split]).to_string();
    let mut lines = head.lines();
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned())).collect();
    (status, headers, buf[split + 4..].to_vec())
}

fn post(port: u16, path: &str, token: Option<&str>, body: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    http(port, &format!("POST {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()), body)
}

fn get(port: u16, path: &str, token: Option<&str>) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    http(port, &format!("GET {path} HTTP/1.1\r\nHost: x\r\n{auth}Connection: close\r\n\r\n"), b"")
}

struct Kill(std::process::Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn server_renders_validates_and_guards() {
    let d = tmp("serve");
    let tpl = d.join("templates");
    std::fs::create_dir_all(&tpl).unwrap();
    assert!(run(bin().arg("pack").arg(sample("08-totals")).arg("-o").arg(tpl.join("totals.pft"))).status.success());
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let _server = Kill(bin().args(["serve", "--templates"]).arg(&tpl).args(["--listen", &format!("127.0.0.1:{port}"), "--token", "t0ken", "--jobs", "2", "--date", "2026-12-16"]).stderr(Stdio::null()).spawn().unwrap());
    let mut up = false;
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            up = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(up, "the server started");
    let t = Some("t0ken");
    assert_eq!(get(port, "/healthz", None).0, 200);
    assert_eq!(get(port, "/v1/templates", None).0, 401);
    assert_eq!(get(port, "/v1/templates", Some("wrong")).0, 401);
    let (s, _, b) = get(port, "/v1/templates", t);
    assert_eq!(s, 200);
    assert!(String::from_utf8_lossy(&b).contains("\"totals\""));

    let input = std::fs::read(sample("08-totals/input.json")).unwrap();
    let (s, h, pdf) = post(port, "/v1/render/totals", t, &input);
    assert_eq!(s, 200);
    assert!(pdf.starts_with(b"%PDF-1.7"));
    assert!(h.iter().any(|(k, v)| k == "x-pagefern-pages" && v == "1"));
    let (_, _, again) = post(port, "/v1/render/totals", t, &input);
    assert!(pdf == again, "the same request gives the same bytes: {} vs {} bytes, {:?}", pdf.len(), again.len(), String::from_utf8_lossy(&again[..again.len().min(200)]));

    let (s, _, b) = post(port, "/v1/render/totals", t, b"[1, 2]");
    assert_eq!(s, 422);
    let j: serde_json::Value = serde_json::from_slice(&b).unwrap();
    assert!(!j["errors"].as_array().unwrap().is_empty());
    let (s, _, b) = post(port, "/v1/validate/totals", t, &input);
    assert_eq!(s, 200);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&b).unwrap()["ok"], true);
    assert_eq!(post(port, "/v1/render/none", t, &input).0, 404);
    assert_eq!(post(port, "/v1/render/totals", t, b"not json").0, 400);
    assert_eq!(post(port, "/v1/render", t, b"{}").0, 403);
    assert_eq!(get(port, "/v1/templates/totals/schema", t).0, 200);
    let (_, _, m) = get(port, "/metrics", t);
    assert!(String::from_utf8_lossy(&m).contains("pagefern_renders_total 3"));
}

#[test]
fn signs_into_the_template_field_or_invisibly() {
    let d = tmp("sign");
    let certs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../pe-sign/tests/data");
    let out = d.join("grn.pdf");
    let o = run(bin().arg("render").arg(sample("12-signatures")).arg("--sign").arg(certs.join("rsa.p12")).env("PAGEFERN_SIGN_PASSWORD", "pagefern-test").arg("-o").arg(&out));
    assert!(o.status.success());
    let sigs = pe_sign::verify(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(sigs.len(), 1, "only the first field is signed");
    assert_eq!(sigs[0].field, "Quality");
    assert_eq!(sigs[0].status, pe_sign::Status::Intact);
    assert_eq!(sigs[0].reason.as_deref(), Some("Quality check of GRN GRN-2026-0412"));
    let doc = lopdf::Document::load_mem(&std::fs::read(&out).unwrap()).unwrap();
    let form = doc.catalog().unwrap().get(b"AcroForm").unwrap();
    let form = match form.as_reference() {
        Ok(r) => doc.get_dictionary(r).unwrap(),
        Err(_) => form.as_dict().unwrap(),
    };
    assert_eq!(form.get(b"Fields").unwrap().as_array().unwrap().len(), 2, "the stores field is still there, empty");

    // A password file, a field by name and a PEM key.
    let pw = d.join("pw.txt");
    std::fs::write(&pw, "pagefern-test\n").unwrap();
    let stores = d.join("stores.pdf");
    assert!(run(bin().arg("render").arg(sample("12-signatures")).arg("--sign").arg(certs.join("rsa.p12")).arg("--sign-password-file").arg(&pw).args(["--sign-field", "Stores", "-o"]).arg(&stores)).status.success());
    assert_eq!(pe_sign::verify(&std::fs::read(&stores).unwrap()).unwrap()[0].field, "Stores");
    let plain = d.join("plain.pdf");
    assert!(run(bin().arg("render").arg(sample("01-text-field")).arg("--sign").arg(certs.join("ec256.pem")).args(["--sign-reason", "Issued", "-o"]).arg(&plain)).status.success());
    let s = pe_sign::verify(&std::fs::read(&plain).unwrap()).unwrap();
    assert_eq!((&s[0].status, s[0].page, s[0].reason.as_deref()), (&pe_sign::Status::Intact, None, Some("Issued")));

    // Mistakes stop the render.
    assert_eq!(run(bin().arg("render").arg(sample("12-signatures")).arg("--sign").arg(certs.join("ec256.pem")).args(["--sign-field", "Nope", "-o"]).arg(d.join("x.pdf"))).status.code(), Some(2));
    assert_eq!(run(bin().arg("render").arg(sample("12-signatures")).arg("--sign").arg(certs.join("rsa.p12")).env_remove("PAGEFERN_SIGN_PASSWORD").arg("-o").arg(d.join("x.pdf"))).status.code(), Some(2));
    assert_eq!(run(bin().arg("render").arg(sample("12-signatures")).args(["--sign-field", "Stores", "-o"]).arg(d.join("x.pdf"))).status.code(), Some(2));
    assert!(!d.join("x.pdf").exists());
}
