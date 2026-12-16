---
layout: feature
feature_page: true
order: 140
title: Edit a signed PDF and keep its signature valid
description: >-
  Saving appends your changes and leaves the original bytes untouched, so digital
  signatures stay valid and a failed save never damages your file. Free and open source.
permalink: /features/save-signed-pdf/
eyebrow: Save safely
h1: Save safely, and keep digital signatures valid
crumb: Safe saving
lede: >-
  Add a note, fill a field or sign a page in a PDF that someone already signed digitally,
  and the existing signature still checks out. Saving is also built so that a crash or a
  full disk can't leave you with a broken file.
summary: Appended saves keep digital signatures valid; a failed save never harms the file.
keywords: edit signed PDF, keep digital signature valid, PDF signature invalid after editing, incremental save PDF, safe PDF save, PDF editor signed documents
covers:
  - Saves that can't damage your file
  - Keeps digital signatures valid
faq:
  - q: Why does a digital signature break when a PDF is edited?
    a: A digital signature covers the exact bytes of the file when it was signed. Rewriting the file changes those bytes, so the signature no longer matches.
  - q: How does this app keep the signature valid?
    a: Save adds your changes to the end of the file and leaves the original bytes exactly as they were, so the signed part is unchanged and the signature still matches it. Signed files are always saved this way, even with Save As.
  - q: Will other readers mention my changes?
    a: They may. Readers that check signatures can show that changes were added after signing, which is how appended changes are meant to be reported.
  - q: Is there anything that breaks the signature?
    a: Covering content. A file with a covered area is always saved in full so the removed content can't stay in the old bytes, which breaks an existing signature. The save tells you when this happens.
  - q: Can a failed save damage my PDF?
    a: No. The new version is written to a temporary file in the same folder and swapped in only when it is complete, so if anything goes wrong the original stays as it was.
related:
  - /features/digital-signature-pdf/
  - /features/sign-pdf/
  - /features/fill-pdf-forms/
  - /features/undo-edit-history/
---
## Digital signatures stay valid

A digital signature locks the exact bytes of a document at the moment of signing. Many
editors rewrite the whole file when they save, which changes those bytes and makes the
signature fail.

{{ site.product_name }} saves differently. **Save** (Ctrl+S, Cmd+S on a Mac) appends your changes to
the end of the file and leaves every original byte exactly as it was. The signed part is
untouched, so the signature still checks out. It is also quick, even on large scanned files,
because only the changes are written.

**Save As** (Ctrl+Shift+S) normally writes a fresh, compact copy. For signed files it appends
instead, because rewriting them would break the signature.

This makes it practical to:

- fill in a form that was signed by the sender
- add your [visual signature]({{ '/features/sign-pdf/' | relative_url }}) to a contract that already
  carries a digital signature
- add notes or highlights to a signed report

## Saves that can't damage your file

Every save is written to a temporary file in the same folder and swapped in only once it is
complete. If a save fails partway, for example because the disk is full, the original file
is left as it was.

The title bar shows a dot and the status bar says "unsaved changes" until you save, and the
app asks before closing a window or opening another file with changes still unsaved. If the
PDF engine crashes, the restarted engine replays your unsaved changes.

## Good to know

- Covering content saves the whole file, so the removed content can't stay in the old bytes.
  On a signed file this breaks the signature, and the save tells you so.
- Readers that check signatures may show that changes were added after signing.

You can also [sign with your own certificate and check the signatures in a file]({{ '/features/digital-signature-pdf/' | relative_url }}).
