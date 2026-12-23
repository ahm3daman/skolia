# S6: Windows OCR, and its words as invisible text

Run 2026-12-23 on Windows 11 (AMD Ryzen 7 5800H), release build, with the `windows` crate 0.101,
`pdfium-render` 0.9.7 and the vendored Pdfium (8206). Code: `spikes/s6-ocr/` (throwaway). From its
folder, with `truth.pdf` made by `python truth.py truth.pdf`:

```powershell
cargo run --release -- write ../../tests/corpus/scan_book.pdf truth.pdf .
```

(`read`, `threads`, `letters` and `big` in place of `write` give the other numbers.)

## Question
Does Windows OCR read a scanned book well and fast enough, and can Pdfium write its words into the
file so that nothing looks different and search finds them in the right place?

## Finding
**Go**, with Windows OCR at 200 dpi and Tesseract's empty font. **The Tesseract fallback is not
proven:** the approved installer holds the program but no language data (below).

### Reading
Wrong letters and median time of three readings, for the four scanned pages of `scan_book.pdf`
(6 x 9 inches, about 120 words each). The last column is a page's drawing time, over the four.

| dpi | page 1 | page 2, skewed 1.5° | page 3, `/Rotate 90` | page 5 | drawing |
|---|---|---|---|---|---|
| 72 | 4.35%, 37 ms | 20.99%, 35 ms | 5.65%, 29 ms | 6.30%, 33 ms | 13-18 ms |
| 100 | 0.14%, 29 ms | 0.15%, 36 ms | 0.35%, 28 ms | 0.50%, 43 ms | 15-20 ms |
| 150 | 0, 33 ms | 0.45%, 42 ms | 0.18%, 31 ms | 0, 35 ms | 11-21 ms |
| **200** | 0, 36 ms | 0.45%, 87 ms | 0.18%, 29 ms | 0, 31 ms | 14-31 ms |
| 300 | 0, 92 ms | 0.45%, 158 ms | 0.18%, 53 ms | 0, 57 ms | 19-38 ms |
| 400 | 0, 93 ms | 0.30%, 215 ms | 0.18%, 80 ms | 0, 85 ms | 29-47 ms |
| 600 | 0, 197 ms | 0.45%, 469 ms | 0.18%, 194 ms | 0, 189 ms | 55-139 ms |

- 150 dpi was enough for this 11.5 pt print. 200 leaves room for smaller print, which was not tried.
- The only errors at 300 dpi are lost spaces: "half a", "of a" and "If the" read as "halfa", "ofa"
  and "Ifthe". Those words are then not found by a whole-word search.
- The skew is measured well (`TextAngle` -1.4 to -1.6). **The boxes are given as if the page had been put
  right:** they must be turned by `TextAngle` about the picture's centre.
- **A page on its side without `/Rotate` gives nothing at all**, not poor text: 0 words as it lies,
  103 words (0.2% wrong letters) turned the right way, 1 word upside down, and 73 words of nonsense on the
  other side. So when few words come back, try the other three turns and keep the one with the most
  words of over three letters (48, against 20 for the nonsense). Each try costs about 30 to 60 ms.
- The largest picture is 10,000 px a side; this machine has `en-GB` and `en-US`.

### Threads and cancelling
- It works from a thread that never called `RoInitialize`, from a multithreaded apartment and from
  a single-threaded one, blocking on `join()` each time (63 to 73 ms, page 1 at 300 dpi).
- One engine a thread scales: 62 ms a page with one thread, 43 with two, 24 with four, 13 with eight.
- `Cancel()` returns at once (under 0.1 ms) and the result is an error, but **the engine goes on
  with the page**: until it is done, the next call fails with "Another RecognizeAsync operation is
  already running!" (up to about 60 ms). A new engine works at once. One page is so short that a
  cancel flag looked at between pages is enough.

### Writing
One text object a word, render mode 3, as wide as the word was read and as high as its line.

