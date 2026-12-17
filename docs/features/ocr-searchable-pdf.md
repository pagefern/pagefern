---
layout: feature
feature_page: true
order: 102
title: Make scanned PDFs searchable with offline OCR
description: >-
  Turn scanned PDFs into searchable PDFs, offline and free. Pagefern reads the words on
  each page on your own computer and puts them under the scan as invisible text. Open
  source for Windows, macOS and Linux.
permalink: /features/ocr-searchable-pdf/
eyebrow: Scans
h1: Make scanned PDFs searchable
crumb: Searchable scans (OCR)
lede: >-
  A scanned page is a picture, so you can't search it or copy from it. Pagefern reads the
  words in the picture on your own computer and lays them under the page as invisible
  text, so search, selection and copying work while the page looks exactly the same.
summary: Read the words in scanned pages offline and make them searchable and copyable.
screenshot:
  image: ocr-find
  alt: "A scanned lease agreement in Pagefern with the word Bangalore found and highlighted after the scan was made searchable."
keywords: OCR PDF, make scanned PDF searchable, searchable PDF, OCR PDF offline, free OCR software, open source OCR PDF, text recognition PDF, copy text from scanned PDF, OCR without upload
covers:
  - Searchable scans (OCR)
steps_title: How to make a scanned PDF searchable
steps:
  - Open the scanned PDF.
  - "Open the **Pages** tab of the edit pane and press **Make searchable** under Document."
  - "Choose **All pages** or just this page. Pages that already have text are skipped unless you untick the box."
  - "Press **Make searchable**. Each page takes about a second; **Stop** ends it early and keeps the pages already read."
  - "Search with Ctrl+F (Cmd+F), select and copy as in any PDF, and **Save** to keep the text layer."
faq:
  - q: Are my scans uploaded to be read?
    a: No. The text recognition models are built into the app and run on your computer, with or without an internet connection. Nothing about the page or its words leaves your computer.
  - q: Which languages can it read?
    a: Printed and typed English and other languages written in the Latin alphabet, digits and punctuation, and Chinese. For now the text layer keeps letters of Western European languages (including accents such as é, ü and ñ); other letters are left out. Handwriting is not read well.
  - q: Does the page change how it looks?
    a: No. The words are added as invisible text under the picture, so the page prints and displays exactly as before. Only search, selection and copying change.
  - q: How accurate is it?
    a: Clean typed and printed pages are usually read word for word. Faint, skewed, very small or low-resolution scans give more mistakes, and stamps or pictures can sometimes be taken for words. Each word is placed where it is drawn on the page, so a search highlights the right spot.
  - q: Can I undo it?
    a: Yes. Making pages searchable is one step in the edit history, so Undo removes it, and nothing is written to the file until you save.
  - q: What happens to digital signatures?
    a: Save adds the text layer to the end of the file, so earlier signatures still cover exactly what was signed; the signature check then notes that the file changed after signing. The dialog reminds you of this on signed files.
  - q: Can I do it from a script?
    a: Yes. The command-line tool has an ocr command that makes a whole file, or chosen pages, searchable.
related:
  - /features/search-copy-pdf-text/
  - /features/compress-scanned-pdf/
  - /features/edit-scanned-pdf/
  - /features/pdf-command-line-tool/
---
## What {{ site.product_name }} does

For each page you choose, {{ site.product_name }}:

- **draws the page at 200 dots per inch**, or less for very large pages, so small print is
  clear without wasting time;
- **finds every line of text** on it and **reads the words**, using the PP-OCRv4 text
  detection and recognition models from the PaddleOCR project, which are built into the
  app and run by a pure Rust engine;
- **finds the gaps between words in the picture itself**, so words don't run together when
  you copy them;
- **adds each word as invisible text** over the place it is drawn, sized and slanted to fit,
  so a search highlights the word on the scan and a selection follows the lines.

Pages that already contain text are skipped, so running it again, or on a document that is
partly scanned, doesn't add a second copy of the words.

## Compress as well

Making a scan searchable adds very little to the file. If the scan itself is large,
[compress it]({{ '/features/compress-scanned-pdf/' | relative_url }}) too: compressing
stores the pictures again and keeps the text layer.

## From scripts

```bash
# Make every scanned page searchable
pe-cli ocr scan.pdf searchable.pdf

# Only pages 1 and 3 to 5, reading them even if they already have text
pe-cli ocr scan.pdf searchable.pdf --pages 1,3-5 --force
```

The command prints how many lines and words it read on each page. Add `--full` to write a
fresh, compact file instead of adding the text to the end of the original.

## Good to know

- Handwriting, very faint print and unusual decorative fonts are read poorly.
- Letters outside Western European languages are not added to the text layer yet, so text
  read from scans in Indian and other scripts isn't searchable. Text you type in those
  scripts with Add text is.
- Pages turned sideways in the scan should be turned upright first with **Turn pages**.
