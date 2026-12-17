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
    pagefern-render batch invoice.pft --data invoices.jsonl --out-dir out/ --name '{{ invoice.number }}.pdf' --merge all.pdf
    pagefern-render validate invoice.pft --data input.json --format json
    pagefern-render schema invoice.pft
    pagefern-render sample invoice.pft -o input.json
    pagefern-render test templates/samples/*
    pagefern-render fonts invoice.pft
    pagefern-render serve --templates /srv/templates --token "$SECRET"

Exit codes: 0 done, 1 warnings with `--strict`, 2 errors. `validate` and the
server name each problem with a code (E-DATA, E-EXPR, W-OVERFLOW...) and the
place in the template or data it came from.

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

Add `?date=YYYY-MM-DD` or `?strict=1` to a render. A PDF answer carries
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

## Docker

The release image runs the server as an unprivileged user with the samples
loaded:

    docker run -p 8080:8080 -e PAGEFERN_RENDER_TOKEN=secret \
      -v "$PWD/templates:/templates:ro" ghcr.io/pagefern/pagefern-render

## Not done yet

- Barcodes and QR codes are skipped with a warning.
- PDF/A output is not applied.
- Hyphenation does nothing; long words break at the box edge.
- Number and date formats are built in for en-IN, en-US, en-GB, de-DE, fr-FR,
  ar-AE and hi-IN rather than taken from a full locale library.
- `test` checks that each render is repeatable and that expected.json matches;
  it doesn't compare page images.
