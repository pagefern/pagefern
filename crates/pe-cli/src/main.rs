//! `pe-cli`: headless access to the rendering path.
//!
//! ```text
//! pe-cli info   <file.pdf> [--password PW]
//! pe-cli render <file.pdf> [--pages 1,3-5] [--dpi 150] [--out DIR] [--password PW]
//! pe-cli text   <file.pdf> --page N
//! pe-cli search <file.pdf> <query> [--case]
//! pe-cli sample <out.pdf> [--pages N] [--form | --paragraph | --scan]
//! pe-cli fields <file.pdf>
//! pe-cli paragraphs <file.pdf> [--page N]
//! pe-cli edit   <in.pdf> <out.pdf> [--highlight TEXT] [--note PAGE:TEXT] [--rotate PAGE]
//!               [--delete PAGE] [--fill NAME=VALUE] [--replace OLD=>NEW]
//!               [--paragraph OLD=>NEW] [--add-text PAGE:X,Y:TEXT] [--font NAME] [--text-size PT] [--text-color RRGGBB]
//!               [--copy-area PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]]
//!               [--cover PAGE:SHAPE:X,Y,W,H:FX,FY[,FW,FH][+FX,FY,FW,FH...]]
//!               [--add-image PAGE:X,Y,W[,H]:FILE] [--sign-text PAGE:X,Y,H:FONTFILE:NAME]
//!               [--sign-ink PAGE:X,Y,W,H:U V,U V;U V,...]
//!               [--line|--arrow PAGE:X1,Y1,X2,Y2] [--rect|--oval PAGE:X,Y,W,H]
//!               [--pen PAGE:X Y,X Y,...] [--ink-color RRGGBB] [--line-width PT]
//!               [--fill-color RRGGBB] [--dashed]
//!               [--stamp PAGE:X,Y,H:WORDS|check|cross|dot] [--stamp-color RRGGBB]
//!               [--stamp-detail TEXT]
//!               [--smooth PT] [--full]
//! pe-cli sign   <in.pdf> <out.pdf> --p12 FILE [--reason TEXT] [--location TEXT]
//!               [--contact TEXT] [--visible PAGE[:CORNER] | --visible PAGE:X0,Y0,X1,Y1]
//! pe-cli verify <file.pdf>
//! pe-cli compress <in.pdf> <out.pdf> [--preset high|balanced|small] [--colour auto|keep|grey|bw]
//!               [--dpi N] [--quality Q]
//! pe-cli ocr    <in.pdf> <out.pdf> [--pages 1,3-5] [--force] [--full]
//! pe-cli redact <in.pdf> <out.pdf> [--find TEXT]... [--area PAGE:X,Y,W,H]... [--white]
//!               [--remove details,attachments,scripts]
//! pe-cli terms
//! ```
//!
//! Using pe-cli means agreeing to the Pagefern Terms of Use (TERMS.md);
//! `terms` prints them, and the first run prints a short notice about them.
//! pe-cli sends no usage counts and makes no network connections.
//!
//! `sign` adds a certificate signature (PAdES, `ETSI.CAdES.detached`) with
//! the key and certificates in a PKCS#12 file, as an incremental update.
//! The password comes from `$PE_P12_PASSWORD`, or is asked for. `--visible`
//! shows a box with the signer's name, date and reason on PAGE (1-based),
//! in a CORNER (`bottom-right`, the default, `bottom-left`, `top-right`,
//! `top-left`) or at a rectangle in PDF points from the bottom-left.
//! `verify` checks every signature and exits with 1 when one is broken or
//! the signed bytes were changed.
//!
//! `compress` (also `shrink`) makes a scanned file smaller: pictures are resampled to the
//! preset's resolution where they are shown (300, 200 or 150 dpi) and stored
//! as JPEG, or as CCITT Group 4 when they are black and white. `--colour`
//! `auto` turns pictures with no real colour grey, `bw` makes page scans
//! black and white (best for typed text). `--dpi` and `--quality` (1-100)
//! change the preset's numbers. When nothing gets smaller, OUT is not
//! written. Signatures in the file don't hold after it.
//!
//! `ocr` reads the words in scanned pages, offline, and adds them as
//! invisible text over the picture, so the file can be searched, selected
//! and copied while it looks the same. Pages that already have text are
//! skipped unless `--force` is given. It saves like `edit`.
//!
//! `redact` blacks out, for good, every place TEXT appears (`--find`, as
//! often as needed, not case-sensitive) and the areas given (`--area`, in
//! points from the top-left of the page as shown). Under each area the
//! letters, even invisible ones, picture pixels, drawings wholly inside and
//! annotations touching it are removed, then a black box (white with
//! `--white`) is drawn. `--remove` also takes out the document's details
//! (title, author, XML metadata), attached files and scripts. OUT is always
//! written in full, without objects nothing uses.
//!
//! `edit` applies the changes in the order given and saves incrementally
//! (the input's bytes, then the changes), or as a fresh file with `--full`.
//! `--fill` takes text for text fields, `on` or `off` for check boxes, the
//! option's label for combo and list boxes, and the button's number (1, 2,
//! ...) for a radio group. `--replace` changes the first piece of text that
//! contains OLD, keeping its font; it warns when the file's copy of the font
//! lacks some of the new letters. `--paragraph` does the same for the first
//! paragraph containing OLD and rewraps it to its width (`\n` breaks a line).
//!
//! Positions are in points from the page's top-left corner, as the page is
//! shown. `--add-text` writes 12 pt Helvetica, black, with X,Y the top-left
//! of the first line; `--text-size` and `--text-color` change that, and
//! `--font` sets it in an installed font (by name; `fonts` lists them).
//! Text with letters Helvetica lacks (Hindi, Malayalam, Tamil, Arabic,
//! Chinese and any other script) is set in an installed font that has them,
//! shaped for its script, with the font embedded and the words searchable. `--copy-area` copies the rectangle X,Y,W,H in SHAPE
//! (`rect`, `round` or `oval`) to DX,DY, at the size DW,DH if given.
//! `--cover` hides the rectangle in SHAPE under clean background taken from
//! the patch at FX,FY (the area's size, or FW,FH). A patch smaller than
//! the area repeats to fill it; give more patches, joined by `+`, to mix
//! them. `--smooth` softens the edge and the seams between repeats (points,
//! 1 by default). It also removes what it hides:
//! letters under it leave the page and pixels of pictures under it are
//! painted over, so the covered text can't be found or copied. A file with
//! covered content is always saved in full, so the old bytes don't keep it.
//! `--add-image` places a PNG or JPEG picture at X,Y, W points wide (and H
//! high, or in proportion). `--sign-text` writes NAME in a handwriting font
//! file as dark blue outlines H points high; `--sign-ink` draws strokes
//! (points as fractions of the box, strokes split by `;`) as a pen would.
//! `--line`, `--arrow`, `--rect`, `--oval` and `--pen` draw into the page in
//! `--ink-color` (blue by default), `--line-width` points thick; boxes and
//! ovals are filled with `--fill-color` when given. `--stamp` puts a stamp
//! H points high with its top-left corner at X,Y: words such as APPROVED or
//! PAID (in their usual colour, or `--stamp-color`, with an optional
//! `--stamp-detail` second line), or a check mark, cross or dot.
//!
//! `fonts` lists the fonts on this computer and the scripts each writes;
//! `fonts TEXT` only those that can write TEXT.
//!
//! `sample --scan` writes a page that is one greyscale picture with
//! invisible text over it, like a scanned page after OCR.

