# Phase 5 — Reading tools

**Goal:** Previews, marks, OCR, equation-to-LaTeX and other research helpers.

**Phase gate (all must be true before the next phase):** A scanned book becomes searchable; a boxed equation returns usable LaTeX in under 1 s on CPU.

## Tasks (in order)

### F5.1 · Hover previews of references, equations and figures
- Done when: Hover or right-click a link shows the target in a card without moving.
- Status: done

### F5.2 · Marks (M + letter, ' + letter)
- Done when: Set and jump to lettered marks across the document.
- Status: done

### F5.3 · Right-click search (arXiv, Scholar, Wikipedia)
- Done when: Selection context menu opens the search in the default browser.
- Status: done

### F5.4 · Split view
- Done when: Two places in one PDF (or two PDFs) side by side, each with its own position.
- Status: done

### F5.5 · Reading ruler
- Done when: A band follows the current line and dims the rest; keyboard and pen friendly.
- Status: done

### F5.6 · OCR for scanned PDFs
- Done when: Invisible text layer added via Windows OCR (Tesseract fallback); scans become selectable and searchable.
- Status: done

### F5.7 · Equation to LaTeX
- Done when: Box an equation, Ctrl Shift L, LaTeX on the clipboard from a local ONNX model; works on scans.
- Status: planned

## Notes for Claude

- OCR and model inference run on a worker pool with progress and cancel.
- Equation-to-LaTeX: start with an existing small ONNX model (e.g. TeXlet or similar); keep it swappable behind a trait; ship the model in vendor/models (not committed).
- Right-click search only opens the system browser; the app itself makes no network calls.

## Plan (approved 2026-12-23)

**Owner's decisions**
- Every Phase 5 session runs on Opus 5.6 at medium effort (instead of Sonnet, this phase only).
- Keys: `M` is for marks; the marker brush moves to `Shift+M`.
- OCR: a "Make searchable" command writes the invisible text into the PDF itself, never unasked; the `.bak` is kept.
- Tesseract runs only where Windows OCR is unavailable.
- The owner's hand checks all wait until F5.7 is done, before the phase review.

**Before the features**
1. Prep: corpus `links.pdf` (internal links to exact places: equation, figure, reference; one turned page), `scan_book.pdf` (scanned pages of known text, some skewed or turned, one that has text already), equation images with their LaTeX. Split `ui/layout.rs` and `engine/lib.rs`; `ui/note_boxes.rs` only if F5.4 touches it.
2. Spike S6: Windows OCR on scans, and invisible text written by Pdfium, found by Poppler. Spike S7: speed and accuracy of `pix2text-mfr-1.5` on this CPU, `pix2text-mfr` if it does poorly. If neither is under 1 s, report it; the gate stays.

**Tasks** (one session each, in order, on local `main`)
- F5.1 (engine, app): the card shows the link's target, the page stays put. Risk: links keep only the page, not the place on it.
- F5.2 (notes, keymap, app): marks survive reopening, renaming and saving. Risk: key clash.
- F5.3 (keymap, app): exact URLs, odd characters included. Risk: the selected words go to that website.
- F5.4 (app, engine, notes): two places or two PDFs, each with its own position. Risk: the app's state assumes one document; the largest change.
- F5.5 (app, theme, keymap): the band follows lines, also on turned pages. Risk: scans have no lines before F5.6.
- F5.6 (new `tools`, engine, app): a scan is searchable after reopening; cancel works. Risk: alignment, save time on big books.
- F5.7 (tools, app): known equations match, timed on this CPU. Risk: the 1 s limit.

**Approved downloads** (into uncommitted `vendor/`; nothing else without asking)
- `breezedeus/pix2text-mfr-1.5` and, if needed, `breezedeus/pix2text-mfr` from Hugging Face (MIT, about 120 MB each).
- ONNX Runtime win-x64 CPU zip from `microsoft/onnxruntime` releases: 1.32.0, or the older one `ort` needs.
- `tesseract-ocr-w64-setup-5.5.6.20261219.exe` from `tesseract-ocr/tesseract` releases, unpacked, not installed; if that needs admin rights, leave it to the owner.
- Crates `ort` and `windows` with their dependencies.

**Running unattended**
- The permission rules in `.claude/settings.json` ask before `powershell`, `pip`, `git merge`, `git tag`, `git push` and others: do not use those, in any spelling. Run the steps of `check.ps1` as cargo commands. Skip and report anything blocked.
- Drive the window in tests without a screen, as in Phase 4; what needs a screen goes on the owner's list below.

**Owner's checklist, after F5.7** (each session adds its lines)
- F5.1: in a paper with links, rest the mouse on a citation, an equation number and a figure number: is the right thing in the card, large enough to read, and is the 0.3 s wait right?
- F5.1: right-click a link: the card and the menu show side by side. Repeat in Sepia, Dim and Dark.
- F5.1: bring the pen near a link: no card, and it draws over the link as before.
- F5.1: click a link: it lands on the exact place, a third of the way down, and Back returns.
- F5.2: press `M` then a letter, scroll far away, press `'` then the letter: you are back where you were, and Alt+Left returns. Is the message at the bottom easy to see, and does it stay long enough (2.5 s)?
- F5.2: `M` and `'` work on your own keyboard layouts, the Arabic one too if you use it; `Shift+M` takes up the marker.
- F5.3: select a few words, right-click them and try each of the three searches: your default browser opens the right page with the right words. (No test opens a real browser, so this is the only check that one opens.)
- F5.3: the same with a word split by a hyphen at the end of a line, and with accents or symbols such as `&` in the selection.
- F5.4: open a book, press `Ctrl+\`, go to another chapter on the right: each side keeps its place. Is the outline of the side in use easy to see, in each page colour? On your keyboard layouts, does `Ctrl+\` work (the toolbar's "Split view" does the same)?
- F5.4: with the right side in use, open a second PDF from Ctrl+P: it opens there. Write with the pen on one side and then straight on the other: the first stroke is never lost, and each is in its own file in Acrobat.
- F5.4: with one PDF on both sides, draw on one: the stroke shows on the other as you draw, with no added lag. Scroll and pinch each side with the touchpad.
- F5.4: with both sides and the notebook open, is there room enough on your screen, and does dragging the dividers and tabs feel right?
- F5.5: in a two-column paper press `F7` (or "Ruler" in the toolbar) and read down with the Down key: is each formula and heading one band, does the page scroll comfortably, and is the dimming right in Paper, Sepia, Dim and Dark? Does `F7` work without Fn on your keyboard?
- F5.5: hover with the pen: the band follows it; write under a line: the band stays while the tip is down, with no added lag. Does it jump about too much between strokes?
- F5.5: in a scanned book the band is plain and follows the pointer: is its height right (24 pt)?
- F5.6: on a copy of a real scanned book press "Make searchable": does the count move, can you read and scroll meanwhile, and does Cancel stop it? How long does it take, and does the laptop stay usable?
- F5.6: afterwards select, search, highlight and use the ruler (`F7`) on the scan: do they follow the printed lines, also in two columns, tables, footnotes and pages scanned askew or sideways? How many words are wrong?
- F5.6: open that file in Acrobat: no error message, the pages look the same, and its search and selection find the words. (Pdfium drops font names nothing uses; Poppler only warns about it, Acrobat is untried.)

Not planned: OCR of handwriting, languages other than English, choosing your own search sites.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
