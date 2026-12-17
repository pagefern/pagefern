---
layout: feature
feature_page: true
order: 40
title: Sign a PDF with a drawn or typed signature
description: >-
  Sign PDFs for free: draw your signature, type it in a handwriting font or use a
  photo of it, then place it on the page. Initials too. Open source, offline, for
  Windows, macOS and Linux.
permalink: /features/sign-pdf/
eyebrow: Edit
h1: Sign a PDF
crumb: Sign PDF
lede: >-
  Sign a contract, lease, consent form or delivery note without printing and scanning it.
  Make your signature once, place it where it belongs, and keep it for next time if you
  like. Everything stays on your computer.
summary: Draw, type or photograph your signature and place it on the page.
screenshot:
  image: sign-place
  alt: "A drawn signature being placed on a page in Pagefern, with the signature pad and ink colours in the edit pane."
keywords: sign PDF, sign PDF free, electronic signature PDF, add signature to PDF, draw signature on PDF, initials PDF, sign PDF offline
covers:
  - Visual signatures
steps:
  - Open the PDF and press **Sign**. Choose **Initials** instead if you only need initials.
  - "Make the signature: draw it on the pad with the mouse, a trackpad or a pen; type your name in a handwriting font; or use a photo of your signature on paper."
  - Pick black, blue or dark blue, and a fine, medium or bold line for a drawn signature.
  - Press **Place signature on the page**, drag the signature into position and drag a corner to resize it.
  - Press **Place signature** or Enter, then save.
faq:
  - q: Is this a legally binding signature?
    a: It is a visual signature, a picture of your hand placed on the page, like signing a printed copy. Whether that is enough depends on the document and where you are. For a signature that proves who signed, sign with a digital certificate as well, which the app also does.
  - q: Do I have to draw my signature every time?
    a: No. Tick Keep this signature for next time and it is remembered on this computer only. Use saved signature places it again.
  - q: Will my signature look blurry when printed?
    a: Drawn and typed signatures are stored as vector ink, so they stay sharp at any zoom and print size. A photo of a signature is stored as a picture with its paper made see-through.
  - q: Does signing send my document anywhere?
    a: No. The document and your signature stay on your computer and are never uploaded.
  - q: Can I sign a PDF that someone already signed digitally?
    a: Yes. Saving appends your changes and leaves the signed bytes untouched, so the existing digital signature stays valid for the part that was signed.
related:
  - /features/digital-signature-pdf/
  - /features/fill-pdf-forms/
  - /features/add-image-to-pdf/
  - /features/save-signed-pdf/
---
## Three ways to make your signature

- **Draw it.** Sign on the pad with a mouse, trackpad or pen, in a fine, medium or bold
  line.
- **Type it.** Type your name and it is written in a handwriting font found on your
  computer, or in a TrueType or OpenType font file you choose.
- **Use a photo.** Take a picture of your signature on paper. The paper around it is made
  see-through, so only the ink lands on the document.

Choose black, blue or dark blue ink. The same tools make your **initials** for documents
that ask you to initial each page.

## Place it exactly where it belongs

The signature appears on the page in a box you can drag into place and resize from a
corner. It keeps its shape as you resize it. When it sits on the line, press Place signature. Drawn
and typed signatures are stored as vector ink, so they stay crisp when someone zooms in or
prints the document.

## Keep it for next time

Tick **Keep this signature for next time** and the app remembers it on this computer
only. Next time, **Use saved signature** puts it straight on the page. Changed your mind
about where it goes? Pick it in the [edit history]({{ '/features/undo-edit-history/' | relative_url }})
and move or resize it.

## Visual signatures and digital signatures

What you place here is a visual signature: a picture of your hand, the same as signing a
printed page. It does not add a cryptographic certificate to the file; for that, use
**Sign with a certificate…** in the same pane.

When a PDF already carries a digital signature, {{ site.product_name }} keeps it intact. Saving
appends your changes to the end of the file and leaves the signed bytes exactly as they
were. Read more about [saving signed PDFs safely]({{ '/features/save-signed-pdf/' | relative_url }}).

To prove who signed and show any later change, add a certificate signature as well: see
[signing with a digital certificate]({{ '/features/digital-signature-pdf/' | relative_url }}).
