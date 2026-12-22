# Phase 3 — Pen

**Goal:** Write and draw with pressure from the Huion pen.

**Phase gate (all must be true before the next phase):** Strokes follow pressure with no visible lag, the barrel button erases, and ink shows in other readers.

## Tasks (in order)

### F3.1 · Brushes: pen, pencil, marker, eraser; colour, size, opacity
- Done when: Brush panel sets type, colour, size and opacity; marker is translucent and stays under text.
- Status: done

### F3.2 · Pen/mouse auto-switch and barrel-button eraser
- Done when: Pen draws, mouse selects, no mode switching; barrel button erases while held.
- Status: in progress

### F3.3 · Ink saving (PDF ink + raw strokes in SQLite)
- Done when: Ink appears in other readers; raw points and pressure kept for re-editing.
- Status: planned

## Notes for Claude

- Smooth strokes (e.g. Catmull-Rom or one-euro filter) but never add lag; measure with a test that replays recorded pointer data.
- Pressure curve is configurable; store raw points and pressure, render from them.
- Ink annots saved to the PDF are the 'export'; SQLite keeps the editable source.

## Plan (approved 2026-12-22)

**Barrel-button test (owner, before F3.2).** ADR-0002: the Huion driver keeps the pen buttons. In the Huion software set one to right-click or clear it, then `cd spikes/s1-pen-pressure; cargo run`, draw, and draw while holding it. `barrel=true` means F3.2 reads the button; if not, map it to a key that erases while held (check that the driver holds the key). The same run's `samples.csv` becomes the replay data in `crates/ink/tests/data/`.

Result (2026-12-22): `barrel=true` never appeared, so F3.2 does not read the barrel flag. The recording is `crates/ink/tests/data/pen-hs64.csv` (40 pen strokes; `source=egui` rows have every sample, `wm_pointer` rows only the latest per message). The spike logs no right-click and no keys, so before F3.2 is built, check what the driver sends while the button is held: a right button or a key that stays down.

Second result (2026-12-22, spike now logs keys and buttons): both work as "held". A button set to a key sends one key-down on press and one key-up on release, with no repeats; set to right-click it sends right down and up. Pressing a button can lift the pen's contact (up to 750 ms, sometimes flickering), so the eraser must follow hover movement too. F3.2 reads a key, `X`: a right button could not be told from the mouse's, which opens the page menu.

**Before the features**
1. Split `app/src/app.rs`, `app/src/ui/viewer.rs`, `engine/src/lib.rs` (over 400 lines); new ink code stays out of `engine/src/annots.rs`.
2. Corpus: add a page with ink from another program, never to be changed.
3. Prove drawing pressure-width ink and a marker that keeps text dark in our own appearance stream, checked in Acrobat and Poppler (ADR-0009; Pdfium's ink has one width).

**Tasks**
- F3.1 (ink, app, theme, keymap): brushes, panel, pressure curve, live drawing. Proof: replay test (smoothing, time per event), brush tests. Risk: egui cannot blend a marker under text.
- F3.2 (ink, app, keymap): pen draws, mouse selects, button erases whole strokes. Proof: window tests (pen never selects, hover never draws, erasing stops on release). Risk: a touch finger looks like a pen to egui.
- F3.3 (notes, annot, engine, app): each stroke to SQLite on pen-up, PDF updated after a pause (ADR-0010; a save takes 211-413 ms on a 529-page book). Proof: round trip on turned, cropped and scanned pages; strokes survive a crash and a new file key. Risk: flicker when the saved page replaces live ink.

Limit: if another program changes the PDF, the ink stays visible but cannot be edited. Not planned: tilt, undo.

**Owner checks:** after F3.1 lag, pressure feel, marker look (release build); after F3.2 pen/mouse switching and the button; after F3.3 half a page of writing in a copy of a book, opened in Acrobat.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
