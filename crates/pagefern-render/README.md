# pagefern-render

Fills Pagefern PDF templates with JSON data, for servers and scripts: one PDF,
a batch from a JSON Lines file, or over HTTP. It is one self-contained program
with its own layout engine and PDF writer, so it needs no PDFium, no browser
and no installed fonts. The same template, data, version and `--date` always
give the same bytes.

## Templates

A template is a `.pft` file (a zip with `template.json`, its fonts, pictures
and sample inputs), a folder with `template.json`, or a bare `template.json`.
The format is described in `templates/schema/template.schema.json`, and
`templates/samples/` has one example of each kind of content.

    pagefern-render pack templates/samples/10-invoice -o invoice.pft

## Commands

    pagefern-render render invoice.pft --data input.json -o invoice.pdf
    pagefern-render render invoice.pft --data - -o - < input.json > invoice.pdf
    pagefern-render render invoice.pft --sample input.json -o preview.pdf
    pagefern-render render invoice.pft --data input.json --pdf-a 3b -o archive.pdf
    pagefern-render render invoice.pft --data input.json --theme navy -o invoice.pdf
    pagefern-render themes invoice.pft
    pagefern-render batch invoice.pft --data invoices.jsonl --out-dir out/ --name '{{ invoice.number }}.pdf' --merge all.pdf
    pagefern-render validate invoice.pft --data input.json --format json
    pagefern-render schema invoice.pft
    pagefern-render sample invoice.pft -o input.json
    pagefern-render test templates/samples/*
    pagefern-render fonts invoice.pft
    pagefern-render serve --templates /srv/templates --token "$SECRET"
    pagefern-render bench templates/samples/* --runs 20 --scale 10 --jobs 8
    pagefern-render import form.pdf -o form-template/

Exit codes: 0 done, 1 warnings with `--strict`, 2 errors. `validate` and the
server name each problem with a code (E-DATA, E-EXPR, W-OVERFLOW...) and the
place in the template or data it came from.

## Themes

A template can come in several looks for the same data (see "Ready-to-use
invoices and themes" in templates/README.md). `themes TEMPLATE` lists them,
with the one used by default marked `*`; `--theme NAME` picks one for a
render or batch. `test` renders every sample in every theme.

## PDF/A

Set `options.pdf.standard` to `pdf-a-2b` or `pdf-a-3b` in the template, or
pass `--pdf-a 2b|3b|off` to override it for one render. A PDF/A file gets XMP
metadata that repeats the title, author and dates, an sRGB output intent, and
every font embedded. PDF/A-3b can carry attached files, such as the invoice's
JSON next to the printed invoice (see sample 08-totals); PDF/A-2b refuses
them. A letter that no packed font has shows as an empty box and is reported
as a warning, because PDF/A doesn't allow it.

## Signing

A `signature` block in a template is an empty signature field. Give the
renderer a certificate and it signs the PDF:

    PAGEFERN_SIGN_PASSWORD=... pagefern-render render grn.pft --data grn.json --sign company.p12 -o grn.pdf
    pagefern-render render grn.pft --data grn.json --sign key-and-cert.pem --sign-field Quality -o grn.pdf

- The certificate is a .p12/.pfx file, or a PEM file holding an unencrypted
  `PRIVATE KEY` and its `CERTIFICATE` blocks. It always comes from the
  command line, never from the template.
- The .p12 password is read from `PAGEFERN_SIGN_PASSWORD`, from the variable
  named by `--sign-password-env`, or from the first line of
  `--sign-password-file`. It is never taken on the command line.
- The first signature field is signed, or the one named by `--sign-field`;
  the others stay empty for the people who receive the file to sign. A
  template without a signature field is signed invisibly.
- The signature is PAdES (ETSI.CAdES.detached), added as an incremental
  update. The field's `reason` and `location` are saved with it, or
  `--sign-reason` and `--sign-location` when the field has none.
- `batch` signs every file, and `serve` signs every response, when given
  `--sign`. Set `SOURCE_DATE_EPOCH` to fix the signing time.
- No timestamp authority, revocation data or trust list yet, the same as
  the app's signing.

See sample 12-signatures.

## Templates from an existing PDF

`import` turns a PDF you already use, such as a fillable form, into a
template. In the app, open the PDF and choose Templates > Make a template
from this PDF.

    pagefern-render import supplier-form.pdf -o supplier-form/
    pagefern-render render supplier-form/ --data filled.json -o filled.pdf

- Each page of the PDF becomes the background of the same page of the
  template (`page.background` takes a list, and `on` takes a page number).
- Each form field becomes a data field in the same place. A field named
  `supplier.name` is filled from `{"supplier": {"name": ...}}`.
- Text and list fields keep their font size, colour and alignment and shrink
  long values to fit; multi-line fields wrap; fields split into one cell a
  letter (GSTIN, PAN, IFSC) use the Mono font so each letter sits in its
  cell. Check boxes print an X when their value is true, and radio buttons a
  dot on the button whose name is the value.
- Signature fields stay signature fields of the same name, so `--sign` fills
  them.
- `input.json` holds the values the form had, as a sample, and the template's
  data schema lists every field with its tooltip and length limit.
- The background copy has no form, so the values that were in the PDF are
  not kept in it. Push buttons are left out. A PDF with no fields gives a
  template with its pages as the background and normal margins, to add text
  to in the designer.

See sample 13-from-pdf, made from `crates/pagefern-render/tests/data/form.pdf`.

## Server

`serve` loads every `.pft` file and template folder in the folder you give it.
It listens on 127.0.0.1:8080 unless you pass `--listen`; set a token with
`--token` or `PAGEFERN_RENDER_TOKEN` before listening anywhere else.

| Route | Does |
| --- | --- |
| `POST /v1/render/{template}` | body is the input JSON, answer is the PDF |
| `POST /v1/validate/{template}` | body is the input JSON, answer lists problems |
| `GET /v1/templates` | the loaded templates |
| `GET /v1/templates/{name}/schema` | the input schema |
| `GET /healthz` | always open, for load balancers |
| `GET /metrics` | Prometheus counters |

Add `?date=YYYY-MM-DD`, `?strict=1` or `?theme=NAME` to a render. `GET /v1/templates` lists each template's themes. A PDF answer carries
`X-Pagefern-Pages` and `X-Pagefern-Warnings` headers; a bad input gets 422 with
the problems as JSON. Templates can only come from the server's folder unless
you start it with `--allow-template-upload`.

## Limits and safety

- 1000 pages per render (`--max-pages`), 20 MB of input, 30 s per server render
  (`--timeout`), 50 million expression steps (`--max-steps`).
- Pictures up to 40 megapixels and 10 MB. Pictures come from the template
  bundle, `data:` URIs in the input, or folders named with `--assets-dir`.
- No network by default. `--allow-net cdn.example.com` (or `*.example.com`)
  lets pictures load over https from those hosts only, with a 5 s timeout, no
  redirects, no proxies, and never from local or private addresses.
- Only fonts packed in the template plus the built-in Sans, Serif and Mono
  (Noto) are used. `--system-fonts` also looks up installed fonts by family
  name for families the template asks for but doesn't pack.

## Speed

`bench` renders each template's sample (or `--data`) once to warm up, then
`--runs` times, and prints the median, 95th percentile and fastest time with
layout and PDF writing timed apart. `--scale 10` repeats every list ten times
to see how a template copes with long tables; `--jobs 8` also renders on eight
threads at once and reports renders and pages per second. `--format json`
prints one object per template for scripts.

On one core of the build machine, a release build renders the one-page
samples in 3 to 6 ms and the 10-invoice sample in about 21 ms, writing PDFs
of 40 to 110 KB. Fonts are subset and streams compressed at zlib's default
level, which costs a few percent in size against the best level and saves
most of the time.

## Robustness

`tests/robust.rs` breaks every sample's input and template in seeded random
ways (wrong types, missing fields, huge or negative numbers, deep nesting,
lists of 2000 items, odd strings) and checks that each render either makes a
PDF or stops with problems, never panicking, overflowing the stack or running
past its time. CI runs a few rounds; run more with

    PAGEFERN_ROBUST_ROUNDS=1000 PAGEFERN_ROBUST_SEED=7 \
      cargo test --release -p pagefern-render --test robust -- --nocapture

The seed makes a failure repeatable.

## Docker

The release image runs the server as an unprivileged user with the samples
loaded:

    docker run -p 8080:8080 -e PAGEFERN_RENDER_TOKEN=secret \
      -v "$PWD/templates:/templates:ro" ghcr.io/pagefern/pagefern-render

## Not done yet

- ITF-14 codes have no bearer bars, and EAN and UPC print their digits in one
  line under the bars rather than split between the guard bars.
- PDF/A files are checked by our own tests and by pikepdf, not yet by veraPDF.
  A letterhead PDF is copied as it is, so the result is only PDF/A if the
  letterhead is. A signed field in a PDF/A file keeps its own empty look,
  because the signer's name would need a font that isn't embedded.
- `import` reads form fields, not the text printed on the page, so a PDF
  without fields gets no data fields. Pages turned for viewing are imported
  upright, and pages of different sizes are stretched to the first page's
  size. Comb boxes rely on the Mono font's even letter widths.
- Hyphenation does nothing; long words break at the box edge.
- Number and date formats are built in for en-IN, en-US, en-GB, de-DE, fr-FR,
  ar-AE and hi-IN rather than taken from a full locale library.
- `test` checks that each render is repeatable and that expected.json matches;
  it doesn't compare page images.
