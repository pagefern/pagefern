# Pagefern templates: format 1 samples

Templates for Pagefern's template engine and `pagefern-render`, the
server-side renderer (see crates/pagefern-render/README.md). Every sample is
also a test: `pagefern-render test templates/samples/*` renders each input
twice, checks the bytes match and checks the totals in expected.json.

    schema/template.schema.json   JSON Schema of the template format
    samples/NN-kind/template.json one template per kind of content
    samples/NN-kind/input*.json   matching input data (some have two or three)
    samples/NN-kind/expected.json totals the engine must produce (08, 10)
    tools/check.py                validates every sample and its data paths

Check the format with `python3 -I tools/check.py` (needs the `jsonschema`
package), and the output with `cargo run -p pagefern-render -- test templates/samples/*`.

| Sample | Shows |
| --- | --- |
| 01-text-field | single-line fields, date and currency formats, defaults, shrink and ellipsis overflow, a field shown only when present, a link |
| 02-paragraph | mixed styles in one paragraph, inline bold and links from data, justified text over a page break with widow and orphan control, Hindi and Tamil text |
| 03-list | fixed, bulleted, numbered, nested and check lists, sorting and filtering, and the empty case (input-empty.json) |
| 04-table-page-break | 80 rows over three pages: header repeated, striped rows, carried and brought forward totals, page subtotal in the footer, totals footer kept with its last rows, a second table grouped by category with subtotals |
| 05-image | logo from the bundle, photos from data as data: URIs, a URL that only loads when the host is allowed, cover and contain, placeholder and hidden when missing, a signature with a clear background |
| 06-repeated-section | one delivery note per stop, each on a new page, with a nested table that itself runs onto a second page, and bookmarks per stop |
| 07-conditional | when, if/else, switch on status, a column only when some line has a discount, a conditional span, PAID and DRAFT stamps (three inputs: paid, overdue, draft) |
| 08-totals | exact decimal totals, discount, tax per rate, round-off, amount in words, totals held at the bottom of the last page |
| 09-header-footer | letterhead PDF under every page, first-page and later-page headers, Page X of Y, a taller last-page footer with a reply slip, a watermark (input-short.json fits on one page) |
| 10-invoice | the full GST tax invoice: 42 lines over about three pages, CGST and SGST or IGST by place of supply, HSN tax summary, UPI and e-invoice QR codes, terms, signature, PAID stamp (input-short.json: one page, IGST, paid) |

Expression quick reference (the plan has the full grammar):

    {{ customer.name }}                     a path in the input
    {{ l.qty * l.rate | currency }}         arithmetic, then a filter (| binds last)
    {{ invoice.po_number ?? '—' }}          a default for null or missing
    {{ $number }} of {{ $count }}           position in the list being repeated
    {{ $page }} of {{ $pages }}             page numbers (headers, footers, fixed)
    {{ $acc.amount.to_date }}               running total to the end of this page
    sum(lines, @.qty * @.rate)              @ is each item inside a list function
    $grand_total                            a value from vars
