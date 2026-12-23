# ADR-0017: OCR text goes into the PDF as invisible words

Status: accepted (2026-12-23, the approved Phase 5 plan and spike S6; the owner accepted the empty
font, the download of Tesseract's data, and shipping Tesseract the same day)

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
- The empty font is built into the program (`crates/engine/assets/pdf.ttf`, Apache 2.0, in
  `THIRD_PARTY_LICENSES.md`).
- The Tesseract fallback uses `eng.traineddata`, which the approved installer does not hold:

  | File | From | Bytes | SHA-256 |
  |---|---|---|---|
  | `eng.traineddata` | `https://github.com/tesseract-ocr/tessdata_fast/raw/65727574dfcd264acbb0c3e07860e4e9e9b22185/` (tag 4.1.0) | 4,113,088 | `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2` |

  `scripts/get-models.ps1` fetches it into `vendor/tesseract/tessdata/`; the program itself is unpacked
  by hand (`docs/spikes/s6-ocr.md`).

## As built (F5.6, 2026-12-23)
- The first version wrote Helvetica, with `?` for letters it lacks. Its files stay as they are: they open
  and search as before, and are not written again.
- The empty font is loaded and written with `pdfium-render`'s own `load_cid_type2_from_bytes` and
  `set_charcodes`, so nothing was needed in `ffi/`.
- All its letters are as wide, so a full stop pushed the letters before it up to 3.4 pt to the left.
  Punctuation at the ends of a word is therefore a text object of its own, with half a letter's
  room. Distance of 475 words' edges from the same text typeset, median / 95%:

  | | Helvetica | Empty font, whole words | Empty font, as built |
  |---|---|---|---|
  | Left | 0.38 / 0.88 pt | 0.12 / 0.38 pt | 0.12 / 0.38 pt |
  | Right | 0.25 / 0.62 pt | 0.25 / 2.38 pt | 0.25 / 0.50 pt |
  | Middle height | 1.00 / 1.17 pt | 0.92 / 1.09 pt | 0.92 / 1.09 pt |

  A few words are further off than in Helvetica: at worst 2.4 pt, against 1.1.
- A letter outside the 16-bit range (`𝔸`) is written as its two halves. Skolia finds it; Poppler and
  xpdf lose it, and only it. The reader is not told, as OCR of English does not give any.
- The Tesseract fallback is used only where Windows has no English OCR; if the program or its data is
  missing, the message says so. On `scan_book.pdf`, release build, drawing included:

  | | page 1 | page 2, crooked | page 3, `/Rotate 90` | page 5 | time a page |
  |---|---|---|---|---|---|
  | Windows, wrong letters | 0 | 0.45% | 0.18% | 0 | 0.06 s |
  | Tesseract, wrong letters | 0 | 0.30% | 0.18% | 0 | 0.46 s |

- Its first real pages showed two mistakes, both put right in `tools/src/ocr/tesseract.rs`. It gives upright
  boxes on a crooked page, up to 8 pt too high: the lean is worked out from the lines. It reads a page
  lying on one of its sides, with boxes that run down it: such lines are left out, so the page is turned
  and read again, as with Windows. A line printed up a margin is lost with them, and
  so is a page on its side without a single word of over three letters ("Act II").
- Each word but the last of its line carries its space. Pdfium otherwise guesses spaces from the
  gaps and missed some ("inevery").
- The engine goes on drawing pages between the pages it writes.

## Consequences
- The page looks the same to the pixel in Pdfium; a file grows by about 20 bytes a word.
- 500 pages take about 7 s to write, on top of the reading, so both need progress on a worker.
- Lost spaces ("ofa") stay lost for search. A letter outside the 16-bit range is lost in Poppler.
- Pdfium drops unused fonts from the pages it writes, which makes Poppler print a warning.

## Tesseract goes into the release zip
Decided by the owner (2026-12-23). It is used only where Windows has no English OCR. On top of what
ADR-0018 lists, the zip has to hold, in `tesseract/` next to `app.exe`:

| File | From |
|---|---|
| `tesseract.exe` and its 30 DLLs (21.5 MB, 9.2 MB zipped) | `vendor/tesseract/` |
| `tessdata/eng.traineddata` (4.1 MB, 2.0 MB zipped) | `vendor/tesseract/tessdata/` |
| Tesseract's `LICENSE`, and the licences of the libraries in those DLLs | `vendor/tesseract/`; the libraries' **must be collected before a release is shared** (some, such as `libiconv` and `libintl`, are LGPL, which asks for more than a notice) |

This build links `libcurl`, which can fetch a picture from a web address. Skolia only ever hands it
a picture through a pipe, so it has no address to fetch, but an offline app would do better with a build
without it.
