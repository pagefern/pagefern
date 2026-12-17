---
layout: feature
feature_page: true
order: 100
title: Edit a scanned PDF, pixel for pixel
description: >-
  Edit scanned PDFs: type new words that match the scan's font and blur, copy and move
  parts of a scan and cover marks with its own paper. Free, open source, for Windows,
  macOS and Linux.
permalink: /features/edit-scanned-pdf/
eyebrow: Edit
h1: Edit a scanned PDF
crumb: Edit scanned PDFs
lede: >-
  A scan is a photo of paper, so ordinary text editing doesn't work on it. Instead, type
  new words with smart text, which copies the font and clarity of a sample, copy parts of
  the page and cover what you don't want with the scan's own pixels, so every change keeps
  the grain, blur and colour of the original.
summary: Type matching words, and copy and cover parts of a scan with its own pixels.
screenshot:
  image: smart-text
  alt: "Smart text in Pagefern matching the font of a line on a scanned page, with the searchable font list open."
keywords: edit scanned PDF, match font in PDF, add text to scanned PDF, edit scanned document, scanned PDF editor, copy part of PDF page, move text in scanned PDF, clean up scanned PDF
covers:
  - Edit scanned pages
  - Match the font automatically
  - Copy part of a page
steps:
  - Press **Copy area** and pick a shape. Drag around the part of the page you want to copy.
  - An orange copy appears beside it. Drag it into place, and drag its corners to resize it (Shift stretches it freely).
  - Zoom in as far as you like to line it up. Positions are kept in page units, so zooming never moves anything.
  - Press **Place copy** or Enter. To hide something, use **Cover area** the same way.
faq:
  - q: Can I retype text in a scanned PDF?
    a: Not directly. A scan has no text, only pixels. Cover the old words with the scan's own paper, then type the new words with Smart text, which matches the font, size, colours and blur of a sample you pick. You can also copy letters, words or lines from elsewhere on the scan.
  - q: How does smart text find the font?
    a: It compares the letters in your sample with the common system fonts first, such as Arial, Times New Roman and Calibri, then with every font installed on your computer if none of those is a sure match, and picks the closest. If the closest is still not a sure match, it warns you that the font may not be right. It then measures the scan's blur, grain and ink spread. Nothing is sent anywhere and no AI model is used. You can search the font list for any installed font and fine-tune every part with sliders.
  - q: Will my edits look different from the rest of the scan?
    a: Copies take whole pixels of the scan, one to one, and put them back on the scan's own pixel grid, so grain, blur and colour stay the same as the original.
  - q: Does it work on PDFs that aren't scans?
    a: Yes. On a page made of real text and lines, the copy is the drawing itself, so it stays sharp at any zoom and its text can be searched and selected.
  - q: Can I make a scanned PDF searchable?
    a: Yes. Press **Make searchable** in the Pages tab and Pagefern reads the words on your computer and puts them under the scan as invisible text.
related:
  - /features/cover-remove-pdf-content/
  - /features/add-image-to-pdf/
  - /features/add-text-to-pdf/
  - /features/compress-scanned-pdf/
---
## What you can do

- **Move or repeat part of a page:** copy a word, a line, a box or a stamp and place it
  somewhere else, at any size.
- **Fix a scanned form or letter:** copy a correct digit over a wrong one, or patch over a
  mark with clean paper from the same scan.
- **Clean up a scan:** cover stains, punch holes and smudges with the scan's own
  background. See [cover and remove content]({{ '/features/cover-remove-pdf-content/' | relative_url }}).
- **Choose the shape:** rectangle, rounded rectangle, oval or freehand.

## Type new words that match the scan

Choose **✨ Smart text** and drag a box around a line or two of the scan's text. Pagefern
finds the closest installed font and the size, ink and paper colours, then measures how
blurry and grainy the scan is, how heavily the ink spread and the scan's resolution. Type
your words and press **Place on page**: they appear under the sample in the same look.
Drag them anywhere and resize them, and use the sliders to fine-tune the font, size,
colours, blur, ink spread, grain and scan dpi. Typing what the sample says makes the font
match surer. Common system fonts such as Arial, Times New Roman and Calibri are tried
first, the font list has a search box that finds any installed font, and a warning shows
when the font found may not be right. On a page of typed text, smart text starts from the
font named in the file.

## Exact copies

How the copy is made depends on what is on the page:

- **On a scan,** the copy takes whole pixels of the scan, one to one, and puts them back on
  the scan's own pixel grid. Grain, blur and colour are unchanged, so the edit doesn't stand
  out.
- **On a page of real text and lines,** the copy is the drawing itself. It stays as sharp
  as the original at any zoom, and its text can be found and selected. Letters cut by the
  edge of the area are still found whole by search.
- **On a page that mixes pictures and drawing,** the copy is made as a high-resolution
  picture.

Copies and covers stay editable from the [edit history]({{ '/features/undo-edit-history/' | relative_url }}),
so you can nudge or resize one after placing it.

## Good to know

Scanned pages contain no text, so [Edit text]({{ '/features/edit-pdf-text/' | relative_url }}) and
highlighting don't apply to them. To write something new on a scan, use smart text, or
[Add text]({{ '/features/add-text-to-pdf/' | relative_url }}) for plain text in a standard font.

{% include planned.html title="Match the font automatically" text="Picking a sample of existing text and typing new text that matches its font, size, colour and sharpness is planned." %}

{% include planned.html title="Edit scanned pages" text="Erasing, patching and adding text on scanned pages in a font and texture that match the scan is planned." %}

## Make it searchable

[Make the scan searchable]({{ '/features/ocr-searchable-pdf/' | relative_url }}) so its words
can be found, selected and copied. The words are read on your computer and the page looks
the same.

## Compress the scan

Scanned files are often far bigger than they need to be.
[Compress scanned PDFs]({{ '/features/compress-scanned-pdf/' | relative_url }}) stores the page
pictures again at the resolution they are shown at, usually making the file many times
smaller while it stays easy to read.
