# pdfeditor

A desktop PDF viewer and (in later phases) editor written in Rust, rendering with
Google's PDFium engine and drawing its interface with egui.

The preview (milestone M1.1) opens, renders, navigates, selects, copies and prints PDFs.
Milestone **M2, editing**, is under way: page operations, highlights, underlines,
strike-outs and notes, with undo and safe saving, work now; editing the text itself comes
next. Compression of scanned PDFs and editing of scanned PDFs follow; see the engineering
plan document for the roadmap.

## What the preview does

- Open a PDF from the toolbar, with Ctrl+O, by drag and drop, or from the command line
- Password-protected files (asks for the password)
- Continuous scrolling, or two pages side by side ("Two pages")
- Zoom from 10 % to 3200 %: buttons, typed percentage, Ctrl+wheel or pinch (anchored at the
  pointer), Fit width, Fit page, 100 %
- Sharp rendering at every zoom: pages are drawn in 512 px tiles on a background thread,
  with a blurry thumbnail shown until the tiles arrive, and an LRU texture cache (384 MB)
- Page thumbnails and the bookmark outline in the side panel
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
- Crash safety: PDFium runs in a separate process (the same executable started with
  `--pe-render-host`). If a file crashes it, the app restarts it, reopens the documents, and
  marks the page that caused the crash so it is skipped instead of crashing again

## What editing does so far

- Page operations from the Page menu or by right-clicking a thumbnail: rotate a page left or
  right (this changes the file, unlike view rotation), move it up or down, insert a blank
  page after it, delete it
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
  pick the font (Helvetica, Times or Courier, plain or bold), size and colour, and press Add
  or Ctrl+Enter. A preview shows on the page as you type; clicking the page again moves an
  empty box or adds what you typed. These are the standard PDF fonts every reader has, so
  they cover English and Western European letters only (no Indian scripts yet)
- Copy area: press Copy area, pick a shape (rectangle, rounded rectangle, oval or freehand)
  and drag around part of a page. An orange copy appears beside it: drag it into place and
  drag its corner handles to resize it (Shift stretches it freely). Zoom in as far as you
  like to line it up; positions are kept in page units, so zooming never moves anything.
  Place copy (or Enter) writes it into the page as a picture, sharp enough to enlarge up to
  four times
- Cover area: press Cover area, pick a shape, and drag around something to hide (a stamp, a
  smudge, a word). An orange patch appears beside it: drag it onto clean background, and the
  page shows the blue area covered with that background as you move it. Soft edge blends
  the patch into the page around it. Cover (or Enter) writes it into the page. Covering
  hides what is underneath without removing it: covered text can still be selected, copied
  and found by search
- Undo and redo for every change, as far back as the file was opened, including after a save
- Save (Ctrl+S) appends the changes to the end of the file. The original bytes stay exactly
  as they were, so it is quick even on large scans and keeps existing digital signatures
  valid. Save As (Ctrl+Shift+S) writes a fresh, compact copy, except for signed files: those
  are always saved by appending, since rewriting them would break the signature
- Saving writes to a temporary file in the same folder and swaps it in only when complete,
  so a failed save never damages the file
- The title bar shows ● and the status bar says "unsaved changes" until you save; opening
  another file or closing the window asks whether to save
- Unsaved changes survive a PDFium crash: the restarted engine replays them

Not yet: removing the text under a covered area, paragraphs that mix styles inside a line,
fonts beyond the standard PDF ones for new text, Tab to the next form field, choosing
annotation colours, and printing unsaved changes (print prints the saved file).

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
| Enter | Places a copy or cover while an area is selected |

## Layout

```
crates/
  pe-core     geometry, layout, zoom, rotation, text selection, page ranges, recent files,
              LRU cache (no engine or GUI dependency, unit tested)
  pe-render   PDFium wrapper: render worker, tiles, text, characters, links, search, outline,
              editing (page operations, annotations, form filling, text replacement,
              paragraph rewrapping, new text, copied and covered areas,
              undo, incremental and full save);
              runs in process or in a separate crash-safe process (bin: pe-render-host)
  pe-cli      command-line tool: info, render, text, search, fields, edit, sample PDFs
  pe-app      the desktop application (binary name: pdfeditor)
scripts/
  fetch-pdfium.sh   downloads PDFium for Linux and macOS into ./pdfium
  fetch-pdfium.ps1  downloads PDFium for Windows into .\pdfium
  make-signed-fixture.py          rebuilds the signed test file (needs openssl)
  make-embedded-font-fixture.py   rebuilds the embedded-font test file (needs reportlab)
.github/workflows/ci.yml   build, test and clippy on Windows, macOS and Linux
```

## Building and running

You need Rust 1.95 or later (edition 2024). Install it from <https://rustup.rs>.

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
```

`edit` appends its changes to the input (the original bytes stay as they were) unless
`--full` is given. `--fill` takes text for text fields, `on` or `off` for check boxes, the
option's label for lists, and the button's number for a radio group. `--replace OLD=>NEW`
changes the first piece of text containing OLD and warns about letters the file's copy of
the font lacks. `--paragraph OLD=>NEW` does the same for the first paragraph containing OLD
and rewraps it. Positions are in points from the top-left corner of the page as shown.
`--add-text PAGE:X,Y:TEXT` writes 12 pt Helvetica in black, X,Y being the top-left of the
first line. `--copy-area PAGE:SHAPE:X,Y,W,H:DX,DY[,DW,DH]` copies an area (shape `rect`,
`round` or `oval`) to DX,DY, at a new size if given. `--cover PAGE:SHAPE:X,Y,W,H:FX,FY`
covers an area with a patch of the same size taken from FX,FY. `info` shows how many digital
signatures a file has; `edit --full` warns that it would break them.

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
pages, and copying or covering areas in each shape (pixel checks that the copy matches its
source, that corners outside an oval stay see-through, and that a cover survives a save).
The app's own tests cover moving and resizing a selection at different zooms.

To run real-world files through the renderer, put them in a folder and run:

```bash
PE_CORPUS_DIR=/path/to/pdfs cargo test -p pe-render --test corpus -- --nocapture
```

## Licences

The project code is intended to be MIT/Apache-2.0. PDFium is BSD-3-Clause with
Apache-2.0 parts (see `pdfium/LICENSE` and `pdfium/licenses/` after fetching). egui/eframe
are MIT/Apache-2.0; pdfium-render, serde, serde_bytes and open are MIT or MIT/Apache-2.0;
bincode 1.3 is MIT.