use anyhow::{bail, Context, Result};
use pe_render::{testpdf, AreaShape, DocId, EditOp, FieldKind, FieldValue, MarkupKind, PageRect, RenderService, SaveMode, StdFont};
use std::path::PathBuf;
use std::time::Instant;

fn usage() -> ! {
    eprintln!(
        "usage:\n  pe-cli info   <file.pdf> [--password PW]\n  pe-cli render <file.pdf> [--pages 1,3-5] [--dpi 150] [--out DIR] [--password PW]\n  pe-cli text   <file.pdf> --page N\n  pe-cli search <file.pdf> <query> [--case]\n  pe-cli sample <out.pdf> [--pages N] [--form | --paragraph | --scan]\n  pe-cli fields <file.pdf>\n  pe-cli paragraphs <file.pdf> [--page N]\n  pe-cli edit   <in.pdf> <out.pdf> [--highlight TEXT] [--note PAGE:TEXT] [--rotate PAGE] [--delete PAGE] [--fill NAME=VALUE] [--replace OLD=>NEW] [--paragraph OLD=>NEW] [--add-text PAGE:X,Y:TEXT] [--font NAME] [--text-size PT] [--text-color RRGGBB] [--copy-area PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]] [--cover PAGE:SHAPE:X,Y,W,H:FX,FY[,FW,FH][+FX,FY,FW,FH...]] [--add-image PAGE:X,Y,W[,H]:FILE] [--sign-text PAGE:X,Y,H:FONTFILE:NAME] [--sign-ink PAGE:X,Y,W,H:U V,U V;...] [--line|--arrow PAGE:X1,Y1,X2,Y2] [--rect|--oval PAGE:X,Y,W,H] [--pen PAGE:X Y,X Y,...] [--ink-color RRGGBB] [--line-width PT] [--fill-color RRGGBB] [--dashed] [--stamp PAGE:X,Y,H:WORDS|check|cross|dot] [--stamp-color RRGGBB] [--stamp-detail TEXT] [--smooth PT] [--full]\n  pe-cli sign   <in.pdf> <out.pdf> --p12 FILE [--reason TEXT] [--location TEXT] [--contact TEXT] [--visible PAGE[:CORNER] | PAGE:X0,Y0,X1,Y1]\n  pe-cli verify <file.pdf>\n  pe-cli compress <in.pdf> <out.pdf> [--preset high|balanced|small] [--colour auto|keep|grey|bw] [--dpi N] [--quality Q]\n  pe-cli ocr    <in.pdf> <out.pdf> [--pages 1,3-5] [--force] [--full]\n  pe-cli redact <in.pdf> <out.pdf> [--find TEXT]... [--area PAGE:X,Y,W,H]... [--white] [--remove details,attachments,scripts]\n  pe-cli fonts  [TEXT]\n  pe-cli terms\n\nUsing pe-cli means agreeing to the Pagefern Terms of Use: run pe-cli terms, or see {TERMS_URL}\n\nPDFium is found via $PDFIUM_LIB_PATH, next to the executable, or ./pdfium/lib."
    );
    std::process::exit(2)
}

struct Args {
    positional: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse() -> Self {
        let mut positional = Vec::new();
        let mut flags = Vec::new();
        let mut it = std::env::args().skip(1).peekable();
        while let Some(a) = it.next() {
            if let Some(name) = a.strip_prefix("--") {
                let first = positional.first().map(String::as_str);
                let takes_value = !(matches!(name, "case" | "full" | "form" | "force" | "white" | "dashed") || (name == "paragraph" && first == Some("sample")));
                let v = if takes_value { it.next() } else { None };
                flags.push((name.to_owned(), v));
            } else {
                positional.push(a);
            }
        }
        Self { positional, flags }
    }
    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.iter().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }
}

/// Parses "1,3-5" (1-based) into zero-based page indices.
fn parse_pages(spec: &str, count: usize) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for part in spec.split(',').filter(|s| !s.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse::<usize>()?, b.trim().parse::<usize>()?),
            None => {
                let n = part.trim().parse::<usize>()?;
                (n, n)
            }
        };
        if a == 0 || b < a || b > count {
            bail!("page range {part} is outside 1-{count}");
        }
        out.extend((a - 1)..b);
    }
    Ok(out)
}

/// The Terms of Use, as shipped (the same file the desktop app shows).
const TERMS: &str = include_str!("../../../TERMS.md");
/// Keep in step with the "Version" line in TERMS.md and `terms::VERSION` in
/// pe-app.
const TERMS_VERSION: &str = "2026-12-16";
const TERMS_URL: &str = "https://pagefern.github.io/pagefern/terms/";

