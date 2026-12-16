---
layout: feature
platform_page: true
os: linux
order: 3
title: "Free PDF editor for Linux: deb, rpm and AppImage"
description: >-
  A free, open source PDF editor and viewer for Linux on x86_64 and ARM64: edit text, fill
  forms, sign, annotate and organise pages. Packages for Debian, Ubuntu, Fedora, Arch and an
  AppImage.
permalink: /pdf-editor-for-linux/
parent_title: Download
parent_url: /download/
eyebrow: Linux
h1: A free PDF editor for Linux
crumb: Linux
lede: >-
  A native PDF editor for the Linux desktop that does more than view: retype text in its own
  font, fill and sign forms, mark up, rearrange pages and cover content. Packages for the
  major distributions, or an AppImage that runs anywhere.
summary: x86_64 and ARM64, with .deb, .rpm, Arch packages and an AppImage.
keywords: PDF editor for Linux, Linux PDF editor, open source PDF editor Linux, edit PDF text Linux, PDF editor Ubuntu, PDF editor Fedora, PDF editor Arch Linux, AppImage PDF editor
faq:
  - q: Which distributions are supported?
    a: Any with glibc 2.35 or later, such as Ubuntu 22.04, Debian 12 and Fedora 36 and newer. There are .deb, .rpm and Arch packages, a portable tar.gz and an AppImage.
  - q: Does it run on ARM64 machines?
    a: Yes. There are ARM64 (aarch64) builds of every package, for 64-bit systems with glibc 2.35 or later.
  - q: Does it work on Wayland and X11?
    a: It runs on both. It draws with Vulkan through wgpu and falls back to OpenGL automatically when no Vulkan driver is found.
  - q: How do I print?
    a: Printing goes through CUPS, which most desktop distributions already have.
related:
  - /features/edit-pdf-text/
  - /features/fill-pdf-forms/
  - /features/pdf-command-line-tool/
---
## What you get on Linux

Everything {{ site.product_name }} does is available on Linux:
[edit the text on the page]({{ '/features/edit-pdf-text/' | relative_url }}),
[fill in forms]({{ '/features/fill-pdf-forms/' | relative_url }}),
[sign with a drawn or typed signature]({{ '/features/sign-pdf/' | relative_url }}),
[highlight and add notes]({{ '/features/annotate-pdf/' | relative_url }}),
[organise pages]({{ '/features/organize-pdf-pages/' | relative_url }}),
[merge and split PDFs]({{ '/features/merge-split-pdf/' | relative_url }}) and
[cover content]({{ '/features/cover-remove-pdf-content/' | relative_url }}), with
[unlimited undo]({{ '/features/undo-edit-history/' | relative_url }}). It appears in your desktop's
application menu and in Open with for PDF files.

## Install

```bash
# Debian, Ubuntu, Mint, Pop!_OS
sudo apt install ./{{ site.product_name | downcase }}_*.deb
# Fedora, RHEL, Rocky, openSUSE
sudo dnf install ./{{ site.product_name | downcase }}-*.rpm
# Arch, Manjaro, EndeavourOS
sudo pacman -U ./{{ site.product_name | downcase }}-*.pkg.tar.zst
# AppImage, no install
chmod +x {{ site.product_name }}-*.AppImage && ./{{ site.product_name }}-*.AppImage
```

[Download for Linux]({{ '/download/' | relative_url }}#linux)

## For the terminal

The packages also install `{{ site.product_name | downcase }}-cli`, a
[command-line tool]({{ '/features/pdf-command-line-tool/' | relative_url }}) for rendering pages,
extracting text, filling forms and applying edits from shell scripts.

## Good to know

- Graphics use Vulkan through wgpu, with an automatic fallback to OpenGL. Set
  `PDFEDITOR_RENDERER=glow` to force OpenGL.
- Printing uses CUPS.
