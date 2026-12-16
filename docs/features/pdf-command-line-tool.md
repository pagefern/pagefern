---
layout: feature
feature_page: true
order: 160
title: PDF command-line tool for scripts
description: >-
  Inspect, render, extract text, search, list and fill form fields and apply edits to PDFs
  from scripts with the bundled command-line tool. Free and open source for Windows,
  macOS and Linux.
permalink: /features/pdf-command-line-tool/
eyebrow: Private and open
h1: A PDF command-line tool for scripts
crumb: Command-line tool
lede: >-
  Automate PDF work: fill the same form for a list of people, pull the text out of a folder of
  reports or turn pages into images. The command-line companion uses the same engine as the
  desktop app.
summary: Render, extract text, search, fill forms and edit PDFs from scripts.
keywords: PDF command line tool, fill PDF form from command line, extract text from PDF command line, render PDF to PNG, batch edit PDF, PDF CLI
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
| `edit` | Fills fields, replaces text, rewrites paragraphs, adds text, highlights, notes, rotates pages, copies and covers areas, adds pictures and signatures |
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
```

`edit` appends its changes to the input, so the original bytes stay as they were, unless you
add `--full`. Positions are given in points from the top-left corner of the page. The full
list of options is in the [README on GitHub]({{ site.repository_url }}#command-line-tool).

## Good for

- filling the same form for many people from a spreadsheet
- extracting text from a folder of PDFs for search or analysis
- making page previews or thumbnails for a website
- checking whether files carry digital signatures before you change them