/// Where pe-cli remembers that it showed the terms notice.
fn terms_marker() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    Some(base.join("pdfeditor").join("pe-cli-terms"))
}

/// Prints a short notice about the Terms of Use, once per terms version.
fn terms_notice(print_anyway: bool) {
    let marker = terms_marker();
    let seen = marker.as_ref().and_then(|m| std::fs::read_to_string(m).ok()).is_some_and(|v| v.trim() == TERMS_VERSION);
    if seen && !print_anyway {
        return;
    }
    if !print_anyway {
        eprintln!(
            "Using pe-cli means agreeing to the Pagefern Terms of Use (version {TERMS_VERSION}): the software comes with no warranty \
             and no liability, it does not protect or check your documents, and you must not use it to forge or fake \
             documents or signatures. Read them with `pe-cli terms` or at {TERMS_URL}. (Shown once.)\n"
        );
    }
    if let Some(m) = marker {
        if let Some(dir) = m.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(m, TERMS_VERSION);
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let Some(cmd) = args.positional.first().map(String::as_str) else { usage() };
    if cmd == "terms" {
        print!("{TERMS}");
        terms_notice(true);
        return Ok(());
    }
    terms_notice(false);

    if cmd == "sample" {
        let out = args.positional.get(1).unwrap_or_else(|| usage());
        if args.has("form") {
            std::fs::write(out, testpdf::build_form())?;
            println!("wrote {out} (a one-page form)");
            return Ok(());
        }
        if args.has("scan") {
            std::fs::write(out, testpdf::build_scan())?;
            println!("wrote {out} (a scanned page with invisible text over it)");
            return Ok(());
        }
        if args.has("paragraph") {
            std::fs::write(out, testpdf::build_paragraph())?;
            println!("wrote {out} (a page with a heading and a paragraph)");
            return Ok(());
        }
        let n: usize = args.flag("pages").unwrap_or("10").parse()?;
        std::fs::write(out, testpdf::build(&testpdf::letter_pages(n), true))?;
        println!("wrote {out} ({n} pages)");
        return Ok(());
    }

    if cmd == "fonts" {
        return fonts_cmd(&args);
    }
    if cmd == "sign" {
        return sign_cmd(&args);
    }
    if cmd == "verify" {
        return verify_cmd(&args);
    }
    if cmd == "compress" || cmd == "shrink" {
        return shrink_cmd(&args);
    }

    let file = PathBuf::from(args.positional.get(1).unwrap_or_else(|| usage()));
    let svc = RenderService::start(None).context("starting PDFium")?;
    let t0 = Instant::now();
    let info = svc
        .open_file(&file, args.flag("password").map(str::to_owned))
        .with_context(|| format!("opening {}", file.display()))?;
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;

    match cmd {
        "info" => {
            println!("file:   {}", file.display());
            println!("title:  {}", info.title.as_deref().unwrap_or("-"));
            println!("pages:  {}", info.page_count);
            if info.signature_count > 0 {
                println!("signed: {} signature(s)", info.signature_count);
            }
            println!("opened in {open_ms:.1} ms");
            for (i, s) in info.page_sizes.iter().enumerate().take(20) {
                println!(
                    "  page {:>4}: {:.1} x {:.1} pt ({:.0} x {:.0} mm)",
                    i + 1,
                    s.width,
                    s.height,
                    s.width / 72.0 * 25.4,
                    s.height / 72.0 * 25.4
                );
            }
            if info.page_count > 20 {
                println!("  ... {} more", info.page_count - 20);
            }
            if !info.outline.is_empty() {
                println!("outline:");
                for o in &info.outline {
                    let target = o.page.map(|p| format!("p.{}", p + 1)).unwrap_or_default();
                    println!("  {}{} {}", "  ".repeat(o.depth), o.title, target);
                }
            }
        }
        "render" => {
            let dpi: f32 = args.flag("dpi").unwrap_or("150").parse()?;
            let out = PathBuf::from(args.flag("out").unwrap_or("."));
            std::fs::create_dir_all(&out)?;
            let pages = match args.flag("pages") {
                Some(spec) => parse_pages(spec, info.page_count)?,
                None => (0..info.page_count).collect(),
            };
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
            for p in pages {
                let t = Instant::now();
                let img = svc.render_blocking(info.id, p, dpi / 72.0)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let path = out.join(format!("{stem}-{:04}.png", p + 1));
                img.save_png(&path)?;
                println!("page {:>4}: {}x{} px in {ms:.1} ms -> {}", p + 1, img.width, img.height, path.display());
            }
        }
        "text" => {
            let page: usize = args.flag("page").unwrap_or("1").parse()?;
            if page == 0 || page > info.page_count {
                bail!("page {page} is outside 1-{}", info.page_count);
            }
            println!("{}", svc.page_text(info.id, page - 1)?);
        }
        "search" => {
            let q = args.positional.get(2).unwrap_or_else(|| usage());
            let hits = svc.search(info.id, q, args.has("case"))?;
            for h in &hits {
                let r = h.rects.first();
                match r {
                    Some(r) => println!("page {:>4}  at ({:.0}, {:.0}) pt", h.page + 1, r.x, r.y),
                    None => println!("page {:>4}", h.page + 1),
                }
            }
            println!("{} match(es)", hits.len());
        }
        "fields" => {
            for page in 0..info.page_count {
                for f in svc.page_fields(info.id, page)? {
                    let value = match &f.kind {
                        FieldKind::CheckBox | FieldKind::Radio => if f.checked { "on".to_owned() } else { "off".to_owned() },
                        _ => f.value.clone(),
                    };
                    let mut extra = String::new();
                    if !f.options.is_empty() {
                        extra.push_str(&format!("  options: {}", f.options.join(" | ")));
                    }
                    if f.read_only {
                        extra.push_str("  read-only");
                    }
                    println!("page {:>3}  #{:<3} {:<20} {:<28} = {value:?}{extra}", page + 1, f.index, f.name, format!("{:?}", f.kind));
                }
            }
        }
        "paragraphs" => {
            let pages: Vec<usize> = match args.flag("page") {
                Some(p) => parse_pages(p, info.page_count)?,
                None => (0..info.page_count).collect(),
            };
            for page in pages {
                for para in svc.page_paragraphs(info.id, page)? {
                    let r = para.rect;
                    println!(
                        "page {:>3}  {:>3} line(s)  {} {:.1} pt  at {:.0},{:.0} {:.0}x{:.0}  {:?}",
                        page + 1,
                        para.lines,
                        para.font,
                        para.size,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        para.text
                    );
                }
            }
        }
        "ocr" => {
            let out = PathBuf::from(args.positional.get(2).unwrap_or_else(|| usage()));
            let pages = match args.flag("pages") {
                Some(spec) => parse_pages(spec, info.page_count)?,
                None => (0..info.page_count).collect(),
            };
            let reader = pe_ocr::Reader::new()?;
            let mut ops = Vec::new();
            for p in pages {
                if !args.has("force") && pe_ocr::has_text(&svc.page_text(info.id, p)?) {
                    println!("page {:>4}: has text already, skipped", p + 1);
                    continue;
                }
                let t = Instant::now();
                let size = &info.page_sizes[p];
                let scale = pe_ocr::scale_for(size.width, size.height);
                let lines = reader.read_rendered(&svc.render_blocking(info.id, p, scale)?)?;
                let secs = t.elapsed().as_secs_f64();
                match pe_ocr::text_layer(p, &lines, scale) {
                    Some(op) => {
                        let EditOp::AddHiddenText { lines: words, .. } = &op else { unreachable!() };
                        println!("page {:>4}: {} line(s), {} word(s) read in {secs:.1} s", p + 1, lines.len(), words.len());
                        ops.push(op);
                    }
                    None => println!("page {:>4}: no text found ({secs:.1} s)", p + 1),
                }
            }
            if ops.is_empty() {
                bail!("no text was found to add, so {} was not written", out.display());
            }
            let pages_done = ops.len();
            for op in ops {
                svc.edit(info.id, op)?;
            }
            let mode = if args.has("full") { SaveMode::Full } else { SaveMode::Incremental };
            svc.save(info.id, &out, mode)?;
            println!("wrote {} ({pages_done} page(s) made searchable)", out.display());
        }
        "redact" => {
            let out = PathBuf::from(args.positional.get(2).unwrap_or_else(|| usage()));
            let mut areas: Vec<Vec<PageRect>> = vec![Vec::new(); info.page_count];
            for (name, value) in &args.flags {
                let v = value.as_deref().unwrap_or_default();
                match name.as_str() {
                    "find" => {
                        let hits = svc.search(info.id, v, false)?;
                        if hits.is_empty() {
                            eprintln!("warning: \"{v}\" is not in the document's text (scanned pages need `pe-cli ocr` first)");
                        }
                        for h in hits {
                            areas[h.page].extend(h.rects.iter().map(|r| PageRect { x: r.x - 1.0, y: r.y - 1.0, w: r.w + 2.0, h: r.h + 2.0 }));
                        }
                    }
                    "area" => {
                        let (p, at) = v.split_once(':').context("--area takes PAGE:X,Y,W,H")?;
                        let n: usize = p.trim().parse().with_context(|| format!("{p} is not a page number"))?;
                        if n == 0 || n > info.page_count {
                            bail!("page {n} is not in the document");
                        }
                        let [x, y, w, h] = numbers::<4>(at, "--area X,Y,W,H")?;
                        areas[n - 1].push(PageRect { x, y, w, h });
                    }
                    _ => {}
                }
            }
            let (mut details, mut attachments, mut scripts) = (false, false, false);
            if let Some(list) = args.flag("remove") {
                for what in list.split(',').map(str::trim).filter(|w| !w.is_empty()) {
                    match what {
                        "details" | "metadata" => details = true,
                        "attachments" => attachments = true,
                        "scripts" => scripts = true,
                        "all" => (details, attachments, scripts) = (true, true, true),
                        _ => bail!("--remove takes details, attachments, scripts or all"),
                    }
                }
            }
            let color = if args.has("white") { [255, 255, 255] } else { [0, 0, 0] };
            let (mut total, mut pages) = (0, 0);
            for (page, list) in areas.into_iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                let n = list.len();
                svc.edit(info.id, EditOp::Redact { page, areas: list, color })?;
                println!("page {:>4}: {n} area(s) redacted", page + 1);
                total += n;
                pages += 1;
            }
            let hidden = details || attachments || scripts;
            if hidden {
                svc.edit(info.id, EditOp::RemoveHiddenInfo { details, attachments, scripts })?;
            }
            if total == 0 && !hidden {
                bail!("nothing to redact, so {} was not written", out.display());
            }
            if info.signature_count > 0 {
                eprintln!("warning: redacting breaks this file's {} digital signature(s)", info.signature_count);
            }
            svc.save(info.id, &out, SaveMode::Full)?;
            println!("wrote {} ({total} area(s) on {pages} page(s) redacted{})", out.display(), if hidden { ", hidden information removed" } else { "" });
        }
        "edit" => {
            let out = PathBuf::from(args.positional.get(2).unwrap_or_else(|| usage()));
            let page_arg = |v: &str| -> Result<usize> {
                let n: usize = v.trim().parse().with_context(|| format!("{v} is not a page number"))?;
                if n == 0 {
                    bail!("pages count from 1");
                }
                Ok(n - 1)
            };
            let smooth: f32 = args.flag("smooth").unwrap_or("1").parse().context("--smooth takes points")?;
            let ink = args.flag("ink-color").map(hex_color).transpose()?.unwrap_or([20, 60, 200]);
            let shape_fill = args.flag("fill-color").map(hex_color).transpose()?;
            let line_width: f32 = args.flag("line-width").unwrap_or("2").parse().context("--line-width takes points")?;
            let shape = |kind| pe_render::draw::Shape { fill: None, dashed: args.has("dashed"), ..pe_render::draw::Shape::new(kind, ink, line_width) };
            let mut removes = false;
            for (name, value) in &args.flags {
                let v = value.as_deref().unwrap_or_default();
                let op = match name.as_str() {
                    "highlight" => {
                        let hit = svc.search(info.id, v, false)?.into_iter().next();
                        let hit = hit.with_context(|| format!("\"{v}\" is not in the document"))?;
                        EditOp::Markup { page: hit.page, kind: MarkupKind::Highlight, rects: hit.rects, color: [255, 226, 0, 255] }
                    }
                    "note" => {
                        let (p, text) = v.split_once(':').context("--note takes PAGE:TEXT")?;
                        EditOp::Note { page: page_arg(p)?, x: 72.0, y: 72.0, text: text.to_owned(), color: [255, 196, 0] }
                    }
                    "rotate" => EditOp::RotatePage { page: page_arg(v)?, quarter_turns: 1 },
                    "delete" => EditOp::DeletePage { page: page_arg(v)? },
                    "fill" => fill_op(&svc, info.id, info.page_count, v)?,
                    "replace" => replace_op(&svc, info.id, info.page_count, v)?,
                    "paragraph" => paragraph_op(&svc, info.id, info.page_count, v)?,
                    "add-text" => {
                        let mut parts = v.splitn(3, ':');
                        let (p, at, text) = match (parts.next(), parts.next(), parts.next()) {
                            (Some(p), Some(at), Some(t)) => (p, at, t),
                            _ => bail!("--add-text takes PAGE:X,Y:TEXT"),
                        };
                        let [x, y] = numbers::<2>(at, "--add-text X,Y")?;
                        let text = text.replace("\\n", "\n");
                        let size: f32 = args.flag("text-size").unwrap_or("12").parse().context("--text-size takes points")?;
                        let color = args.flag("text-color").map(hex_color).transpose()?.unwrap_or([0, 0, 0]);
                        let face = text_font(args.flag("font"), &text)?;
                        EditOp::AddText { page: page_arg(p)?, x, y, text, font: StdFont::Sans, size, color, face }
                    }
                    "copy-area" | "cover" => area_op(name == "cover", v, smooth, page_arg)?,
                    "add-image" => {
                        // PAGE:X,Y,W[,H]:FILE; with no height the picture keeps its proportions.
                        let mut parts = v.splitn(3, ':');
                        let (p, at, file) = match (parts.next(), parts.next(), parts.next()) {
                            (Some(p), Some(at), Some(f)) => (p, at, f),
                            _ => bail!("--add-image takes PAGE:X,Y,W[,H]:FILE"),
                        };
                        let data = std::fs::read(file).with_context(|| format!("can't read {file}"))?;
                        let n: Vec<f32> = at.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().context("--add-image X,Y,W[,H]")?;
                        let (pw, ph) = pe_render::stamp::picture_size(&data)?;
                        let (x, y, w) = match n[..] {
                            [x, y, w] | [x, y, w, _] => (x, y, w),
                            _ => bail!("--add-image takes PAGE:X,Y,W[,H]:FILE"),
                        };
                        let h = n.get(3).copied().unwrap_or(w * ph as f32 / pw as f32);
                        EditOp::AddImage { page: page_arg(p)?, rect: PageRect { x, y, w, h }, data }
                    }
                    "line" | "arrow" | "rect" | "oval" => {
                        let (p, at) = v.split_once(':').with_context(|| format!("--{name} takes PAGE:X,Y,{}", if name.len() > 4 { "X2,Y2" } else { "W,H" }))?;
                        let [a, b, c, d] = numbers::<4>(at, &format!("--{name}"))?;
                        let rect = PageRect { x: a, y: b, w: c, h: d };
                        let kind = match name.as_str() {
                            "line" | "arrow" => pe_render::draw::ShapeKind::Line { from: (a, b), to: (c, d), start_arrow: false, end_arrow: name == "arrow" },
                            "rect" => pe_render::draw::ShapeKind::Rect(rect),
                            _ => pe_render::draw::ShapeKind::Ellipse(rect),
                        };
                        let mut s = shape(kind);
                        if matches!(name.as_str(), "rect" | "oval") {
                            s.fill = shape_fill;
                        }
                        EditOp::AddShapes { page: page_arg(p)?, shapes: vec![s] }
                    }
                    "pen" => {
                        // PAGE:X Y,X Y,... a freehand stroke through these points.
                        let (p, pts) = v.split_once(':').context("--pen takes PAGE:X Y,X Y,...")?;
                        let pts = pts.split(',').map(|q| numbers::<2>(&q.trim().replace(' ', ","), "--pen point").map(|[x, y]| (x, y))).collect::<Result<Vec<_>>>()?;
                        EditOp::AddShapes { page: page_arg(p)?, shapes: vec![pe_render::draw::Shape { dashed: false, ..shape(pe_render::draw::ShapeKind::Pen(pts)) }] }
                    }
                    "stamp" => {
                        // PAGE:X,Y,H:WORDS or check, cross, dot.
                        let parts: Vec<&str> = v.splitn(3, ':').collect();
                        let [p, at, what] = parts[..] else { bail!("--stamp takes PAGE:X,Y,H:WORDS|check|cross|dot") };
                        let [x, y, h] = numbers::<3>(at, "--stamp X,Y,H")?;
                        let preset = pe_render::draw::STAMP_PRESETS.iter().find(|(t, _)| t.eq_ignore_ascii_case(what.trim())).map(|(_, c)| *c);
                        let color = args.flag("stamp-color").map(hex_color).transpose()?.or(preset).unwrap_or(pe_render::draw::STAMP_RED);
                        let face = match what.trim().to_ascii_lowercase().as_str() {
                            "check" => Some(pe_render::draw::StampFace::Check),
                            "cross" => Some(pe_render::draw::StampFace::Cross),
                            "dot" => Some(pe_render::draw::StampFace::Dot),
                            _ => None,
                        };
                        let stamp = match face {
                            Some(face) => pe_render::draw::RubberStamp { face, color },
                            None => pe_render::draw::RubberStamp::words(what, args.flag("stamp-detail").unwrap_or(""), color),
                        };
                        if let Some(problem) = stamp.problem() {
                            bail!("--stamp: {problem}");
                        }
                        EditOp::AddStamp { page: page_arg(p)?, rect: PageRect { x, y, w: h * stamp.aspect(), h }, stamp }
                    }
                    "sign-text" => {
                        // PAGE:X,Y,H:FONTFILE:NAME, a name in a handwriting font, H points high.
                        let parts: Vec<&str> = v.splitn(4, ':').collect();
                        let [p, at, font, name] = parts[..] else { bail!("--sign-text takes PAGE:X,Y,H:FONTFILE:NAME") };
                        let [x, y, h] = numbers::<3>(at, "--sign-text X,Y,H")?;
                        let data = std::fs::read(font).with_context(|| format!("can't read {font}"))?;
                        let f = pe_render::stamp::text_outline(&data, name).context("that font has none of those letters")?;
                        EditOp::AddInk { page: page_arg(p)?, rect: PageRect { x, y, w: h * f.aspect, h }, strokes: f.strokes, pen: 0.0, color: [20, 40, 120], filled: true }
                    }
                    "sign-ink" => {
                        // PAGE:X,Y,W,H:x y,x y;x y,... strokes as fractions of the box.
                        let parts: Vec<&str> = v.splitn(3, ':').collect();
                        let [p, at, pts] = parts[..] else { bail!("--sign-ink takes PAGE:X,Y,W,H:STROKES") };
                        let [x, y, w, h] = numbers::<4>(at, "--sign-ink X,Y,W,H")?;
                        let strokes = pts
                            .split(';')
                            .map(|s| s.split(',').map(|q| numbers::<2>(&q.replace(' ', ","), "a point").map(|[u, v]| (u, v))).collect::<Result<Vec<_>>>())
                            .collect::<Result<Vec<_>>>()?;
                        EditOp::AddInk { page: page_arg(p)?, rect: PageRect { x, y, w, h }, strokes, pen: 0.04, color: [0, 0, 0], filled: false }
                    }
                    _ => continue,
                };
                removes |= svc.edit(info.id, op)?.1.removes_content;
            }
            let mode = if args.has("full") || removes { SaveMode::Full } else { SaveMode::Incremental };
            if mode == SaveMode::Full && info.signature_count > 0 {
                let why = if removes { "removing covered content needs a full save, which" } else { "a full save" };
                eprintln!("warning: {why} breaks this file's {} digital signature(s)", info.signature_count);
            }
            let state = svc.save(info.id, &out, mode)?;
            println!("saved {} ({} change(s), {:?})", out.display(), state.changes, mode);
        }
        _ => usage(),
    }
    Ok(())
}

