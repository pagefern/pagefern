---
layout: feature
feature_page: true
order: 22
title: Type Hindi, Tamil, Malayalam and other scripts in a PDF
description: >-
  Add text and stamps to a PDF in Hindi, Marathi, Bengali, Tamil, Telugu, Kannada,
  Malayalam, Gujarati, Punjabi, Odia, Arabic, Chinese and more, in any installed font, shaped
  correctly and searchable. Free, open source and offline.
permalink: /features/indian-scripts-fonts-pdf/
eyebrow: Edit
h1: Write in any language, including Indian scripts
crumb: Any language
lede: >-
  Fill in a form in Hindi, label a drawing in Tamil, stamp an invoice in Malayalam or add a
  line of Arabic or Chinese. Pick any font on your computer, or just type and a font that
  has the letters is picked for you.
summary: Add text and stamps in Indian and other scripts, in any installed font, shaped and searchable.
screenshot:
  image: hero-any-language
  alt: "An invoice in Pagefern with added Hindi and Malayalam text and a red Hindi stamp found by searching for its word."
keywords: Hindi PDF editor, type Hindi in PDF, Tamil PDF editor, Malayalam PDF editor, Bengali PDF, Telugu PDF, Kannada PDF, Gujarati PDF, Punjabi PDF, Odia PDF, Marathi PDF, add Unicode text to PDF, Arabic PDF editor, Hebrew PDF, Chinese text in PDF, Japanese PDF, Korean PDF, Russian PDF, custom font PDF, embed font in PDF
covers:
  - Any language, including Indian scripts
steps_title: How to add text in another script
steps:
  - Open the PDF and press **Add text** in the Tools tab of the edit pane.
  - Click the spot on the page where the first line should start, and type or paste your words.
  - "Open the font list. Type a font's name or a script, such as **Tamil** or **Malayalam**, to find the fonts that can write it. Or keep the font you have: if it lacks the letters, a font that has them is picked and the editor says which."
  - Choose a size and a colour, check the preview on the page, and press **Add**.
  - "For a stamp, press **Stamp**, type your words in any script, and click the page."
faq:
  - q: Which scripts can I write in?
    a: Devanagari (Hindi, Marathi, Nepali, Sanskrit), Bengali and Assamese, Gurmukhi (Punjabi), Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai, Arabic, Hebrew, Chinese, Japanese, Korean, Greek, Cyrillic and Latin, as long as a font on your computer has the letters.
  - q: Will the letters join correctly?
    a: Yes. Conjuncts, vowel signs and other joined letters are shaped the way the script needs, with the same text-shaping engine used by web browsers, and right-to-left scripts such as Arabic and Hebrew run right to left.
  - q: Can the text be searched and copied afterwards?
    a: Yes. The words are real text with a map back to the letters you typed, so Find, copy and paste work in other PDF readers too, not only in Pagefern.
  - q: Will it look the same on another computer?
    a: Yes. The font is embedded in the PDF, usually with only the letters you used, so the file stays small and the person you send it to doesn't need the font.
  - q: What if no font on my computer has the letters?
    a: The editor tells you which script is missing before you add the text. Install a font for it, such as one of the free Noto fonts, and it shows up in the list.
  - q: Can I do this from the command line?
    a: Yes. pe-cli fonts lists the installed fonts and their scripts, and pe-cli edit with --add-text picks a font for the letters, or the one named with --font.
related:
  - /features/add-text-to-pdf/
  - /features/draw-shapes-stamps-pdf/
  - /features/fill-pdf-forms/
  - /features/pdf-command-line-tool/
---
## What you can do

- **Write in your own language.** Hindi, Marathi, Bengali, Punjabi, Gujarati, Odia, Tamil,
  Telugu, Kannada, Malayalam, Sinhala, Thai, Arabic, Hebrew, Chinese, Japanese, Korean,
  Greek and Russian all work, and so does a mix of them with English on one line.
- **Use any installed font.** The font list shows every font on your computer and the
  scripts each one can write. Search it by name or by script.
- **Let the editor pick.** Type with the font you have; if it lacks some letters, a font
  that has them all is picked, and the editor tells you which.
- **Stamp in any script.** APPROVED, PAID or your own words, such as स्वीकृत or
  അംഗീകരിച്ചു, with a name and date on a second line.
- **Keep it searchable.** The words can be found with Find and copied, in
  {{ site.product_name }} and in other PDF readers.

## Fonts

The standard PDF fonts, Helvetica, Times and Courier, only have English and Western
European letters, so other scripts use a font installed on your computer. Windows and macOS
come with fonts for most Indian scripts. On Linux, install a font package such as Noto,
Lohit or FreeFont if a script is missing.

With most fonts only the letters you typed are embedded, so a line of Tamil adds a few
kilobytes rather than the whole font (fonts with PostScript outlines, often .otf files, are
embedded whole). If a font's maker doesn't allow it to be put into documents, the editor
says so and you can pick another.

## From the command line

```bash
# Which installed fonts can write these words?
pe-cli fonts "മലയാളം"

# Add a line of Tamil; a font with the letters is picked
pe-cli edit form.pdf form-ta.pdf --add-text "1:72,120:வணக்கம்" --text-size 14

# Or name the font
pe-cli edit form.pdf form-hi.pdf --add-text "1:72,140:नमस्ते" --font "Lohit Devanagari"
```

## Good to know

- A script needs a font for it on your computer; the editor says so when none has the
  letters.
- Arabic and Hebrew words are copied out of the PDF in the order they are shown on the
  page, which most readers handle, but some may reverse them.
- The preview while you type is close to, but not always exactly, the font that is
  embedded. The page shows the final result as soon as you press Add.
- Text recognition of scanned pages ([OCR]({{ '/features/ocr-searchable-pdf/' | relative_url }}))
  doesn't read Indian scripts yet.
