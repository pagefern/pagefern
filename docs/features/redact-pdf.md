---
layout: feature
feature_page: true
order: 91
title: Redact a PDF for free, offline
description: >-
  Black out names, numbers, signatures and pictures in a PDF so they are removed from the
  file for good, not just hidden. Find and redact every match, and remove hidden
  information too. Free and open source for Windows, macOS and Linux.
permalink: /features/redact-pdf/
eyebrow: Edit
h1: Redact a PDF
crumb: Redaction
lede: >-
  A black box drawn over text only hides it: the words are still in the file, and anyone can
  copy them out. Redacting in Pagefern takes what you mark out of the file, then draws the
  box, so what is under it can't be found, copied or recovered.
summary: Black out text, pictures and fields for good, and remove hidden information.
screenshot:
  image: redact-marks
  alt: "An employee record in Pagefern with a tax number and a bank account marked for redaction, and the Redact options in the edit pane."
keywords: redact PDF, PDF redaction free, black out text in PDF, remove sensitive information from PDF, redact PDF offline, open source PDF redaction, permanently remove text from PDF, redact PDF without Acrobat, remove PDF metadata
covers:
  - Redaction
steps_title: How to redact a PDF
steps:
  - Open the PDF and press **Redact** in the Tools tab of the edit pane.
  - Drag over anything you want to remove. Each mark shows as a dark box with a red edge; click a mark to drop it.
  - "To mark a name or number everywhere it appears, type it under **Find and mark** and press **Mark all**."
  - "Choose black or white boxes, and tick what hidden information to remove as well: document details, attached files, scripts."
  - "Press **Apply** to redact and save, or **Redact marked areas** to redact first and save later. Use **Save as** to keep the original."
faq:
  - q: Is redacted text really gone from the file?
    a: Yes. Letters under a mark are taken out of the page's text, even letters that only touch its edge and invisible text such as a scan's searchable layer, so they can't be found, selected or copied. The file is then saved in full, so the old bytes don't keep them.
  - q: What else is removed under a mark?
    a: Picture pixels under it are painted the box's colour, drawings and grouped parts that lie wholly inside it are removed, and comments, highlights, links and form fields that touch it are removed, with a form field's value.
  - q: What hidden information can it remove?
    a: The document's title, author, subject, keywords, the program that made it and its XML metadata; files attached to the document or its pages; and scripts and actions that run by themselves or start other programs. It also removes page thumbnails and programs' private copies of the pages, which could still show what was redacted.
  - q: Can I redact a scanned page?
    a: Yes. The scan's pixels under the mark are painted over. To find words on a scan with Find and mark, make it searchable first; its invisible text under a mark is removed too.
  - q: Can I undo a redaction?
    a: 'Until you save, yes: Undo brings it back. Once saved, what was redacted is no longer in that file, so keep the original with Save as if you might need it.'
  - q: Is this the same as Cover area?
    a: Cover area hides something under matching background and removes the page's text and pixels under it, which suits cleaning up a copy. Redact also removes comments, links, form fields and hidden information, and draws a plain box so readers can see that something was taken out.
  - q: What happens to digital signatures?
    a: Redacting changes what was signed, so the file is saved in full and its signatures no longer hold. The save tells you when this happens.
  - q: Can I redact from a script?
    a: Yes. The command-line tool has a redact command that finds and redacts words and areas, and can remove hidden information.
related:
  - /features/cover-remove-pdf-content/
  - /features/ocr-searchable-pdf/
  - /features/private-offline-pdf-editor/
  - /features/pdf-command-line-tool/
---
## What redaction removes

Under each area you mark, {{ site.product_name }}:

- **takes the letters out of the page's text**, counting any letter whose box touches the
  mark, so no half letter is left at the edge. Invisible text, such as the searchable layer
  of a scan, goes too;
- **paints picture pixels** under the mark in the box's colour, in the picture itself;
- **removes drawings, shadings and grouped parts** that lie wholly inside the mark;
- **removes comments, highlights, links and form fields** that touch the mark, and a removed
  field's value is taken out of the form;
- **draws a black or white box** over the mark.

When you save, the file is written in full, objects nothing uses any more are left out, and
page thumbnails and programs' private copies of the pages are removed, so nothing of the
redacted content stays behind in the file.

## Find and mark

Type a name, account number or any phrase under **Find and mark** and press **Mark all**.
Every match on every page is marked, a little larger than the words, and you can check each
mark on the page, drop the ones you don't want and add your own before redacting.

## Remove hidden information

A PDF can carry information that isn't on any page. Tick what to remove along with the
redaction, or on its own:

- **Document details:** title, author, subject, keywords, the program that made the file,
  and its XML metadata.
- **Attached files:** files attached to the document or to its pages.
- **Scripts and actions:** JavaScript, and actions that run by themselves when the file is
  opened or start other programs.

## From scripts

```bash
# Redact every "Priya Raman" and one area on page 2, and remove the document details
pe-cli redact record.pdf redacted.pdf --find "Priya Raman" --area 2:72,140,200,18 --remove details

# White boxes, and remove everything hidden as well
pe-cli redact record.pdf redacted.pdf --find "ABCDE1234F" --white --remove all
```

Areas are in points from the top-left corner of the page as shown. The command prints how
many areas it redacted on each page and always writes a fresh, complete file.

## Good to know

- Drawn lines that only cross the edge of a mark stay, under the box.
- Text inside a grouped part that only partly lies under a mark is refused, so nothing is
  left half removed; mark the whole group instead.
- Bookmark titles and accessibility tags are not changed. Check them if they name what you
  redact.
- Password-protected PDFs can't be redacted yet.