/// Turns `OLD=>NEW` into a text change on the first run that contains OLD.
fn replace_op(svc: &RenderService, doc: DocId, pages: usize, spec: &str) -> Result<EditOp> {
    let (old, new) = spec.split_once("=>").context("--replace takes OLD=>NEW")?;
    for page in 0..pages {
        for run in svc.page_text_runs(doc, page)? {
            if !run.text.contains(old) {
                continue;
            }
            let text = run.text.replace(old, new);
            let missing = svc.missing_glyphs(doc, page, run.index, new)?;
            if !missing.is_empty() {
                eprintln!(
                    "warning: the font {} on page {} carries only some letters; these may not show: {missing}",
                    run.font,
                    page + 1
                );
            }
            return Ok(EditOp::ReplaceText { page, index: run.index, text });
        }
    }
    bail!("\"{old}\" is not in any one piece of text")
}

/// Turns `OLD=>NEW` into a rewrite of the first paragraph that contains OLD.
fn paragraph_op(svc: &RenderService, doc: DocId, pages: usize, spec: &str) -> Result<EditOp> {
    let (old, new) = spec.split_once("=>").context("--paragraph takes OLD=>NEW")?;
    let new = new.replace("\\n", "\n");
    for page in 0..pages {
        for para in svc.page_paragraphs(doc, page)? {
            if !para.text.contains(old) {
                continue;
            }
            let missing = svc.missing_glyphs(doc, page, para.indices[0], &new)?;
            if !missing.is_empty() {
                eprintln!("warning: the font {} on page {} carries only some letters; these may not show: {missing}", para.font, page + 1);
            }
            return Ok(EditOp::ReplaceParagraph { page, indices: para.indices, text: para.text.replace(old, &new) });
        }
    }
    bail!("\"{old}\" is not in any one paragraph")
}

