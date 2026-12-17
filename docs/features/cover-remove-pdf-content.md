---
layout: feature
feature_page: true
order: 90
title: Cover and remove content from a PDF
description: >-
  Hide a stamp, smudge, word or old detail in a PDF with background taken from the
  page itself. The text and pixels underneath are removed, not just hidden. Free
  for Windows, macOS and Linux.
permalink: /features/cover-remove-pdf-content/
eyebrow: Edit
h1: Cover and remove content from a PDF
crumb: Cover and remove content
lede: >-
  Clean up a stamp, a coffee stain, a scanner smudge or an outdated detail so it looks as if
  it was never there. The area is covered with background from a clean part of the same
  page, and what was underneath is removed from the file.
summary: Hide a stamp, smudge or word with matching background and remove what was under it.
screenshot:
  image: cover-area
  alt: "Pagefern covering an area of a scanned page with a patch of clean background taken from elsewhere on the page."
keywords: remove text from PDF, white out PDF, erase part of PDF, remove stamp from PDF, clean scanned PDF, hide text in PDF, cover content in PDF
covers:
  - Cover and remove content
steps:
  - Press **Cover area** and pick a shape: rectangle, rounded rectangle, oval or freehand.
  - Drag around what you want to hide. An orange patch appears beside it.
  - Drag the patch onto clean background. The page shows the area covered with that background as you move it.
  - Add more patches with **+ Patch** for a varied texture, and set Smoothing to blend the edges.
  - Press **Cover** or Enter, then save.
faq:
  - q: Is the covered text really gone, or only hidden?
    a: It is removed from the page. Letters under the area leave the page's text, so they can't be found, selected or copied, and the pixels of pictures under the area are painted over.
  - q: Why not just draw a white box?
    a: A white box shows on coloured or grainy paper and leaves the text underneath in the file. Covering with background from the page matches the paper and removes what was underneath.
  - q: Is this the same as redaction?
    a: Not fully. It removes the page's own text and image pixels under the area, but not notes, links or form fields there, and it does not clean the file's metadata. For that, use Redact, which removes all of these and draws a plain box.
  - q: What happens to a digital signature when I cover something?
    a: A file with a covered area is always saved in full, so the old bytes can't keep the removed content. On a signed file that breaks the signature, and the save tells you so.
related:
  - /features/redact-pdf/
  - /features/edit-scanned-pdf/
  - /features/save-signed-pdf/
  - /features/undo-edit-history/
---
## What you can do

- **Remove a stamp, seal or handwritten mark** from a copy of a document.
- **Clean up scans:** coffee stains, smudges, punch holes and scanner edges.
- **Take out an outdated detail,** such as an old price, address or date, before you add
  the new one with [Add text]({{ '/features/add-text-to-pdf/' | relative_url }}).
- **Hide words before you share a copy,** and have them removed from the page's text.

## Background that matches the page

A plain white box stands out on cream paper, a coloured form or a grainy scan. Instead,
{{ site.product_name }} fills the area with background taken from a clean spot on the same page,
which you choose by dragging an orange patch.

- A patch smaller than the area **repeats to fill it.** Each repeat is taken from a
  different spot inside the patch and every other one is mirrored, so no obvious grid shows.
- **+ Patch** adds more patches from other clean spots, and the repeats mix them.
- **Smoothing** blends the seams between repeats and the edge of the area into the page.
- On a scan, patches are cut from the scan's own pixels on its pixel grid, so the cover has
  the same grain and sharpness as the paper around it.

You see the result live as you move the patch. After covering, you can reopen the cover
from the [edit history]({{ '/features/undo-edit-history/' | relative_url }}) to move it, reshape it or
change its patches.

## Removed, not just hidden

Covering changes the page itself. Letters under the area are taken out of the page's text,
while the letters around them keep their places, so the covered words can't be found by
search, selected or copied. Pixels of pictures under the area are painted over. A document
with a covered area is always saved in full, so the old bytes can't keep the removed
content.

## Good to know

- Notes, links and form fields that lie under the area are not removed, and the file's
  metadata is not cleaned. To remove those too, use
  [Redact]({{ '/features/redact-pdf/' | relative_url }}).
- Text inside a grouped object, and pictures in formats the PDF engine can't rewrite, are
  refused rather than left half-removed.
- Because a covered document is saved in full, covering something in a digitally signed
  file breaks its signature. The save tells you when this happens.
