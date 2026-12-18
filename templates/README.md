# Pagefern templates: format 1 samples

Templates for Pagefern's template engine and `pagefern-render`, the
server-side renderer (see crates/pagefern-render/README.md). Every sample is
also a test: `pagefern-render test templates/samples/*` renders each input
twice, checks the bytes match and checks the totals in expected.json.

    schema/template.schema.json   JSON Schema of the template format
    samples/NN-kind/template.json one template per kind of content
    samples/NN-kind/input*.json   matching input data (some have two or three)
    samples/NN-kind/expected.json totals the engine must produce (08, 10, 15 to 20)
    tools/check.py                validates every sample and its data paths
    tools/invoices.py             writes the invoice templates and their themes

## Designing a template in the app

Templates > New template (or Start from an example) in `pdfeditor` opens the
designer; opening a `.pft` file or a folder's `template.json` does the same.
With a PDF open, Templates > Make a template from this PDF starts from it:
its pages become the background and its form fields become data fields.

- **Blocks** (left) lists every block in page order; drag rows to move them,
  or use the Add menu at the end of each list. Clicking a row selects that
  block on the page, and hovering a row outlines it. Each row has a delete
  button and a menu (also on right-click): add after or inside, duplicate,
  move up or down, full width, wrap in a group, row or grid, and take the
  blocks out of a container. Click a block on the page to find it here.
- **Properties** (right) has the block's own settings, then Size and place
  (auto, full width or a set width with 25/33/50/75% buttons, height,
  alignment, margin, padding), Text style (named style, font, size, bold,
  italic, underline, alignment, colour), Box (background, border, rounded
  corners) and Name, showing and pages.
- **Grid** blocks set their blocks out in equal cells, a set number to a
  line; **Columns** (row) blocks size each column by points, % or fr.
- **Data** (left) shows the sample input. Drag a value onto the page to show
  it, a list to make a table of it, or a field of a list onto its table to
  add a column. Edit sample data changes the input the preview uses; Load
  JSON adds another input file as a sample.
- The preview redraws as you type. The stacked-pages button in the toolbar
  repeats every list's items 20 times to check page breaks; the box button
  shows each block's outline.
- Save writes a `.pft` file (one zip with the template and its files); the
  ⋯ menu also saves into a folder, saves the preview as a PDF, or shows the
  template's JSON. Pictures added on the right are packed into `assets/`.

Shortcuts: Ctrl+S save, Ctrl+Shift+S save as, Ctrl+Z / Ctrl+Y undo and redo,
Ctrl+D duplicate, Delete remove, Alt+Up / Alt+Down move, Esc clear the
selection (Cmd on a Mac).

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
| 08-totals | exact decimal totals, discount, tax per rate, round-off, amount in words, totals held at the bottom of the last page; written as PDF/A-3b with the order attached as JSON |
| 09-header-footer | letterhead PDF under every page, first-page and later-page headers, Page X of Y, a taller last-page footer with a reply slip, a watermark (input-short.json fits on one page) |
| 10-invoice | the full GST tax invoice: 42 lines over about three pages, CGST and SGST or IGST by place of supply, HSN tax summary, UPI and e-invoice QR codes, terms, signature, PAID stamp, PDF/A-2b (input-short.json: one page, IGST, paid) |
| 11-barcodes | shipping labels, one per carton: Code 128 tracking number, ITF-14 carton code, EAN-13 and UPC-A codes per item, Code 39 bin, QR link; check digits added when missing |
| 12-signatures | a goods received note with two signature fields: the quality check, signed when rendered with `--sign`, and the stores receipt, left for the receiver to sign |
| 13-from-pdf | a two-page supplier form made into a template by `pagefern-render import`: each PDF page as that page's background, its 15 fields filled from nested data, comb boxes for GSTIN, PAN and IFSC, check boxes, radio buttons and its signature field |
| 14-layout | a weekly report laid out with a full-width title band, a 30%/70% row, a grid of six rounded cards, product cards two to a line and a centred half-width sign-off |
| 15-service-invoice | for freelancers and agencies: hours or fixed fees, SAC codes, GST only when the seller has a GSTIN, TDS the client deducts, amount payable in words, UPI QR (input-freelancer.json: no GST) |
| 16-proforma-invoice | a proforma before supply: valid-until date, advance to pay now and balance on delivery, delivery terms, UPI QR for the advance (input-interstate.json: IGST, no advance) |
| 17-export-invoice | a commercial invoice for export: IEC, consignee and notify party, ports, vessel, Incoterms, HS codes, packages and weights, freight and insurance, LUT line, SWIFT details, declaration (input-air.json: air freight in EUR) |
| 18-credit-note | a GST credit note against an earlier invoice: reason, lines returned, tax reversed by rate, amount credited in words (input-price.json: a price cut, IGST) |
| 19-retail-receipt | an 80 mm till receipt: GST-inclusive prices, discount, rounded total, change, GST included by rate, QR code (input-cafe.json: no GSTIN, cash) |
| 20-vat-invoice | a UK or European VAT invoice in any currency: VAT and company numbers, VAT by rate, IBAN and sort code (input-eu.json: EUR, reverse charge) |

## Ready-to-use invoices and themes

Samples 10 and 15 to 20 are invoices you can use as they are: put your own
data in the input format of the sample (`pagefern-render sample DIR` prints
it) and render. Each comes in five themes that change colours, fonts and
the header and table styling without touching the data:

| Theme | Looks like |
| --- | --- |
| classic | teal accents, a filled table header, sans-serif (the default) |
| ink | black and grey for plain printing, serif headings, a ruled table header; the receipt uses a typewriter font |
| navy | a navy banner across the top, gold totals, serif headings |
| forest | deep green, a soft table header and light row stripes |
| sunset | warm coral on a light peach banner, with roomier margins |

    pagefern-render themes templates/samples/15-service-invoice
    pagefern-render render templates/samples/15-service-invoice --data my-invoice.json --theme navy -o invoice.pdf

In the designer, open one from Templates > Start from an example and pick a
theme under Theme with nothing selected. A template sets its own default
with `"theme": "navy"`.

How themes work: a template names its colours under `colors` and uses them
as `"@accent"` wherever a colour goes. Each entry in `themes` can change
those colours, merge keys into named `styles` (a font, a size; null removes
a key), replace `vars` (the invoices use `$banded` to switch the banner on)
and set the page `margin`. To change the invoice themes, edit
tools/invoices.py and run `python3 -I templates/tools/invoices.py`.

Expression quick reference (the plan has the full grammar):

    {{ customer.name }}                     a path in the input
    {{ l.qty * l.rate | currency }}         arithmetic, then a filter (| binds last)
    {{ invoice.po_number ?? '—' }}          a default for null or missing
    {{ $number }} of {{ $count }}           position in the list being repeated
    {{ $page }} of {{ $pages }}             page numbers (headers, footers, fixed)
    {{ $acc.amount.to_date }}               running total to the end of this page
    sum(lines, @.qty * @.rate)              @ is each item inside a list function
    $grand_total                            a value from vars