/// The installed font for `--add-text`: the one `--font` names (by its
/// full name, or the first whose name contains it), or, when the text has
/// letters the standard fonts lack, one that can write them. `None` keeps
/// the standard font.
fn text_font(name: Option<&str>, text: &str) -> Result<Option<pe_render::smart::FontSource>> {
    use pe_render::writing;
    let fonts = writing::installed_fonts();
    if let Some(name) = name {
        let want = name.to_lowercase();
        let f = fonts
            .iter()
            .find(|f| f.name.to_lowercase() == want)
            .or_else(|| fonts.iter().find(|f| f.name.to_lowercase().contains(&want)))
            .with_context(|| format!("no installed font is called \"{name}\"; `pe-cli fonts` lists them"))?;
        let missing = writing::missing_letters(&f.source(), text)?;
        if !missing.is_empty() {
            bail!("the font {} has no {missing}; `pe-cli fonts \"{text}\"` lists fonts that can write it", f.name);
        }
        return Ok(Some(f.source()));
    }
    let missing = StdFont::missing(text);
    if missing.is_empty() {
        return Ok(None);
    }
    match writing::font_for(text, false) {
        Some(f) => {
            println!("using the installed font {} for {missing}", f.name);
            Ok(Some(f.source()))
        }
        None if missing.chars().any(writing::no_fixed_meaning) => {
            bail!("the text includes private-use characters, which each font draws differently; pass --font with the font they belong to")
        }
        None => bail!("no font on this computer can write {missing}; install one (for example a Noto font for that script) or pass --font"),
    }
}

