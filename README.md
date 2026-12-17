# Pagefern: free, open source PDF editor and PDF viewer for Windows, macOS and Linux

[![CI](https://github.com/pagefern/pagefern/actions/workflows/ci.yml/badge.svg)](https://github.com/pagefern/pagefern/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/pagefern/pagefern)](https://github.com/pagefern/pagefern/releases/latest)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#licences)

**Pagefern** is a fast, free and open source desktop **PDF editor** and **PDF reader**.
Edit the existing text in a PDF, fill in PDF forms, add pictures and sign PDFs, highlight
and annotate, rearrange, rotate, crop and delete pages, and cover or remove content, even on
scanned PDFs. Every change can be undone. It runs offline on **Windows, macOS and Linux**,
with no account, no subscription and no ads, and it never uploads your documents, which makes
it a lightweight open source alternative to Adobe Acrobat Reader for everyday PDF work.

- **Website:** https://pagefern.github.io/pagefern/
- **Download** for Windows, macOS and Linux: https://pagefern.github.io/pagefern/download/
- **Releases and checksums:** https://github.com/pagefern/pagefern/releases
- **Support the project:** [Buy me a coffee](https://www.buymeacoffee.com/pagefern)

<a href="https://www.buymeacoffee.com/pagefern" target="_blank"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-violet.png" alt="Buy Me a Coffee" height="60" width="217"></a>

### Built entirely by AI

Pagefern is an open experiment: its Rust code, tests, release pipeline, packaging and
website were all written by an AI coding assistant, with a human maintainer choosing what to
build next, trying each build and deciding what ships. Donations help pay for the AI credits
that build the next features.

## Features at a glance

- **Edit PDF text in place:** retype a line or a whole paragraph in the document's own
  font, size and colour; paragraphs rewrap to their width
- **Add text, pictures and signatures:** type new text anywhere, place PNG or JPEG images,
  and sign PDFs with a drawn, typed or photographed signature
- **Digital signatures:** sign with a .p12 or .pfx certificate (PAdES, RSA or elliptic-curve
  keys) with an optional signature box, and check the signatures in any PDF you open
- **Fill PDF forms:** text fields, check boxes, radio buttons, lists and drop-downs
- **Annotate PDFs:** highlight, underline, strike out and add sticky notes
- **Draw and stamp:** freehand pen and highlighter, lines, arrows, rectangles and ovals in any
  colour, thickness, fill or dash, and stamps such as APPROVED, PAID or DRAFT (or your own
  words with a name and date, or a check mark), drawn into the page so every reader shows them
- **Organise pages:** rotate, move, duplicate, crop, delete, insert pages from another PDF,
  add blank pages, and extract pages into a new PDF
- **Cover and remove content:** hide a stamp, smudge or word with matching background; the
  text and image pixels underneath are removed, not just hidden
- **Redact PDFs:** black out names, numbers and pictures for good. The text, invisible text,
  picture pixels, comments, links and form fields under each mark leave the file; Find and
  mark marks every match at once, and document details, attachments and scripts can go too
- **Smart text that matches the page:** drag a box around existing text and type new words
  in the same look; it finds the closest font, size and colours and copies the blur, grain
  and ink spread of a scan or photocopy, with sliders to fine-tune (all offline)
- **Edit scanned PDFs:** copy and cover areas of a scan pixel for pixel, so edits match the
  original grain and sharpness
- **Fast PDF viewer:** smooth zoom from 10 % to 3200 %, search, text selection, bookmarks,
  thumbnails, links and printing, on the PDFium engine used by the Chromium browser
- **Searchable scans (OCR):** read the words in scanned pages on your own computer and add
  them under the page as invisible text, so they can be searched, selected and copied while
  the page looks the same (English and other Latin-alphabet languages, and Chinese)
- **Compress scanned PDFs:** store page pictures again at the resolution they're shown at, as
  JPEG or lossless black-and-white fax coding, often making scans 10 to 100 times smaller
- **Safe saving:** changes are appended to the file, so existing digital signatures stay
  valid, and a failed save never damages your document
- **Unlimited undo** and an edit history where any earlier change can be reopened and changed
- **Offline, no upload:** documents are opened, edited and saved on your computer. The desktop
  app sends anonymous usage counts to Google Analytics (see [Usage counts](#usage-counts) and the
  [Terms of Use](TERMS.md))
- **Any language:** add text and stamps in Hindi, Marathi, Bengali, Punjabi, Gujarati, Odia,
  Tamil, Telugu, Kannada, Malayalam, Arabic, Hebrew, Chinese, Japanese, Korean and more, in any
  installed font, shaped correctly, embedded and searchable
- **PDF templates from JSON:** design invoices, statements and reports in the app's template
  designer (tables that run over pages with repeated headers, lists, pictures, totals, headers
  and footers) with a live preview, then fill them with JSON data in the app or on a server
  with the `pagefern-render` binary (see [templates/README.md](templates/README.md))
- **Command-line tool** (`pe-cli`) for scripting: render, extract text, search, fill forms,
  apply edits in any script, list fonts, draw and stamp, redact, sign, check signatures, make scans searchable and compress them

Every feature on the plan has shipped. See the [features page](https://pagefern.github.io/pagefern/features/),
and suggest what comes next in the [issues](https://github.com/pagefern/pagefern/issues).

The desktop program is called `pdfeditor` and its command-line companion `pe-cli`. Pagefern
is written in Rust, renders pages with Google's PDFium engine and draws its interface with
egui. Licensed MIT or Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).

## Viewing PDFs

- Open a PDF from the toolbar, with Ctrl+O, by drag and drop, or from the command line
- Password-protected files (asks for the password)
- Continuous scrolling, or two pages side by side ("Two pages"). Each page has a thin border
  on all four sides and a soft shadow, so its edges stand out from the background
- Zoom from 10 % to 3200 %: buttons, typed percentage, Ctrl+wheel or pinch (anchored at the
  pointer), Fit width, Fit page, 100 %
- Sharp rendering at every zoom: pages are drawn in 512 px tiles on a background thread,
  with a blurry thumbnail shown until the tiles arrive, and an LRU texture cache (384 MB)
- Page thumbnails that fill the side panel, and the bookmark outline. The fold button on the
  panel shrinks it to a strip of page numbers with a page box, so you can still jump around
- Both side panels keep the width you drag them to, and remember it between launches; when a
  panel is narrow, its tabs and the Save buttons show icons only, with names on hover
- Only visible pages are drawn; thumbnails live in an LRU cache capped at 96 MB, so a
  3,000-page file opens in about 50 ms and stays light while you scroll through it
- Light and dark themes (follow the system, or pick with the sun/moon button), one teal
  accent, Phosphor icons, rounded controls and soft separators
- Text search with highlighted hits, next/previous, match case
- Page number field, Page Up/Down, Home/End
- Text selection: drag across one or many pages, double-click for a word, triple-click for a
  line, Ctrl+A for everything, Ctrl+C to copy
- Links: internal links jump to the target page (Back returns, Alt+Left); web and mail links
  show the address and ask before opening the browser; other link types are not followed
- View rotation left and right (the file is not changed)
- Print dialog: printer, copies, page range, shrink to fit (CUPS `lp` on Linux and macOS; on
  Windows the registered PDF program prints all pages)
- Recent files menu and start screen; each file reopens at the page and rotation you left it
- Opens from the desktop: on macOS, double-click a PDF in Finder, use Open With or drop it on
  the Dock icon, even while the app is running (Finder's "open documents" event); on Windows
  and Linux the installers add Pagefern to Open With for PDFs
- Crash safety: PDFium runs in a separate process (the same executable started with
  `--pe-render-host`). If a file crashes it, the app restarts it, reopens the documents, and
  marks the page that caused the crash so it is skipped instead of crashing again

## Editing PDFs

- The edit pane on the right has Undo, Redo, Save and Save as at its top and three tabs.
  Tools lists the tools in groups: Select and mark; Text (Edit text, Add text, Smart text,
  Note); Pictures and signatures; Copy and cover. Pages lists what works on pages, in groups
  (Turn and crop, Arrange, Add pages, Document). History lists every change. The fold button
  folds the pane to a strip of tool icons
- Picking a tool gives it the whole pane. A bar on top names it, with Close (back to the
  list), Undo, Redo and Apply, which puts on the page whatever is being placed and saves the
  file. The tool's options sit below in groups that fold open or shut, such as the font for
  new text, the sample, your text and the scan look for Smart text, or the outline and
  patches of a cover. Highlight, underline and strike live in the Select tool, which opens by
  itself when you select text
- Picking a page action opens it the same way: the page it works on, its details (which
  way to turn, which pages, where a page goes, which file to bring pages from) and Apply
- Page operations from Edit page, the Page menu or by right-clicking a thumbnail: rotate a
  page left or right (this changes the file, unlike view rotation) or rotate every page;
  move it up, down, to the start or to the end; add a blank page before or after it;
  duplicate it; insert pages from another PDF after it (all of them or a range such as
  1-3,5); crop it, or every page, by margins in points, and show the whole page again;
  delete it or a list of pages; and save some pages as a new PDF. Changes to many pages at
  once are one undo step
- Highlight, underline or strike out the selected text (one undo step per page)
- Notes: press Note, click the page, type the note. Hovering over a note, or over a
  highlight that carries a comment, shows its text and author
- Forms: fields you can fill in get a light blue tint (required ones a red frame). Click a
  text field to type, a check box or radio button to set it, a list or drop-down to pick an
  option. Read-only fields, buttons and signature fields are left alone. Each change is one
  undo step, and PDFium redraws the field so every reader shows the new value
- Edit text: press Edit text and click a paragraph or line of the page's own text. A
  paragraph opens as one block: change it and press Ctrl+Enter or click outside to keep it,
  and the lines rewrap to the paragraph's width in its own font, size and colour (Enter
  starts a new line). A single line keeps with Enter. Esc cancels. Embedded fonts often carry
  only the letters the file used; when a new letter is missing from the file's copy of the
  font, the editor says which letters may show as boxes before you keep the change. A
  paragraph is found when its lines share one font, size and colour; a word in bold inside
  it is edited on its own
- Add text: press Add text, click where the text should start, type (Enter for a new line),
  pick the font, size and colour, and press Add or Ctrl+Enter. A preview shows on the page as
  you type; clicking the page again moves an empty box or adds what you typed. The font list
  has the standard PDF fonts (Helvetica, Times, Courier, plain or bold; English and Western
  European letters) and every installed font, each with the scripts it can write; type in its
  search box to find a font by name or by script ("tamil"). Text in any script works: when
  the chosen font lacks some letters, a font that has them all is picked and the box says
  which, or says that no installed font can write them. Installed fonts are shaped with
  HarfRust (conjuncts, vowel signs, right-to-left runs), embedded with only the glyphs used
  (TrueType outlines; CFF fonts whole), and written with a ToUnicode map and ActualText so
  the words can be searched and copied in any reader
- Copy area: press Copy area, pick a shape (rectangle, rounded rectangle, oval or freehand)
  and drag around part of a page. An orange copy appears beside it: drag it into place and
  drag its corner handles to resize it (Shift stretches it freely). Zoom in as far as you
  like to line it up; positions are kept in page units, so zooming never moves anything.
  Place copy (or Enter) writes it into the page, matching the original exactly:
  - on a scan, the copy takes whole pixels of the scan, one to one, and puts them back on
    the scan's own pixel grid, so grain, blur and colour are unchanged
  - on a drawn page (real text and lines, no pictures), the copy is the drawing itself, so
    it stays as sharp as the original at any zoom and its text can be found and selected.
    Letters cut by the area's edge are still found whole by search
  - elsewhere (a page mixing pictures and drawing, or a filled-in field under the area) it
    is a picture at 576 dpi
- Cover area: press Cover area, pick a shape, and drag around something to hide (a stamp, a
  smudge, a word). An orange patch appears beside it: drag it onto clean background, and the
  page shows the blue area covered with that background as you move it. A patch smaller
  than the area repeats to fill it, each repeat taken from a different spot inside the
  patch and every other one mirrored, so no obvious grid shows; + Patch adds more patches
  from other clean spots and the repeats mix them. Smoothing (in points) blends the seams
  between repeats and the edge of the area into the page. On a scan, patches are cut from
  the scan's own pixels on its pixel grid, so the cover carries the same grain and
  sharpness as the paper around it. Cover (or Enter) writes it into the page. Covering removes what is underneath: letters under the area leave the page's
  text (the letters around them keep their places) and the pixels of pictures under it are
  painted over, so covered text can't be found, selected or copied any more
- Redact: press Redact (Copy, cover and redact group) and drag over anything to remove; each
  mark shows as a dark box with a red edge, and clicking a mark drops it. Find and mark
  marks every match of a word or phrase on every page (grown by 1 pt). Choose black or white
  boxes and tick what else to remove: document details (Info and XML metadata), attached
  files, scripts and actions. Apply redacts and saves; "Redact marked areas" redacts and
  leaves the save to you. Under each mark, page objects wholly inside are removed, letters
  whose boxes touch it leave the text (invisible OCR text too), picture pixels are painted
  the box colour, and comments, links and form fields touching it are removed with their
  pop-ups and field values; then a filled box is drawn. A redaction is one undo step and
  always saves the whole file: unused objects, page thumbnails, PieceInfo and form fields
  left with no widget are dropped, so nothing redacted stays in the bytes. Lines crossing
  an edge stay under the box, bookmark titles and tags are not changed, and
  password-protected files are refused
- Draw: press Draw (Draw and stamp group) and pick Pen, Highlighter, Line, Arrow, Rectangle,
  Oval or Eraser; each has a colour, thickness and opacity, lines and shapes can be dashed and
  boxes and ovals filled. Drag on the page to draw; Shift makes a pen stroke straight, keeps
  lines to 45 degree steps and makes squares and circles. Each finished stroke or shape is
  written into the page content as a path (one undo step), so every reader shows it; the
  highlighter uses multiply blending, so text under it stays dark. The Eraser takes out the
  newest stroke or shape under the click. A shape's colour and thickness can be changed from
  the edit history
- Stamp: press Stamp, pick APPROVED, NOT APPROVED, DRAFT, FINAL, CONFIDENTIAL, FOR REVIEW,
  RECEIVED, PAID, COMPLETED, REJECTED, VOID or COPY, type your own words, or pick a check
  mark, cross or dot, in green, red, blue, grey or any colour. Second line adds smaller text
  under the words (today's date to start with). A picked stamp appears on the page to drag
  and resize, then Place stamp; after that each click on the page adds it again. Words are
  written in Helvetica Bold as real, searchable text inside a rounded double frame; words in
  other scripts (स्वीकृत, அங்கீகரிக்கப்பட்டது) use an installed bold font that has the letters,
  if there is one, else a regular one
- Add picture: press Add picture and choose a PNG or JPEG, or drop the picture file onto an
  open document. It appears in an orange box in the middle of the view: drag it into place
  and drag a corner to resize it (it keeps its shape; Shift stretches it freely), then
  Place (or Enter). Esc cancels. "Make white paper see-through" turns the white background
  of a scanned logo or stamp transparent and trims it to what is drawn. A JPEG is stored
  exactly as it is; a PNG keeps its transparency
- Sign: press Sign and make a signature (or, with Initials, your initials) in one of three
  ways: draw it on the pad with the mouse or a pen (fine, medium or bold), type your name
  in a handwriting font found on the computer or in a font file you choose, or use a photo
  of your signature on paper (its paper is made see-through). Pick black, blue or dark
  blue, then Place on the page, move and size it like a picture, and press Place (or
  Enter). Drawn and typed signatures are stored as vector ink, so they stay sharp at any
  zoom and print size. "Keep this signature for next time" remembers it on this computer
  only, and Use saved signature places it again. This is a visual signature, a picture of
  your hand; for a certificate signature see the next item
- Sign with a certificate: in the Sign pane (or the Signed tab of the sidebar) press Sign
  with a certificate…, choose a PKCS#12 file (.p12 or .pfx, RSA, P-256 or P-384 key) and
  type its password, which is used only to open it and not kept. Add a reason and place if
  you like, and choose whether a signature box shows in a corner of the current page (it
  names the signer, date, reason and place). Sign and save as… saves your changes into a new
  copy, signs it and opens it. The signature is PAdES (ETSI.CAdES.detached, SHA-256, or
  SHA-384 for P-384 keys), with the certificate chain and an ESS signing-certificate
  attribute, added as an appended update; Adobe Acrobat, poppler's pdfsig and others check
  it. A file can be signed again by someone else, and later edits are appended, so earlier
  signatures stay valid for what they signed
- Checking signatures: opening a signed file checks every signature in the background. The
  status bar says it is signed, and the Signed tab of the sidebar lists each signature: who
  signed and who issued the certificate (or that it is self-signed), when, the reason and
  place, and whether the file is exactly as signed, was added to after signing, or was
  changed in the signed part (the tab then opens by itself). Signatures are checked against
  their certificates and the file (RSA PKCS#1 v1.5 with SHA-1/256/384/512, ECDSA P-256 and
  P-384); certificates are not yet checked against trusted authorities, revocation lists or
  timestamps, and RSA-PSS signatures are listed but not checked
- Compress: the Pages tab of the edit pane has Compress under Document. Pick High quality (300 dpi, JPEG quality 85), Balanced (200 dpi, 72) or Smallest
  (150 dpi, 60) and a colour setting: Automatic (pictures with no real colour become grey),
  Keep colour, Greyscale, or Black and white (whole-page scans become one-bit pictures at
  300 dpi, or 200 for Smallest). Every picture's size on its pages is worked out by
  following the page content, into form XObjects; a picture stored sharper than the setting
  is resampled, then stored as JPEG, or as CCITT Group 4 when it is black and white, and
  only kept if clearly smaller. Text, fonts, forms and notes are untouched, so OCR text
  layers stay searchable. Your changes go into the copy, it is saved as a new file and
  opened, and the status bar gives the sizes before and after. Pictures with masks, CMYK or
  other colour spaces, JPEG 2000 or JBIG2, and pictures on pages whose content can't be read
  in full are left alone. Signatures don't hold in the smaller copy, and the dialog says so
- Make searchable (OCR): the Pages tab of the edit pane has Make searchable under Document.
  Choose all pages or the current one; pages that already have text are skipped unless you
  untick the box. Each page is drawn at 200 dpi (less for pages whose longest side would pass
  3000 pixels) and read on a background thread, with progress and a Stop button. Lines are
  found and read by the PP-OCRv4 mobile models from PaddleOCR (built into the program, run
  by the pure Rust tract engine through pure-onnx-ocr; nothing is downloaded or sent), and
  the gaps between words are found in the picture, so words don't run together. Each word
  becomes invisible Helvetica text (render mode 3) stretched over the box it is drawn in, so
  search highlights the word on the scan. Lines read with less than 50 % confidence are left
  out. It reads Latin-alphabet languages, digits, punctuation and Chinese; for now the text
  layer keeps WinAnsi (Western European) letters only. It is one undo step, and Save appends it to the file
- Smart text: choose ✨ Smart text and drag a box around a line or two of the page's text.
  Pagefern reads the sample's font, size, ink and paper colours and how sharp it is: for
  typed text in the PDF it starts from the font named in the file, and for a scan or photo
  it compares the sample's letters with the common system fonts first (Arial, Helvetica,
  Times New Roman, Calibri, Georgia and the like, and their free stand-ins such as
  Liberation and DejaVu), and with every installed font only when none of those is a sure
  match; on a close call a common font is preferred. It also measures the blur,
  grain and ink spread of a scan or photocopy and the scan's resolution. Type the new words
  and Place on page: they appear under the sample in the same look, to drag anywhere and
  resize (the look scales with the box). The pane shows the closest fonts with a match
  score in a font list you can search, which also finds any installed font by name; when
  the font in use matched less than 80%, a warning says it may not be the right font, and every part can be fine-tuned with sliders: font, size, colours, paper behind
  the text, scan dpi, blur, ink spread and grain. Typing what the sample says ("Match
  again with these words") makes the font match surer. It works offline, with no AI model;
  the text is added to the page as a picture, so it looks like the scan around it
- Edit history: every change is listed in the pane, newest first. Pick one, or click it on
  the page with Select (a note, added text, a mark or a copied or covered area), and it opens
  again: change its text, font, size, colour or position in the pane, or for an area, a
  picture or a signature move and reshape it on the page and add or remove patches, then Apply (or Cover / Place copy).
  The change is made again in its old place in the list and later changes stay as they are.
  Take out removes a change. Both are one undo step
- Undo and redo for every change, as far back as the file was opened, including after a save
- Save (Ctrl+S) appends the changes to the end of the file. The original bytes stay exactly
  as they were, so it is quick even on large scans and keeps existing digital signatures
  valid. Save As (Ctrl+Shift+S) writes a fresh, compact copy, except for signed files: those
  are always saved by appending, since rewriting them would break the signature
- A document with a covered area is always saved in full, so the old bytes can't keep the
  removed content; on a signed file this breaks the signature, and the save says so
- Saving writes to a temporary file in the same folder and swaps it in only when complete,
  so a failed save never damages the file
- The title bar shows ● and the status bar says "unsaved changes" until you save; opening
  another file or closing the window asks whether to save
- Unsaved changes survive a PDFium crash: the restarted engine replays them

Not yet: removing notes, links or form fields under a covered area (only page content is
removed), covering text drawn inside a grouped object (refused rather than left
half-removed), covering pictures in formats PDFium can't rewrite (refused), paragraphs that
mix styles inside a line, fonts beyond the standard PDF ones for new text, Tab to the next
form field, choosing annotation colours, and printing unsaved changes (print prints the
saved file). A change made before pages were moved, added or deleted can be picked from
the history list but not by clicking the page.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Open |
| Ctrl+F | Search |
| Enter / Shift+Enter in search | Next / previous hit |
| Ctrl+= or Ctrl++ / Ctrl+- | Zoom in / out |
| Ctrl+1 | Actual size (100 %) |
| Ctrl+2 | Fit width |
| Ctrl+0 | Fit page |
| Page Up / Page Down, ← / → | Previous / next page |
| Home / End | First / last page |
| Ctrl+A / Ctrl+C / Esc | Select all text / copy selection / clear selection |
| Alt+← | Back, after following a link |
| Ctrl+R / Ctrl+Shift+R | Rotate view right / left |
| Ctrl+P | Print |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo |
| Ctrl+S / Ctrl+Shift+S | Save / Save As |
| Ctrl+Shift+H | Highlight the selected text |
| Esc | Also closes an open text box or area selection; a second Esc leaves the tool |
| Enter | Places a copy, cover, picture or signature that is being placed |

## Layout

```
rust-toolchain.toml   the Rust version used for local builds, CI and releases
crates/
  pe-core     geometry, layout, zoom, rotation, text selection, page ranges, recent files,
              LRU cache (no engine or GUI dependency, unit tested)
  pe-render   PDFium wrapper: render worker, tiles, text, characters, links, search, outline,
              editing (page operations, annotations, form filling, text replacement,
              paragraph rewrapping, new text, copied and covered areas with content
              removal, pictures and vector signatures (stamp.rs), drawings and stamps
              (draw.rs), redaction (scrub.rs), text in any installed font and script
              (writing.rs: font list, shaping, subset embedding), duplicating, inserting, cropping, edit history with re-editing,
              undo, incremental and full save, saving pages as a new file);
              runs in process or in a separate crash-safe process (bin: pe-render-host)
  pe-sign     certificate signing (PAdES, PKCS#12) and signature checking, in pure Rust
              on lopdf and the RustCrypto crates (no engine or GUI dependency)
  pe-ocr      reads the words in scanned pages offline (PP-OCRv4 models built in, run by
              tract through pure-onnx-ocr) and makes the invisible text layer for them
  pe-shrink   makes scanned PDFs smaller: finds each picture's shown size, resamples and
              stores it as JPEG or CCITT G4 (lopdf, image, fax; no engine or GUI dependency)
  pe-cli      command-line tool: info, render, text, search, fields, edit (including
              drawing, stamps and text in any script), fonts, sign, verify, ocr, redact,
              compress, sample PDFs
  pe-app      the desktop application (binary name: pdfeditor); app/pane.rs is the edit
              pane, app/sign.rs the signature maker, app/certsign.rs certificate signing
              and the signature list, app/shrink.rs the Compress dialog, app/ocr.rs
              the Make searchable dialog, fontpick.rs the searchable font list,
              open_requests.rs takes files from the command line and Finder, place.rs
              moves and sizes a picture, signature or stamp on the page, sketch.rs
              draws strokes and shapes with the Draw tool, history.rs describes and
              finds earlier changes
scripts/
  fetch-pdfium.sh   downloads PDFium for Linux and macOS into ./pdfium
  fetch-pdfium.ps1  downloads PDFium for Windows into .\pdfium
  make-signed-fixture.py          rebuilds the signed test file (needs openssl)
  make-embedded-font-fixture.py   rebuilds the embedded-font test file (needs reportlab)
.github/workflows/ci.yml       build, test and clippy on Windows, macOS and Linux
.github/workflows/release.yml  on a version tag, builds the installers and publishes a release
.github/workflows/pages.yml    publishes the website in docs/ to GitHub Pages
.github/FUNDING.yml            the Sponsor button (Buy Me a Coffee)
packaging/   product name and app id (product.env), icons, Linux/macOS/Windows packaging
             templates and scripts; see packaging/README.md
docs/        the Pagefern website (Jekyll); docs/_data/features.yml lists every feature
             and whether it is available yet; see docs/README.md
```

## Releases and the website

To release, run `scripts/release.sh patch` (or `minor`, `major`, or a version such as
`0.5.0`) from a clean `main`. It sets the version in `Cargo.toml` and `Cargo.lock`, commits,
tags and pushes. If a release run fails and you fix it, `scripts/release.sh 0.5.0 --retag`
moves the tag to the new commit and pushes it again.

Push a tag such as `v0.3.0` and `.github/workflows/release.yml` builds Pagefern for Windows,
macOS and Linux (x86-64 and ARM) and attaches the installers to a GitHub release; the
download page on the website points at the latest one. `packaging/README.md` explains each
package and how to build one locally. The website in `docs/` is published by
`.github/workflows/pages.yml`, which needs the repository's Settings > Pages > Source set to
GitHub Actions. When a feature lands, change its entry in `docs/_data/features.yml` to
`status: available`.

Analytics keys (all optional; without them nothing is counted):

- **Website:** put the Google Analytics 4 measurement ID of a web data stream (`G-...`) in
  `google_analytics` in `docs/_config.yml`. While it is the placeholder `G-XXXXXXXXXX`, the
  site loads no analytics script.
- **Desktop app:** add two repository secrets under Settings > Secrets and variables >
  Actions: `PAGEFERN_GA_MEASUREMENT_ID` (the data stream's `G-...` ID) and
  `PAGEFERN_GA_API_SECRET` (the stream's Measurement Protocol API secret). The release
  workflow builds them into the app. To try it locally, set the same two environment
  variables before `cargo build`.

## Building and running

You need Rust 1.95 or later (edition 2024). Install it from <https://rustup.rs>. The
repository pins the exact version that CI and releases use in `rust-toolchain.toml`;
rustup downloads it the first time you build, so clippy gives the same answers everywhere.

PDFium is loaded at run time as a shared library (`libpdfium.so`, `libpdfium.dylib`
or `pdfium.dll`). The fetch scripts download a prebuilt one from
<https://github.com/bblanchon/pdfium-binaries> (BSD/Apache licensed).

The app looks for the library in this order:
1. `PDFIUM_LIB_PATH` (the library file or the folder that holds it)
2. next to the executable, or in a `lib/` folder next to it
3. `pdfium/lib` or `pdfium/bin` under the current folder or a parent of the executable
4. the system library path

### Linux

```bash
# Ubuntu/Debian packages needed by the window toolkit
sudo apt install build-essential pkg-config libxkbcommon-x11-0 libgl1 libwayland-client0

bash scripts/fetch-pdfium.sh
cargo run --release -p pe-app -- path/to/file.pdf
```

### macOS

```bash
xcode-select --install      # if you do not have the command-line tools yet
bash scripts/fetch-pdfium.sh   # picks the arm64 or x64 build
cargo run --release -p pe-app -- path/to/file.pdf
```

If macOS blocks the downloaded library, clear the quarantine flag:
`xattr -dr com.apple.quarantine pdfium`.

### Windows

Install the Visual Studio Build Tools with the "Desktop development with C++" workload, then
in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1
cargo run --release -p pe-app -- path\to\file.pdf
```

### Graphics back end

The app uses wgpu (Vulkan, Metal or DirectX 12) and falls back to OpenGL automatically if no
GPU driver is found. To force OpenGL, set `PDFEDITOR_RENDERER=glow`.

### Environment variables

| Variable | Effect |
|---|---|
| `PDFIUM_LIB_PATH` | PDFium library file, or the folder that holds it |
| `PDFEDITOR_RENDERER=glow` | Use OpenGL instead of wgpu |
| `PDFEDITOR_IN_PROCESS=1` | Run PDFium inside the app process (for debugging the engine) |
| `PE_CORPUS_DIR` | Folder of PDFs for the corpus test |
| `RUST_LOG=warn` | Log messages to the terminal |

## Command-line tool

```bash
cargo run --release -p pe-cli -- info file.pdf
cargo run --release -p pe-cli -- render file.pdf --pages 1,3-5 --dpi 150 --out out/
cargo run --release -p pe-cli -- text file.pdf --page 2
cargo run --release -p pe-cli -- search file.pdf "some words" [--case]
cargo run --release -p pe-cli -- sample sample.pdf --pages 25
cargo run --release -p pe-cli -- sample form.pdf --form        # a form to try filling in
cargo run --release -p pe-cli -- fields form.pdf               # list fields and values
cargo run --release -p pe-cli -- sample para.pdf --paragraph   # a heading and a paragraph
cargo run --release -p pe-cli -- paragraphs para.pdf --page 1  # list paragraphs found
cargo run --release -p pe-cli -- edit in.pdf out.pdf \
    --fill full_name="Grace Hopper" --fill agree=on --fill size=2 --fill country=Japan \
    --replace "1,250=>1,520" --highlight "total" --note 1:"Check this" --rotate 2
cargo run --release -p pe-cli -- edit para.pdf out.pdf \
    --paragraph "lazy dog=>sleepy old dog" --add-text "1:72,400:First line\nSecond line" \
    --copy-area "1:oval:60,50,160,40:300,300,320,80" --cover "1:rect:68,682,62,16:300,682"
cargo run --release -p pe-cli -- edit invoice.pdf approved.pdf \
    --stamp "1:380,560,48:APPROVED" --stamp-detail "Asha, 16 Dec 2026" \
    --oval 1:430,280,110,26 --ink-color CC2020
```

`edit` appends its changes to the input (the original bytes stay as they were) unless
`--full` is given. `--fill` takes text for text fields, `on` or `off` for check boxes, the
option's label for lists, and the button's number for a radio group. `--replace OLD=>NEW`
changes the first piece of text containing OLD and warns about letters the file's copy of
the font lacks. `--paragraph OLD=>NEW` does the same for the first paragraph containing OLD
and rewraps it. Positions are in points from the top-left corner of the page as shown.
`--add-text PAGE:X,Y:TEXT` writes 12 pt Helvetica in black, X,Y being the top-left of the
first line; `--text-size PT` and `--text-color RRGGBB` change that and `--font NAME` uses an
installed font. Text with letters Helvetica lacks is set in an installed font that has them
(the command says which). `pe-cli fonts` lists installed fonts and their scripts; `pe-cli
fonts TEXT` lists only those that can write TEXT. `--copy-area PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]` copies an area (shape `rect`,
`round` or `oval`) to DX,DY, at a new size if given. `--cover PAGE:SHAPE:X,Y,W,H:FX,FY[,FW,FH][+FX,FY,FW,FH...]`
covers an area with background taken from one or more patches (a smaller patch repeats to
fill the area) and removes what was underneath; `--smooth PT` sets the blending. `--add-image PAGE:X,Y,W[,H]:FILE`
places a PNG or JPEG, W points wide and H high (or in proportion). `--sign-text
PAGE:X,Y,H:FONTFILE:NAME` writes NAME in a handwriting font file as dark blue outlines H
points high. `--sign-ink PAGE:X,Y,W,H:U V,U V;U V,...` draws strokes inside the box, each
point given as fractions of the box (strokes separated by `;`). `--line` and `--arrow
PAGE:X1,Y1,X2,Y2`, `--rect` and `--oval PAGE:X,Y,W,H` and `--pen PAGE:X Y,X Y,...` draw into
the page in `--ink-color RRGGBB` (blue by default), `--line-width PT` thick (2 by default);
`--fill-color RRGGBB` fills boxes and ovals and `--dashed` dashes lines and shapes.
`--stamp PAGE:X,Y,H:WORDS` puts a stamp H points high with its top-left at X,Y (`check`,
`cross` or `dot` for a mark), in the stamp's usual colour or `--stamp-color`, with
`--stamp-detail TEXT` as its second line. `info` shows how many digital
signatures a file has; `edit --full` warns that it would break them.

```bash
PE_P12_PASSWORD=secret cargo run --release -p pe-cli -- sign in.pdf out.pdf --p12 me.p12 \
    --reason "Approved" --location "Kochi" --visible 1:bottom-right
cargo run --release -p pe-cli -- verify out.pdf
```

`sign` signs with a PKCS#12 file; without `PE_P12_PASSWORD` it asks for the password.
`--visible PAGE[:CORNER]` shows a signature box in a corner (`bottom-right`, `bottom-left`,
`top-right`, `top-left`), and `--visible PAGE:X0,Y0,X1,Y1` places it in a box given in PDF
points from the bottom-left; without `--visible` the signature is invisible. `--contact`
adds contact details. `verify` lists each signature with its signer, time and state, and
exits with status 1 if any signature no longer matches the file.

```bash
cargo run --release -p pe-cli -- ocr scan.pdf searchable.pdf --pages 1,3-5
```

`ocr` reads the words on each page that has no text of its own (or on every chosen page with
`--force`) and adds them as an invisible text layer. It prints how many lines and words it
read on each page, and appends to the input unless `--full` is given.

```bash
cargo run --release -p pe-cli -- redact record.pdf redacted.pdf --find "Priya Raman" \
  --area 2:72,140,200,18 --remove details,attachments,scripts
```

`redact` takes `--find TEXT` (repeatable; every match is redacted), `--area PAGE:X,Y,W,H` (in
points from the top-left of the page as shown), `--white` for white boxes and `--remove
details|attachments|scripts|all` (comma-separated) for hidden information; `--remove` alone
with no areas only removes that information. It always writes a complete new file and
prints how many areas it redacted on each page.

```bash
cargo run --release -p pe-cli -- compress scan.pdf small.pdf --preset balanced --colour auto
```

`compress` (or `shrink`) takes `--preset high|balanced|small` (300, 200 or 150 dpi), `--colour
auto|keep|grey|bw` and, to override the preset, `--dpi N` and `--quality 1-100`. It prints
the sizes before and after, and writes nothing when the file can't be made smaller.

`pe-cli terms` prints the Terms of Use. The first time pe-cli runs, it prints a short notice
about them on stderr. pe-cli sends no usage counts.

## Tests

```bash
bash scripts/fetch-pdfium.sh      # the render tests need the library
cargo test --workspace
```

The tests are headless: they generate PDFs in memory and check page count, title, outline,
full-page and tiled rendering (tiles must match the full render pixel for pixel), rotated
rendering, dropping of stale tile requests, text, character boxes, links, search, a
1,000-page file opening within a time budget, damaged files, and the separate render process
recovering from deliberate crashes (including a page that crashes it every time).
Editing tests cover each page operation, exact undo and redo back to the original
document, highlights drawn where the text is (also on rotated pages), annotations surviving
a save and reopen, an incremental save that keeps the original bytes, edits replayed
after a renderer crash, a digital signature that survives an appended save, note text read
back, filling every kind of form field (with undo and save), refusing read-only and
signature fields, replacing a line of text in place, finding letters an embedded font
lacks, finding paragraphs and rewrapping one to its width, adding upright text on turned
pages, copying or covering areas in each shape (pixel checks that the copy matches its source,
that corners outside an oval stay see-through, and that a cover survives a save), a
copy and a patch on a grainy 300 dpi scan matching their source pixel for pixel, copied
text matching the original at 1,152 dpi, covered
text gone from search after a save, repeated patches blending without visible seams,
duplicating, inserting from another file, cropping (also turned pages) and saving pages as
a new file, many-page changes undone in one step, pictures landing in their box with their
transparency kept through a save (a JPEG stored as it is, a non-picture file refused),
drawn and typed signatures drawn as vector ink at the right thickness, and changing or taking out an earlier
change (with undo, refused changes leaving the document as it was, and crash recovery).
The signing tests open RSA, P-256 and P-384 certificate files (including a legacy 3DES
one with a chain), sign invisibly and with a box, sign a file twice, catch a changed byte,
and handle files with classic and stream cross-reference tables; the test certificates are
in `crates/pe-sign/tests/data`. The shrink tests build scan-like files and check that a
greyish colour scan becomes a grey JPEG at the target resolution that still matches the
original closely, a photo stays in colour, one-bit pages become Group 4 losslessly,
black-and-white mode turns page scans into Group 4, pictures on unreadable pages and files
that can't get smaller are left alone, and encrypted files are refused. The app's own tests cover moving and resizing a selection at different zooms and finding
the change under a click.

To run real-world files through the renderer, put them in a folder and run:

```bash
PE_CORPUS_DIR=/path/to/pdfs cargo test -p pe-render --test corpus -- --nocapture
```

## Terms of Use

The desktop app shows the [Terms of Use](TERMS.md) the first time it starts, and again when
they change; it can't be used until you agree. They say, in short: the software comes with no
warranty or guarantee of any kind and no liability; it does not protect, secure or check your
documents, and edits, redactions and signatures made with it may not be legally valid; you use
it at your sole discretion and are solely responsible for that use; and you must not use it to
forge, falsify or fake documents or signatures, or for anything unlawful. The About button (the
ⓘ in the toolbar) shows them again. `pe-cli` prints a short notice about them on its first run,
and `pe-cli terms` prints them in full. When you change `TERMS.md`, update its Version line,
`terms::VERSION` in `crates/pe-app/src/terms.rs` and `TERMS_VERSION` in `crates/pe-cli/src/main.rs`,
and copy it to `docs/_includes/terms.md` (tests check all of this).

## Usage counts

The desktop app sends anonymous usage counts to Google Analytics 4 (`crates/pe-app/src/usage.rs`),
starting once the Terms of Use are accepted. They can't be turned off in the app. Each count holds:

- a random install number made on first run (not linked to a name, email address or account)
- the event: the app started, a tool was picked (such as Smart text), or a page action or
  dialog was opened (such as Rotate, Compress or Print), each at most once per session
- the app version, the operating system, the processor type and a session number

File names, paths, document contents, typed text, pictures, signatures, certificates and
passwords are never sent. Counts go from a background thread with a short timeout and are
dropped silently when there is no connection, so the app never waits for them. `pe-cli` sends
nothing, and a build without the analytics keys (any local build or fork) sends nothing.

## Support Pagefern

Pagefern is free and will stay free. If it saves you time, you can
[buy me a coffee](https://www.buymeacoffee.com/pagefern) to help pay for the AI
credits that build it. Bug reports and feature ideas are welcome as
[GitHub issues](https://github.com/pagefern/pagefern/issues).

<a href="https://www.buymeacoffee.com/pagefern" target="_blank"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-violet.png" alt="Buy Me a Coffee" height="60" width="217"></a>

## Trademarks

Adobe, Acrobat and Acrobat Reader are either registered trademarks or trademarks of Adobe in
the United States and/or other countries. Pagefern is an independent open source project and
is not affiliated with, endorsed by or sponsored by Adobe. It reads and writes standard PDF
files (ISO 32000), so it works alongside any other PDF software.

## Licences

The project code is MIT or Apache-2.0, at your choice (`LICENSE-MIT`, `LICENSE-APACHE`). PDFium is BSD-3-Clause with
Apache-2.0 parts (see `pdfium/LICENSE` and `pdfium/licenses/` after fetching). egui/eframe
are MIT/Apache-2.0; pdfium-render, serde, serde_bytes and open are MIT or MIT/Apache-2.0;
bincode 1.3 is MIT. The icons are Phosphor Icons (MIT), bundled through egui-phosphor
(MIT or Apache-2.0). Certificate signing uses lopdf (MIT), the RustCrypto crates (cms,
x509-cert, der, spki, pkcs8, rsa, p256, p384, sha1, sha2: MIT or Apache-2.0) and
p12-keystore (MIT or Apache-2.0). Shrinking uses image (MIT or Apache-2.0) and fax (MIT).
Searchable scans use pure-onnx-ocr (Apache-2.0), tract (MIT or Apache-2.0) and PaddleOCR's
PP-OCRv4 detection and recognition models with their character list (Apache-2.0), taken
from the RapidOCR package (Apache-2.0); see `crates/pe-ocr/models/README.md`.
Text in other scripts uses HarfRust (MIT) for shaping, ttf-parser and unicode-bidi (MIT or
Apache-2.0); fonts come from the user's computer and are embedded as their licences allow.
Usage counts are sent with ureq (MIT or Apache-2.0), rustls (Apache-2.0, ISC or MIT), ring
(Apache-2.0 and ISC) and webpki-roots (CDLA-Permissive-2.0).
