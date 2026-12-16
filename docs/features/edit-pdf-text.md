---
layout: feature
feature_page: true
order: 10
title: Edit text in a PDF, free and open source
description: >-
  Change the words already in a PDF. Click a line or paragraph, retype it, and it
  keeps the original font, size and colour and rewraps to fit. Free for Windows,
  macOS and Linux.
permalink: /features/edit-pdf-text/
eyebrow: Edit
h1: Edit the text in a PDF
crumb: Edit PDF text
lede: >-
  Fix a typo, change a date or rewrite a whole paragraph in a PDF without going back to
  the original document. Click the text, retype it, and it stays in the same font, size
  and colour, wrapped to the same width.
summary: Retype a line or paragraph in its own font, size and colour.
keywords: edit PDF text, change text in PDF, PDF text editor, fix typo in PDF, rewrite paragraph in PDF, free PDF editor
covers:
  - Edit the text on the page
steps:
  - Open the PDF and press **Edit text** in the edit pane.
  - Click the line or paragraph you want to change. A paragraph opens as one block.
  - Type your changes. Press Enter for a new line inside a paragraph.
  - Press Ctrl+Enter (Cmd+Enter on a Mac) or click outside the box to keep the change. Esc cancels.
  - Save with Ctrl+S (Cmd+S). Your change can be undone at any time, even after saving.
faq:
  - q: Can I edit the existing text in a PDF, not just add new text on top?
    a: Yes. The edit replaces the document's own text, so the old words are gone from the page and from search, and the new words can be searched, selected and copied like any other text.
  - q: Will the edited text match the rest of the document?
    a: It is written in the same font, size and colour as the text you clicked, and a paragraph rewraps to its original width, so it lines up with the text around it.
  - q: Why does the app warn that some letters may show as boxes?
    a: Many PDFs embed only the letters they used. If you type a letter that is missing from the file's copy of the font, the app names it before you keep the change, so you can choose different wording.
  - q: Can I edit text in a scanned PDF this way?
    a: No. A scan is a picture of a page, with no text to retype. For scans, copy and cover parts of the page instead; see the page on editing scanned PDFs.
related:
  - /features/add-text-to-pdf/
  - /features/edit-scanned-pdf/
  - /features/undo-edit-history/
---
## What you can do

- **Fix a typo or a wrong number** in a contract, invoice, report or form without
  asking for a new copy.
- **Change names, dates and amounts** in a line of text and keep the layout as it was.
- **Rewrite a whole paragraph.** It opens as one block of text, and when you keep it,
  the lines rewrap to the paragraph's width, so a longer or shorter sentence still fits
  neatly.
- **Keep the document's look.** New words use the font, size and colour of the text you
  clicked, so the page reads as if it was always written that way.

## How it works

{{ site.product_name }} finds the paragraphs on a page by looking for lines that share one font,
size and colour. When you click one, it opens for editing. When you keep the change, the
old text is removed from the page and the new text is written in its place, using the
font that the PDF already carries.

Fonts embedded in a PDF often hold only the letters the document used. If you type a
letter the file's font doesn't have, the editor tells you which letters may show as empty
boxes before you keep the change, so there are no surprises when someone else opens the
file.

## Good to know

- A word in bold or italics inside a paragraph uses a different font, so it is edited on
  its own, as a separate piece of text.
- Lines that mix several styles are not edited as one paragraph yet.
- Scanned pages have no text to edit. See [edit scanned PDFs]({{ '/features/edit-scanned-pdf/' | relative_url }}).
- Every edit is listed in the edit history, where you can [reopen and change it later]({{ '/features/undo-edit-history/' | relative_url }}).
- To write new text where there was none, use [Add text]({{ '/features/add-text-to-pdf/' | relative_url }}).

{% include planned.html title="More fonts and scripts" text="Writing in any installed font, including Indian and other non-Latin scripts, is planned." %}
