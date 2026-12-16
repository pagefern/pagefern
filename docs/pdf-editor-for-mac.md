---
layout: feature
platform_page: true
os: macos
order: 2
title: Free PDF editor for Mac, Apple silicon and Intel
description: >-
  A free, open source PDF editor and reader for macOS 11 or later, on Apple silicon and Intel
  Macs. Edit text, fill forms, sign and organise pages, with no account or subscription.
permalink: /pdf-editor-for-mac/
parent_title: Download
parent_url: /download/
eyebrow: macOS
h1: A free PDF editor for Mac
crumb: macOS
lede: >-
  Edit PDFs on your Mac: retype paragraphs in their own font, fill
  and sign forms, cover content with matching background and undo everything. One universal
  app for Apple silicon and Intel.
summary: macOS 11 or later, one universal app for Apple silicon and Intel.
keywords: free PDF editor for Mac, PDF editor macOS, PDF editor Apple silicon, PDF editor M1, open source PDF editor Mac, edit PDF text on Mac, sign PDF on Mac
faq:
  - q: Which Macs does it run on?
    a: Macs with Apple silicon or Intel processors running macOS 11 Big Sur or later. The universal download runs natively on both.
  - q: Why does macOS say the app can't be opened?
    a: Early releases are not yet notarised by Apple. The first time, right-click the app, choose Open, then Open again.
  - q: Can I open a PDF by double-clicking it in Finder?
    a: Yes. Double-click a PDF, choose Open With, or drop it on the Dock icon, and it opens in Pagefern, whether or not the app is already running. To make it the default for PDFs, select a PDF in Finder, choose Get Info, pick Pagefern under Open with, then Change All.
  - q: Do the shortcuts use Cmd?
    a: Yes. On a Mac, the shortcuts use Cmd where other systems use Ctrl, such as Cmd+S to save.
related:
  - /features/edit-pdf-text/
  - /features/sign-pdf/
  - /features/cover-remove-pdf-content/
---
## What you get on a Mac

Everything {{ site.product_name }} does is available on macOS:
[edit the text on the page]({{ '/features/edit-pdf-text/' | relative_url }}),
[fill in forms]({{ '/features/fill-pdf-forms/' | relative_url }}),
[sign with a drawn, typed or photographed signature]({{ '/features/sign-pdf/' | relative_url }}),
[highlight and add notes]({{ '/features/annotate-pdf/' | relative_url }}),
[organise pages]({{ '/features/organize-pdf-pages/' | relative_url }}),
[merge and split PDFs]({{ '/features/merge-split-pdf/' | relative_url }}),
[edit scanned PDFs]({{ '/features/edit-scanned-pdf/' | relative_url }}) and
[cover content]({{ '/features/cover-remove-pdf-content/' | relative_url }}), with
[unlimited undo]({{ '/features/undo-edit-history/' | relative_url }}). Trackpad pinch zoom works,
and the shortcuts use Cmd.

## Downloads

- **Universal disk image** for Apple silicon and Intel Macs (recommended).
- Separate **Apple silicon** and **Intel** disk images if you prefer a smaller download.

Open the disk image and drag {{ site.product_name }} to Applications.

[Download for macOS]({{ '/download/' | relative_url }}#macos)

## First start

While releases are not yet notarised by Apple, macOS blocks the first launch. Right-click the
app, choose **Open**, then **Open** again. Or run this in Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/{{ site.product_name }}.app"
```

## Good to know

- Finder opens PDFs in the app: double-click one, use **Open With**, or drop it on the Dock icon,
  even while the app is running. To make it your default PDF app, use **Get Info** on a PDF, pick
  {{ site.product_name }} under **Open with**, then **Change All**.
- The `pe-cli` [command-line tool]({{ '/features/pdf-command-line-tool/' | relative_url }}) is inside
  the app bundle.
