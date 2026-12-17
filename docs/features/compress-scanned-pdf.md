---
layout: feature
feature_page: true
order: 105
title: Compress scanned PDFs and make them smaller
description: >-
  Make scanned PDFs many times smaller, offline and free. Page pictures are stored again
  at the resolution they are shown at, as JPEG or lossless black-and-white fax coding.
  Open source for Windows, macOS and Linux.
permalink: /features/compress-scanned-pdf/
eyebrow: Save
h1: Make scanned PDFs smaller
crumb: Compress scanned PDFs
lede: >-
  A few scanned pages can easily come to tens of megabytes, too big to email or upload.
  Pagefern stores the page pictures again at the size they are shown, and the file
  usually becomes many times smaller while it stays just as easy to read.
summary: Make scanned and image-heavy PDFs many times smaller, on your own computer.
screenshot:
  image: compress
  alt: "The Compress dialog in Pagefern offering High quality, Balanced and Smallest for a 48.3 MB scanned PDF."
keywords: compress scanned PDF, reduce PDF size, make PDF smaller, shrink PDF offline, compress PDF open source, reduce scanned PDF file size, PDF compressor free, compress PDF for email
covers:
  - Compress scanned PDFs
steps_title: How to compress a PDF
steps:
  - Open the PDF. Any changes you've made go into the smaller copy too.
  - "Open the **Pages** tab of the edit pane and press **Compress** under Document."
  - "Pick **High quality**, **Balanced** or **Smallest**, and a colour setting."
  - "Press **Compress and save as…** and choose where the copy goes. It opens when it's ready, and the status bar shows how much smaller it got."
faq:
  - q: Does it change my original file?
    a: No. The smaller version is saved as a new file and the original stays exactly as it was. If no setting makes the file smaller, nothing is saved.
  - q: How much smaller will my file get?
    a: It depends on how the scan was stored. Scans saved at high resolution or without lossy compression often shrink by 80 to 99 percent. A file that is mostly text and drawings, or was already compressed well, shrinks little or not at all.
  - q: Will the text still be sharp?
    a: Balanced keeps 200 dots per inch, which reads cleanly on screen and in print. High quality keeps 300. Smallest uses 150, where very small print gets a little soft. Black and white uses 300 dots per inch for typed pages, which keeps letter edges crisp.
  - q: Is the text layer of an OCR'd scan kept?
    a: Yes. Only pictures are stored again. Text, fonts, links, form fields, notes and bookmarks stay as they are, so a searchable scan stays searchable.
  - q: What happens to digital signatures?
    a: The smaller copy is a new file, so signatures in it no longer hold. The app warns you first; sign the smaller copy again if you need a signature.
  - q: Are my files uploaded anywhere?
    a: No. Compressing runs on your computer and your files are never uploaded. The app sends only anonymous usage counts, such as that Compress was used.
related:
  - /features/edit-scanned-pdf/
  - /features/save-signed-pdf/
  - /features/pdf-command-line-tool/
---
## Why scans are so big

A scanned page is a picture. Scanners and phone apps often store it at 300 to 600 dots per
inch, in full colour, and sometimes with lossless compression meant for diagrams rather
than photos. A page that only needs 200 dots per inch of grey to read clearly can end up
ten or a hundred times bigger than it needs to be.

## What {{ site.product_name }} does

For every picture on every page, {{ site.product_name }} works out the size it is actually
shown at, then:

- **resamples it** to the resolution of the setting you chose, if it is stored sharper than
  that. Pictures that are already smaller keep their resolution.
- **stores colour pictures that have no real colour as greyscale**, such as a colour scan
  of a black-and-white letter.
- **stores photos and grey scans as JPEG** at a quality matched to the setting.
- **stores black-and-white pictures with CCITT Group 4**, the compact, lossless coding fax
  machines use, which every PDF reader understands.

A picture is only replaced when the new copy is clearly smaller. Embedded page thumbnails
and unused objects are dropped, and uncompressed parts of the file are compressed.

## The settings

| Setting | Resolution | Good for |
|---|---|---|
| High quality | 300 dpi | Keeping scans that are hard to tell from the original |
| Balanced | 200 dpi | Most scans: sharp on screen and in print |
| Smallest | 150 dpi | Emailing and uploading where size limits are tight |

The colour setting can stay on **Automatic** (grey where there's no colour), keep every
picture in colour, turn everything grey, or make whole-page scans **pure black and white**.
Black and white is the smallest of all for typed or printed pages, but not for photos,
stamps or coloured highlights.

## From the command line

The same engine is in the command-line tool:

```sh
pe-cli compress scan.pdf scan-small.pdf --preset small
pe-cli compress letters.pdf letters-small.pdf --colour bw
```

`--dpi` and `--quality` set the numbers directly. See the
[command-line tool]({{ '/features/pdf-command-line-tool/' | relative_url }}) page.

## Good to know

- Pictures with transparency masks, colour-key masks or unusual colour spaces (such as
  CMYK) are left as they are. So are pictures already stored as JPEG 2000 or JBIG2.
- Pictures on a page whose drawing instructions can't be read in full are left alone, so
  nothing is ever shrunk below the size it is shown at.
- Encrypted files need to be saved without a password first.