/// `pe-cli fonts [TEXT]`: the installed fonts and the scripts they write,
/// or only those that can write TEXT.
fn fonts_cmd(args: &Args) -> Result<()> {
    use pe_render::writing;
    let text = args.positional.get(1);
    let mut n = 0;
    for f in writing::installed_fonts() {
        if let Some(t) = text
            && !writing::missing_letters(&f.source(), t).is_ok_and(|m| m.is_empty())
        {
            continue;
        }
        println!("{:<44} {}", f.name, writing::writing_names(f.writings).join(", "));
        n += 1;
    }
    match text {
        Some(t) if n == 0 => bail!("no installed font can write \"{t}\""),
        Some(t) => println!("{n} font(s) can write \"{t}\""),
        None => println!("{n} font(s)"),
    }
    Ok(())
}

/// Parses a colour written as RRGGBB (a leading # is allowed).
fn hex_color(s: &str) -> Result<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    let bad = || anyhow::anyhow!("{s} is not a colour like CC2020");
    if h.len() != 6 || !h.is_ascii() {
        return Err(bad());
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| bad());
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// Parses exactly N comma-separated numbers.
fn numbers<const N: usize>(s: &str, what: &str) -> Result<[f32; N]> {
    let v: Vec<f32> = s.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().with_context(|| format!("{what}: {s} is not {N} numbers"))?;
    v.try_into().map_err(|_| anyhow::anyhow!("{what}: {s} is not {N} numbers"))
}

