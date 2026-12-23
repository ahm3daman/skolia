# ADR-0017: OCR text goes into the PDF as invisible words

Status: accepted (2026-12-23, the approved Phase 5 plan and spike S6), except the points marked
**proposed**, which wait for the owner

## Context
F5.6: scans become selectable and searchable. The plan already decides that a "Make searchable"
command writes the text into the PDF itself, never unasked, keeps the `.bak`, and that Tesseract runs only
where Windows OCR is unavailable. Measurements: `docs/spikes/s6-ocr.md`.

## Options considered
- **Text kept in SQLite**: pro, the file is untouched; con, other readers cannot search it, and the
  owner chose the file.
- **Invisible words in Helvetica**: pro, no font to carry; con, loses letters outside Latin-1, and
  boxes sit 2.6 pt off in height.
- **Invisible words in an empty font** (Tesseract's `pdf.ttf`, 572 bytes): pro, keeps every letter
  of the 16-bit range, boxes on the words; con, one more file to carry and to credit.

## Decision
- Windows.Media.Ocr (`windows` crate) reads each page that has no text, drawn at 200 dpi. Pages with
  text are left alone. Boxes are turned by the reading's `TextAngle`.
- If a page gives few words, its other three turns are tried, and the one with the most words of
  over three letters is kept.
- Each word is one text object in render mode 3, as wide as it was read and as high as its line,
  written with `FPDFText_SetCharcodes`. `/Rotate` is taken into account.
- Cancel is looked at between pages; `RecognizeAsync` is not cancelled, since its engine stays busy.
- **Proposed:** the empty font, built into the program (Apache 2.0, in `THIRD_PARTY_LICENSES.md`).
- **Proposed:** the Tesseract fallback needs `eng.traineddata`, which the approved installer does not
  hold, and has not read a page yet. Either the owner approves that download, or F5.6 goes without
  the fallback and says so where Windows OCR is missing.

## As built (F5.6, 2026-12-23)
Both proposed points still wait for the owner. Until then:
- The words are in Helvetica, named once in `engine/src/text_layer.rs`. The box height is corrected
  from the font's own ascent and descent, so the 2.6 pt error is gone. A letter outside the Windows Latin
  alphabet is written as `?`, never as another letter, and the reader is told how many there were.
- The Tesseract fallback is written and is used only where Windows has no English OCR; if the program
  or its data is missing, the message says so. It has never read a real page: only its output parser
  is tested, on a sample written by hand.
- Each word but the last of its line carries its space. Pdfium otherwise guesses spaces from the
  gaps and missed some ("inevery").
- The engine goes on drawing pages between the pages it writes.

## Consequences
- The page looks the same to the pixel in Pdfium; a file grows by about 20 bytes a word.
- 500 pages take about 7 s to write, on top of the reading, so both need progress on a worker.
- Lost spaces ("ofa") stay lost for search. A letter outside the 16-bit range is lost in Poppler.
- Pdfium drops unused fonts from the pages it writes, which makes Poppler print a warning.
