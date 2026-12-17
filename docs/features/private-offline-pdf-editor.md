---
layout: feature
feature_page: true
order: 150
title: Offline PDF editor with no account and no upload
description: >-
  Edit PDFs without uploading them. No sign-up, no subscription and no ads; your documents
  stay on your computer. The app sends anonymous usage counts, listed here. Open source under
  MIT or Apache-2.0.
permalink: /features/private-offline-pdf-editor/
eyebrow: Offline and open
h1: A PDF editor that works offline, with no upload
crumb: Works offline
lede: >-
  Contracts, medical letters, bank statements and ID documents shouldn't have to be uploaded
  to a website to be edited. Opening, editing and saving happen on your own computer, with no
  account. The app sends only anonymous usage counts, never your documents.
summary: No account and no upload; anonymous usage counts only; open source code anyone can check.
keywords: offline PDF editor, PDF editor no account, PDF editor without upload, open source PDF editor, free PDF editor no watermark, no subscription PDF editor
covers:
  - No account, no upload
  - Anonymous usage counts
  - Open source
faq:
  - q: Does the app upload my files?
    a: No. Your documents are opened, edited and saved on your computer and are never sent anywhere. A web link in a PDF opens in your browser only after you confirm it.
  - q: Does the app send any data?
    a: 'Yes. The desktop app sends anonymous usage counts to Google Analytics, which are part of using it and can''t be turned off: a random install number, that it started, its version, your operating system and processor type, and the names of the tools you use. It never sends file names, paths, document contents or anything you type. The command-line tool sends nothing.'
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
it opens, edits and saves files on your own computer and never uploads them. It works the same
with no internet connection at all.

Links inside a PDF don't open by themselves either. Web and mail links show their address and
ask before your browser opens.

## Anonymous usage counts

The desktop app sends anonymous usage counts to Google Analytics so that we can see which
features are used. They are part of using the app and can't be turned off; you agree to them,
with the rest of the [Terms of Use]({{ '/terms/' | relative_url }}), the first time the app starts.

What is sent:

- a random install number, made on your computer the first time the app runs, not linked to
  your name, email address or any account
- that the app started, and a number for that session
- the app version, your operating system and your processor type
- the name of a tool or page action you used, such as Smart text or Rotate, once per session

What is never sent: file names, folder paths, the contents of your documents, text you type,
pictures, signatures, certificates or passwords. Like any internet connection, sending the counts
lets Google see your network (IP) address. With no internet connection nothing is sent and the app
works as usual. The command-line tool `pe-cli` sends nothing, and a copy you build yourself from
the source code sends nothing.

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