/// Turns `PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]` (copy) or
/// `PAGE:SHAPE:X,Y,W,H:FROMX,FROMY` (cover) into an area change.
fn area_op(cover: bool, spec: &str, smooth: f32, page_arg: impl Fn(&str) -> Result<usize>) -> Result<EditOp> {
    let what = if cover {
        "--cover PAGE:SHAPE:X,Y,W,H:FX,FY[,FW,FH][+FX,FY,FW,FH...]"
    } else {
        "--copy-area PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]"
    };
    let parts: Vec<&str> = spec.split(':').collect();
    let [p, shape, rect, to] = parts[..] else { bail!("{what}") };
    let shape = match shape {
        "rect" => AreaShape::Rect,
        "round" => AreaShape::RoundRect { radius: 0.2 },
        "oval" => AreaShape::Ellipse,
        other => bail!("{other} is not a shape: use rect, round or oval"),
    };
    let [x, y, w, h] = numbers::<4>(rect, what)?;
    let area = PageRect { x, y, w, h };
    let mut others = Vec::new();
    for one in to.split('+') {
        let n: Vec<f32> = one.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().context(what.to_string())?;
        others.push(match n[..] {
            [a, b] => PageRect { x: a, y: b, w, h },
            [a, b, c, d] => PageRect { x: a, y: b, w: c, h: d },
            _ => bail!("{what}"),
        });
    }
    let page = page_arg(p)?;
    if cover {
        return Ok(EditOp::CoverArea { page, shape, dest: area, patches: others, soft: smooth });
    }
    let [dest] = others[..] else { bail!("{what}") };
    Ok(EditOp::CopyArea { page, shape, source: area, dest, feather: 0.0, redact: false })
}

/// Turns `NAME=VALUE` into a field change (see the module docs).
fn fill_op(svc: &RenderService, doc: DocId, pages: usize, spec: &str) -> Result<EditOp> {
    let (name, value) = spec.split_once('=').context("--fill takes NAME=VALUE")?;
    for page in 0..pages {
        let fields = svc.page_fields(doc, page)?;
        let group: Vec<_> = fields.iter().filter(|f| f.name == name).collect();
        let Some(first) = group.first() else { continue };
        let (index, value) = match &first.kind {
            FieldKind::Text { .. } => (first.index, FieldValue::Text(value.replace("\\n", "\n"))),
            FieldKind::CheckBox => {
                let on = match value.to_ascii_lowercase().as_str() {
                    "on" | "yes" | "true" | "1" => true,
                    "off" | "no" | "false" | "0" => false,
                    _ => bail!("{name} is a check box: use on or off"),
                };
                (first.index, FieldValue::Checked(on))
            }
            FieldKind::Radio => {
                let n: usize = value.parse().with_context(|| format!("{name} is a radio group: give the button's number"))?;
                let w = group.get(n.wrapping_sub(1)).with_context(|| format!("{name} has {} buttons", group.len()))?;
                (w.index, FieldValue::Checked(true))
            }
            FieldKind::ComboBox { .. } | FieldKind::ListBox { .. } => {
                let i = first.options.iter().position(|o| o == value).with_context(|| format!("{name} has no option {value:?}"))?;
                (first.index, FieldValue::Choice(i))
            }
            other => bail!("{name} is a {other:?} field, which can't be filled in"),
        };
        return Ok(EditOp::SetField { page, index, value });
    }
    bail!("there is no field named {name}")
}