| | empty font (Tesseract's `pdf.ttf`) | Helvetica |
|---|---|---|
| Pixels that differ at 150 dpi in Pdfium, all five pages | 0 | 0 |
| Left edge, median / 95% / worst | 0.17 / 0.50 / 1.73 pt | 0.17 / 0.89 / 1.27 pt |
| Right edge | 0.17 / 2.27 / 3.41 pt | 0.43 / 1.11 / 1.57 pt |
| Middle height | 0.87 / 1.20 / 1.73 pt | 2.59 / 2.87 / 3.62 pt |
| File growth, 481 words (1,480,697 bytes before) | 10,786 bytes | 9,909 bytes |
| Outside Latin-1 | kept | lost (`Erdős` becomes `Erdÿs`) |

- Measured with Pdfium's own search against the ink of the same words typeset again, 487 words;
  479 were found with the empty font, and the 8 lost are the merged words above. The turned page
  is no worse than the others (worst: left 0.66, right 2.62, height 1.57 pt).
- Much of the right edge's error is punctuation: every letter of the empty font is as wide, so a
  full stop takes a whole letter's room and the box of "early" in "early." ends short.
- Much of the height error is the measure: the box is the line's, the ink is only the word's.
- Phrases are found across words and across a line end, on all five pages, page 4 (real text, left
  alone) included.
- Poppler's `pdftotext` finds every phrase tried and keeps the order of the lines. Its drawings of
  the five pages at 100 dpi are the same before and after.
- Letters: `“quote” Erdős Łódź π α→β 日本` come back whole in Pdfium's search and in Poppler. `ﬁnd`
  comes back as `find` from Pdfium, so a search for the ligature fails. `𝔸` (outside the 16-bit
  range) works in Pdfium and is lost in Poppler.
- **Use `FPDFText_SetCharcodes` with UTF-16 units**, not `FPDFText_SetText`: with this font the
  latter loses everything outside Latin-1. The font is loaded with `FPDFText_LoadCidType2Font`, our
  own ToUnicode table and a glyph map that sends every code to glyph 1.
- Pdfium drops from a page's resources a font that is named but draws nothing. Poppler then prints
  "Unknown font tag 'F1'" for the four scans; the pages look the same.

### 500 pages
`scan_book.pdf` a hundred times over (148 MB), 48,100 words: written in 7.2 s (14 ms a page),
serialised in 0.16 s, written to disk in 0.15 s, 0.96 MB larger. Not in those numbers: the app's
own steps round a save (backup, second look, hash).

Estimated from that: 20 bytes a word, so 350 words a page make about 3.5 MB. Reading 500 pages like these
at 200 dpi takes about half a minute on one thread, more for larger or denser pages.

### Tesseract
`tesseract-ocr-w64-setup-5.5.6.20261219.exe` can be unpacked without running it or admin rights:
it is an NSIS archive in solid LZMA, read by `unpack_nsis.py` with Python's standard library.
`tesseract.exe` and the 30 DLLs it needs (21.5 MB, 9.2 MB zipped) are in `vendor/tesseract/`, and
`tesseract.exe --version` runs. **No page was read:** the installer downloads `eng.traineddata`
from `tesseract-ocr/tessdata_fast` while installing, and that file is not among the approved
downloads. Also: this build links `libcurl`, which an offline app has no use for.

## Not tried
Print smaller than 11.5 pt, real scans, columns, tables, pages whose box does not start at 0, 0,
Acrobat, and languages other than English.

## Downloads

| File | From | Bytes | SHA-256 |
|---|---|---|---|
| `tesseract-ocr-w64-setup-5.5.6.20261219.exe` | `https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/` | 20,531,742 | `094084a2c183be3b2d834ae5e15a942ebb85695ea164b1364e50d650c931d7e8` |
| `tesseract.exe` (from it) | | 625,152 | `42ed3dd8b7daabf76e08235377090c002b8991a7febe1c4bd894b6cd467d8253` |
| `pdf.ttf` (from it, Apache 2.0) | | 572 | `c7845420925a23d88ed830a63957b8af85a66a8daf8d9fc90e843673b2ef1a59` |
