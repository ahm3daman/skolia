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
- Status: done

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

**Owner's checklist** (work on copies; use the release build, `target/release/app.exe`)

*A two-column paper with links and equations*
1. Links (F5.1): rest the mouse on a citation, an equation number and a figure number. The right thing is in the card, large enough to read, after a comfortable wait (0.3 s). Right-click: card and menu sit side by side. Click: it lands on the exact place, and Back returns. The pen near a link shows no card and draws as before.
2. Marks (F5.2): `M` and a letter, scroll far away, `'` and the letter: you are back, and Alt+Left returns. The message at the bottom stays long enough (2.5 s). Try it on each keyboard layout you use; `Shift+M` takes up the marker.
3. Search (F5.3): select words, right-click, try all three sites: your browser opens with the right words. Try accents, `&` and a word split by a hyphen too. (No test opens a real browser.)
4. Ruler (F5.5): `F7`, then read down with the Down key. Each formula and heading is one band and the page scrolls comfortably. `F7` works without Fn. With the pen: the band follows it, stays while you write, and adds no lag.
5. Equation (F5.7): press Ctrl+Shift+L, drag a box round an equation, press it again, and paste into your LaTeX editor. Is it right, and is the wait bearable: 2 s the first time, then under 1 s? Try selected text and the "LaTeX" buttons as well.
6. Long equation (F5.7): box one of several lines. It should now take about 1 s at most, too short to need Cancel. Comparing the picture with the typeset result, do you notice its mistakes?
7. Page colours: look at the link card, the ruler's dimming and the equation card in Paper, Sepia, Dim and Dark.

*A book, and a second PDF*

8. Split (F5.4): `Ctrl+\`, then another chapter on the right. Each side keeps its place, and the outline shows which one is in use. Scroll and pinch each side; draw on one and the stroke shows on the other without lag.
9. Two PDFs (F5.4): open the second one on the right with Ctrl+P. Write on one side and then straight on the other: no stroke is lost, and in Acrobat each is in its own file. Open the notebook too: is there room enough, and do the dividers and tabs drag well?

*A copy of a real scanned book*

10. Before (F5.5, F5.7): the ruler is a plain band of the right height (24 pt); a boxed equation gives its LaTeX, on a faint or crooked page too.
11. "Make searchable" (F5.6): the count moves, you can read meanwhile, and Cancel stops it. Run it to the end: how long does it take, and does the laptop stay usable?
12. After (F5.6): select, search, highlight and use the ruler. They follow the printed lines, also in columns, tables, footnotes and crooked pages. How many words are wrong? If the book has names with accents (`Erdős`) or Greek, are they found? (Windows reads as English, so it may misread them.)
13. Acrobat (F5.6): that file opens without an error, looks the same, and its search and selection find the words. (Untried so far.)

**Decided by the owner (2026-12-23):** a faster decoder for long equations. Done: 100 tokens in 0.3 s, 296 in 0.7 s, 502 in 1.1 s (ADR-0018).

Not planned: OCR of handwriting, languages other than English, choosing your own search sites.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
