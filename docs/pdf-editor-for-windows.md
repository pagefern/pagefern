---
layout: feature
platform_page: true
os: windows
order: 1
title: Free PDF editor for Windows 10 and 11
description: >-
  A free, open source PDF editor and reader for Windows 10 and 11, on Intel, AMD and ARM64
  PCs. Edit text, fill forms, sign and organise pages. Installer or portable zip, no account.
permalink: /pdf-editor-for-windows/
parent_title: Download
parent_url: /download/
eyebrow: Windows
h1: A free PDF editor for Windows
crumb: Windows
lede: >-
  Read and edit PDFs on Windows 10 and 11 without a subscription. Install it, or unzip the
  portable version and run it from any folder or USB stick.
summary: Windows 10 and 11, x64 and ARM64, installer or portable zip.
keywords: free PDF editor for Windows, PDF editor Windows 11, PDF editor Windows 10, PDF reader for Windows, portable PDF editor, open source PDF editor Windows, PDF editor ARM64
faq:
  - q: Which versions of Windows does it support?
    a: Windows 10 and 11, on Intel and AMD (x64) and on ARM64 PCs.
  - q: Will it replace my default PDF program?
    a: No. The installer adds it to Open with for PDF files and leaves your default as it is. You can make it the default yourself in Windows settings.
  - q: Can I use it without installing it?
    a: Yes. Download the portable zip, unzip it anywhere and start pdfeditor.exe.
  - q: Why does Windows say it protected my PC?
    a: Early releases are not yet code-signed. Choose More info, then Run anyway.
related:
  - /features/edit-pdf-text/
  - /features/fill-pdf-forms/
  - /features/sign-pdf/
---
## What you get on Windows

Everything {{ site.product_name }} does is available on Windows:
[edit the text on the page]({{ '/features/edit-pdf-text/' | relative_url }}),
[fill in forms]({{ '/features/fill-pdf-forms/' | relative_url }}),
[sign with a drawn or typed signature]({{ '/features/sign-pdf/' | relative_url }}),
[highlight and add notes]({{ '/features/annotate-pdf/' | relative_url }}),
[rotate, reorder and delete pages]({{ '/features/organize-pdf-pages/' | relative_url }}),
[merge and split PDFs]({{ '/features/merge-split-pdf/' | relative_url }}) and
[cover content]({{ '/features/cover-remove-pdf-content/' | relative_url }}), with
[unlimited undo]({{ '/features/undo-edit-history/' | relative_url }}).

## Downloads

- **Installer** for Intel and AMD (x64) or ARM64 PCs. It adds a Start menu entry, an optional
  desktop icon, and {{ site.product_name }} in Open with for PDF files, without changing your
  default PDF program.
- **Portable zip** for x64 or ARM64. Unzip it anywhere and start `pdfeditor.exe`; nothing is
  installed.

[Download for Windows]({{ '/download/' | relative_url }}#windows)

## First start

While releases are not yet code-signed, Windows SmartScreen may show "Windows protected your
PC". Choose **More info**, then **Run anyway**. Every release is built in the open on GitHub
Actions, with checksums on the [release page]({{ site.repository_url }}/releases/latest).

## Also included

The `pe-cli` [command-line tool]({{ '/features/pdf-command-line-tool/' | relative_url }}) comes with the
app, for filling forms, extracting text and editing PDFs from PowerShell scripts.
