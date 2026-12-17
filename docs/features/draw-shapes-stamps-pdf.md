---
layout: feature
feature_page: true
order: 55
title: Draw on a PDF and add stamps, free and offline
description: >-
  Draw freehand on a PDF, highlight, add lines, arrows, rectangles and ovals, and stamp pages
  APPROVED, PAID or DRAFT with a name and date, or with a check mark. Free and open source
  for Windows, macOS and Linux.
permalink: /features/draw-shapes-stamps-pdf/
eyebrow: Edit
h1: Draw shapes and stamp a PDF
crumb: Draw and stamp
lede: >-
  Circle a figure, point at a clause with an arrow, box a paragraph, sign off a page with a
  quick scribble, or stamp an invoice PAID with today's date. What you draw becomes part of
  the page, so every PDF reader shows it exactly as you drew it.
summary: Draw freehand, highlight, add lines, arrows, boxes and ovals, and stamp pages.
screenshot:
  image: markup-stamps
  alt: "An invoice in Pagefern with arrows, circles, check marks, freehand ink and a green PAID stamp, with the stamp options in the edit pane."
keywords: draw on PDF, PDF drawing tool, add shapes to PDF, add arrow to PDF, draw rectangle on PDF, circle text in PDF, PDF stamp, approved stamp PDF, paid stamp PDF, add check mark to PDF, freehand PDF, free PDF markup tool
covers:
  - Drawing, shapes and stamps
steps_title: How to draw on a PDF and stamp it
steps:
  - Open the PDF and press **Draw** in the Tools tab of the edit pane.
  - "Pick **Pen**, **Highlighter**, **Line**, **Arrow**, **Rectangle** or **Oval**, then choose the colour, thickness and opacity, and for lines and shapes whether they are dashed or filled."
  - "Drag on the page to draw. Hold Shift for a straight stroke, a line at 45 degree steps, or a square or circle."
  - "To stamp, press **Stamp**, pick a stamp such as APPROVED or PAID (or type your own words, or pick a check mark, cross or dot), and click the page where it goes. Tick **Second line** to add a name or today's date."
  - Press **Apply** to save. Each stroke, shape and stamp is one Undo step.
faq:
  - q: Will other PDF readers show what I draw?
    a: Yes. Lines, shapes and stamps are drawn into the page itself, not added as comments, so every PDF reader and printer shows them the same way, and they can't be hidden or switched off.
  - q: Can I search for the words on a stamp?
    a: Yes. A stamp's words are real text in the page, so APPROVED or PAID can be found with Find and copied like any other words.
  - q: How do I remove something I drew?
    a: Use the **Eraser** in the Draw tool and click a line or shape you drew, or press Undo. You can also pick a stamp in the edit history to move, resize or recolour it.
  - q: What does the highlighter do differently from the pen?
    a: Its broad, see-through stroke darkens the page instead of covering it, so the words under it stay readable, like a highlighter pen on paper.
  - q: Which stamps are there?
    a: APPROVED, NOT APPROVED, DRAFT, FINAL, CONFIDENTIAL, FOR REVIEW, RECEIVED, PAID, COMPLETED, REJECTED, VOID and COPY, in green, red, blue or grey, or any colour you pick. You can type your own words and add a smaller second line, such as a name and date.
  - q: Does drawing keep digital signatures valid?
    a: Save adds your drawings to the end of the file and leaves the signed bytes as they were. A reader may still say the document changed after it was signed, because the page did.
  - q: Can I draw and stamp from a script?
    a: Yes. The command-line tool's edit command takes lines, arrows, rectangles, ovals, freehand strokes and stamps.
related:
  - /features/annotate-pdf/
  - /features/sign-pdf/
  - /features/add-image-to-pdf/
  - /features/pdf-command-line-tool/
---
## Drawing tools

- **Pen:** freehand strokes, smoothed as you draw. Hold Shift for a straight stroke.
- **Highlighter:** a broad, see-through yellow stroke (or any colour) that keeps the words
  under it readable.
- **Line and Arrow:** straight lines, with an arrowhead at the end of an arrow. Hold Shift
  to keep them level, upright or at 45 degrees.
- **Rectangle and Oval:** boxes and ovals, outlined, filled or both. Hold Shift for a square
  or a circle.
- **Eraser:** click a line or shape you drew to take it out.

Every tool has its own colour, thickness from a hairline to an inch, and opacity, and lines
and shapes can be dashed. Each stroke or shape is its own step in the
[edit history]({{ '/features/undo-edit-history/' | relative_url }}), so Undo takes back just
the last one, and a shape's colour and thickness can be changed there later.

## Stamps

Pick a ready-made stamp, type your own words, or choose a check mark, cross or dot. Word
stamps are drawn in capitals in a rounded double frame, like a rubber stamp, and can carry a
smaller second line, filled in with today's date to start with. After you pick a stamp it
appears on the page to drag into place and resize; after that, each click on the page adds it
again, which makes ticking a list quick.

## From scripts

```bash
# Stamp page 1 APPROVED with a name and date
pe-cli edit invoice.pdf approved.pdf --stamp "1:380,560,48:APPROVED" --stamp-detail "Asha, 16 Dec 2026"

# Circle a figure in red, point an arrow at it, and add a check mark
pe-cli edit invoice.pdf marked.pdf --ink-color CC2020 --line-width 2 \
    --oval 1:430,280,110,26 --arrow 1:600,200,545,280 --stamp 1:40,280,18:check
```

Positions are in points from the top-left corner of the page as shown. `--line` and `--arrow`
take two points, `--rect` and `--oval` a corner, width and height, and `--pen` a list of
points. `--fill-color` fills boxes and ovals, and `--dashed` dashes lines and shapes.

## Good to know

- Stamp words can be in any script your computer has a font for, such as Hindi or Tamil.
  Western European words use Helvetica Bold; other scripts use an installed font that has
  the letters. See [any language, including Indian scripts]({{ '/features/indian-scripts-fonts-pdf/' | relative_url }}).
- Drawings become part of the page, so other PDF readers can't move or delete them as
  comments. Move or remove them in {{ site.product_name }} before you save, or reopen a
  stamp from the edit history.