/// `sign`: adds a certificate signature.
fn sign_cmd(args: &Args) -> Result<()> {
    let (Some(input), Some(output)) = (args.positional.get(1), args.positional.get(2)) else { usage() };
    let p12 = args.flag("p12").context("--p12 FILE is needed")?;
    let password = match std::env::var("PE_P12_PASSWORD") {
        Ok(p) => p,
        Err(_) => {
            eprint!("password for {p12}: ");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line.trim_end_matches(['\r', '\n']).to_owned()
        }
    };
    let id = pe_sign::Identity::from_pkcs12(&std::fs::read(p12).with_context(|| format!("reading {p12}"))?, &password)?;
    let placement = match args.flag("visible") {
        None => pe_sign::Placement::Invisible,
        Some(v) => {
            let (page, rest) = v.split_once(':').unwrap_or((v, ""));
            let page = page.trim().parse::<usize>().ok().filter(|p| *p >= 1).context("--visible needs a page number from 1")? - 1;
            let corner = |c: &str| match c {
                "" | "bottom-right" => Some(pe_sign::Corner::BottomRight),
                "bottom-left" => Some(pe_sign::Corner::BottomLeft),
                "top-right" => Some(pe_sign::Corner::TopRight),
                "top-left" => Some(pe_sign::Corner::TopLeft),
                _ => None,
            };
            if let Some(corner) = corner(rest) {
                pe_sign::Placement::Corner { page, corner }
            } else {
                let n: Vec<f32> = rest.split(',').map(|x| x.trim().parse::<f32>()).collect::<std::result::Result<_, _>>().context("--visible PAGE:X0,Y0,X1,Y1")?;
                if n.len() != 4 {
                    bail!("--visible PAGE:X0,Y0,X1,Y1 needs four numbers");
                }
                pe_sign::Placement::Rect { page, rect: [n[0], n[1], n[2], n[3]] }
            }
        }
    };
    let opts = pe_sign::SignOptions {
        reason: args.flag("reason").map(str::to_owned),
        location: args.flag("location").map(str::to_owned),
        contact: args.flag("contact").map(str::to_owned),
        placement,
        time: None,
        keep_appearance: false,
    };
    let pdf = std::fs::read(input).with_context(|| format!("reading {input}"))?;
    let signed = pe_sign::sign(&pdf, &id, &opts)?;
    std::fs::write(output, signed).with_context(|| format!("writing {output}"))?;
    println!("signed {input} as {} (issued by {}), wrote {output}", id.name, id.issuer);
    Ok(())
}

/// `verify`: checks every signature.
fn shrink_cmd(args: &Args) -> Result<()> {
    let (Some(input), Some(output)) = (args.positional.get(1), args.positional.get(2)) else { usage() };
    let preset = match args.flag("preset").unwrap_or("balanced") {
        "high" => pe_shrink::Preset::HighQuality,
        "balanced" => pe_shrink::Preset::Balanced,
        "small" => pe_shrink::Preset::Small,
        p => bail!("--preset is high, balanced or small, not {p}"),
    };
    let colour = match args.flag("colour").or(args.flag("color")).unwrap_or("auto") {
        "auto" => pe_shrink::Colour::Auto,
        "keep" => pe_shrink::Colour::Keep,
        "grey" | "gray" => pe_shrink::Colour::Grey,
        "bw" => pe_shrink::Colour::BlackWhite,
        c => bail!("--colour is auto, keep, grey or bw, not {c}"),
    };
    let mut opts = pe_shrink::Options::preset(preset, colour);
    if let Some(d) = args.flag("dpi") {
        opts.dpi = d.parse::<f32>().ok().filter(|d| (36.0..=1200.0).contains(d)).context("--dpi is a number from 36 to 1200")?;
    }
    if let Some(q) = args.flag("quality") {
        opts.quality = q.parse::<u8>().ok().filter(|q| (1..=100).contains(q)).context("--quality is a number from 1 to 100")?;
    }
    let pdf = std::fs::read(input).with_context(|| format!("reading {input}"))?;
    let signed = pe_sign::verify(&pdf).map(|s| s.len()).unwrap_or(0);
    let t0 = Instant::now();
    let (out, report) = pe_shrink::shrink(&pdf, &opts, &mut |_, _| {})?;
    let secs = t0.elapsed().as_secs_f64();
    if report.after >= report.before {
        println!("{input}: no smaller copy found ({}, {} pictures); {output} not written", pe_shrink::human_size(report.before), report.pictures);
        return Ok(());
    }
    std::fs::write(output, &out).with_context(|| format!("writing {output}"))?;
    println!(
        "wrote {output}: {} -> {} ({:.0}% smaller), {} of {} pictures stored again, {secs:.1} s",
        pe_shrink::human_size(report.before),
        pe_shrink::human_size(report.after),
        report.saved_percent().floor(),
        report.changed,
        report.pictures,
    );
    if signed > 0 {
        println!("note: the {signed} signature(s) in {input} don't hold in the smaller copy");
    }
    Ok(())
}

fn verify_cmd(args: &Args) -> Result<()> {
    let Some(input) = args.positional.get(1) else { usage() };
    let pdf = std::fs::read(input).with_context(|| format!("reading {input}"))?;
    let sigs = pe_sign::verify(&pdf)?;
    if sigs.is_empty() {
        println!("{input}: no signatures");
        return Ok(());
    }
    let mut bad = false;
    for (i, s) in sigs.iter().enumerate() {
        let state = match &s.status {
            pe_sign::Status::Intact => "intact".to_owned(),
            pe_sign::Status::Altered => {
                bad = true;
                "CHANGED after signing: the signed bytes differ".to_owned()
            }
            pe_sign::Status::Broken(why) => {
                bad = true;
                format!("BROKEN: {why}")
            }
            pe_sign::Status::Unsupported(what) => format!("not checked: {what}"),
        };
        println!("signature {} ({}): {state}", i + 1, s.field);
        println!("  signer:   {}{}", s.signer, if s.self_signed { " (self-signed certificate)" } else { "" });
        if !s.issuer.is_empty() && !s.self_signed {
            println!("  issuer:   {}", s.issuer);
        }
        if let Some(t) = s.time {
            println!("  time:     {}", pe_sign::format_readable(t));
        }
        if let Some(r) = &s.reason {
            println!("  reason:   {r}");
        }
        if let Some(l) = &s.location {
            println!("  location: {l}");
        }
        println!("  kind:     {}", s.kind);
        println!("  covers:   {}", if s.covers_whole_file { "the whole file" } else { "an earlier version; the file was changed or signed again after it" });
        if s.cert_valid_then == Some(false) {
            println!("  note:     the certificate was not valid at the signing time");
        }
    }
    println!("The signers' certificates were not checked against a list of trusted authorities.");
    if bad {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn terms_version_matches_the_text() {
        assert!(super::TERMS.contains(&format!("Version {}", super::TERMS_VERSION)));
    }

    use super::parse_pages;

    #[test]
    fn page_specs() {
        assert_eq!(parse_pages("1,3-5", 10).unwrap(), vec![0, 2, 3, 4]);
        assert!(parse_pages("0", 10).is_err());
        assert!(parse_pages("4-2", 10).is_err());
        assert!(parse_pages("11", 10).is_err());
    }
}
