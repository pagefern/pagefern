---
layout: feature
feature_page: true
order: 150
title: Private, offline PDF editor with no account
description: >-
  Edit PDFs without uploading them. No sign-up, no subscription, no ads and no tracking:
  the app makes no network connections of its own. Open source under MIT or
  Apache-2.0.
permalink: /features/private-offline-pdf-editor/
eyebrow: Private and open
h1: A private PDF editor that works offline
crumb: Private and offline
lede: >-
  Contracts, medical letters, bank statements and ID documents shouldn't have to be uploaded
  to a website to be edited. Everything happens on your own computer, with no account and
  nothing sent anywhere.
summary: No account, no upload, no tracking; open source code anyone can check.
keywords: offline PDF editor, private PDF editor, PDF editor no account, PDF editor without upload, open source PDF editor, free PDF editor no watermark, no subscription PDF editor
covers:
  - No account, no tracking
  - Open source
faq:
  - q: Does the app upload my files?
    a: No. It makes no network connections of its own, so your documents never leave your computer. A web link in a PDF opens in your browser only after you confirm it.
  - q: Do I need an account or a subscription?
    a: No. There is no sign-in, no subscription and no paid tier. It is free.
  - q: Does it add a watermark to saved files?
    a: No. Saved files contain only your document and your changes.
  - q: How can I check what it does?
    a: The source code is public under the MIT or Apache-2.0 licence, and every release is built in the open on GitHub Actions.
  - q: Who made it?
    a: AI agents wrote the code, tests, release pipeline and website, and a human maintainer decides what to build and what ships. It is an independent project, not affiliated with Adobe.
related:
  - /features/merge-split-pdf/
  - /features/cover-remove-pdf-content/
  - /features/pdf-command-line-tool/
---
## Your files stay on your computer

Online PDF tools ask you to upload a document, wait, and download it again, which means a
copy of your file has passed through someone else's server. {{ site.product_name }} is a desktop app:
it opens, edits and saves files on your own computer, and it makes no network connections of
its own. It works the same with no internet connection at all.

Links inside a PDF don't open by themselves either. Web and mail links show their address and
ask before your browser opens.

## No account, no subscription, no ads

There is nothing to sign up for and nothing to pay. No feature sits behind an upgrade, no
watermark is added to your files and no ads are shown.

## Open source

The code is licensed MIT or Apache-2.0, at your choice. You can read every line, build it
yourself, change it and use it at work. It reads and writes standard PDF files (ISO 32000),
so it works alongside any other PDF software, including Adobe Acrobat Reader.

Every release is built in the open on GitHub Actions for Windows, macOS and Linux, with
checksums published alongside the downloads.

## Built entirely by AI

{{ site.product_name }} is an open experiment: AI agents wrote its code, its tests, its release
pipeline and this website, and a human maintainer chooses what to build next, tries each build
and decides what ships. Because the code is public, you can judge the result for yourself.
[Read more on the home page]({{ '/#built-by-ai' | relative_url }}).

{{ site.product_name }} is an independent project and is not affiliated with, endorsed by or
sponsored by Adobe.
