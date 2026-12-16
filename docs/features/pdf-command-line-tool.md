---
layout: feature
feature_page: true
order: 160
title: PDF command-line tool for scripts
description: >-
  Inspect, render, extract text, search, list and fill form fields, apply edits, sign and
  compress PDFs from scripts with the bundled command-line tool. Free and open source for Windows,
  macOS and Linux.
permalink: /features/pdf-command-line-tool/
eyebrow: Offline and open
h1: A PDF command-line tool for scripts
crumb: Command-line tool
lede: >-
  Automate PDF work: fill the same form for a list of people, pull the text out of a folder of
  reports or turn pages into images. The command-line companion uses the same engine as the
  desktop app.
summary: Render, extract text, search, fill forms and edit PDFs from scripts.
keywords: PDF command line tool, compress PDF command line, fill PDF form from command line, extract text from PDF command line, render PDF to PNG, batch edit PDF, PDF CLI
covers:
  - Command-line companion
faq:
  - q: What is the command called?
    a: On Linux the packages install it as pagefern-cli. On Windows and macOS it is pe-cli, next to the app.
  - q: Can it fill in PDF forms?
    a: Yes. List a form's fields with the fields command, then fill them with edit and --fill, giving text for text fields, on or off for check boxes, an option's label for lists and a button's number for radio groups.
  - q: Does it keep digital signatures valid?
    a: Edits are appended to the input file by default, leaving the original bytes as they were. The --full option writes a fresh copy instead and warns that this would break signatures. The info command shows how many digital signatures a file has.
related:
  - /features/fill-pdf-forms/
  - /features/search-copy-pdf-text/
  - /features/merge-split-pdf/
  - /features/digital-signature-pdf/
  - /features/compress-scanned-pdf/
---
## What it can do

| Command | What it does |
|---|---|
| `info` | Page count, title and how many digital signatures the file has |
| `render` | Turns pages into images at the resolution you choose |
| `text` | Prints the text of a page |
| `search` | Finds a phrase in the file, optionally matching case |
| `fields` | Lists a form's fields and their values |
| `paragraphs` | Lists the paragraphs found on a page |
| `edit` | Fills fields, replaces text, rewrites paragraphs, adds text in any installed font and script, highlights, notes, rotates pages, copies and covers areas, adds pictures and signatures, draws lines, arrows, boxes and ovals, and stamps |
| `sign` | Signs a file with a .p12 or .pfx certificate (PAdES), visibly or not |
| `verify` | Lists the digital signatures in a file and checks each one; exits with an error if one no longer matches |
| `redact` | Redacts every match of a phrase and given areas for good, and removes document details, attachments and scripts |
| `ocr` | Makes scanned pages searchable: reads their words offline and adds them as invisible text |
| `compress` | Compresses a scanned PDF (`shrink` works too): pictures are stored again at the resolution they're shown at |
| `fonts` | Lists the installed fonts and the scripts each can write, or, given some words, the fonts that have all their letters |
| `sample` | Makes sample PDFs to try things on, including a form |

## Examples

On Linux the command is `pagefern-cli`; on Windows and macOS it is `pe-cli`, installed next to
the app.

```bash
# Render pages 1 and 3 to 5 as images at 150 dpi
pe-cli render report.pdf --pages 1,3-5 --dpi 150 --out pages/

# Print the text of page 2
pe-cli text report.pdf --page 2

# See a form's fields, then fill them in
pe-cli fields form.pdf
pe-cli edit form.pdf filled.pdf --fill full_name="Grace Hopper" --fill agree=on

# Replace a figure and highlight a word
pe-cli edit invoice.pdf fixed.pdf --replace "1,250=>1,520" --highlight "total"

# Sign with a certificate, with a signature box at the bottom right of page 1,
# then check the signatures (the password is asked for, or read from PE_P12_PASSWORD)
pe-cli sign contract.pdf contract-signed.pdf --p12 me.p12 --reason "Approved" --visible 1
pe-cli verify contract-signed.pdf

# Stamp page 1 APPROVED with a name and date, and circle a figure in red
pe-cli edit invoice.pdf approved.pdf --stamp "1:380,560,48:APPROVED" --stamp-detail "Asha, 16 Dec 2026" \
    --oval 1:430,280,110,26 --ink-color CC2020

# Add a line in Hindi; a font that has the letters is picked, or name one with --font
pe-cli fonts "नमस्ते"
pe-cli edit letter.pdf letter-hi.pdf --add-text "1:72,90:नमस्ते, धन्यवाद" --text-size 14 --text-color 1F3A93

# Redact a name everywhere it appears, and remove the document details
pe-cli redact record.pdf record-redacted.pdf --find "Priya Raman" --remove details

# Make a scanned file searchable (the words are read on your computer)
pe-cli ocr scan.pdf scan-searchable.pdf

# Compress a scan; --colour bw turns typed pages pure black and white
pe-cli compress scan.pdf scan-small.pdf --preset balanced
pe-cli compress letters.pdf letters-small.pdf --colour bw
```

`edit` appends its changes to the input, so the original bytes stay as they were, unless you
add `--full`. Positions are given in points from the top-left corner of the page. The full
list of options is in the [README on GitHub]({{ site.repository_url }}#command-line-tool).

## Good for

- filling the same form for many people from a spreadsheet
- extracting text from a folder of PDFs for search or analysis
- making page previews or thumbnails for a website
- checking whether files carry digital signatures before you change them
- signing a batch of documents with a certificate, or checking signatures in a pipeline
- making a folder of scans searchable
- shrinking a folder of scans before they are archived or emailed
