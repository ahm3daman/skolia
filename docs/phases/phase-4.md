# Phase 4 — Notes and library

**Goal:** Side notes and a handwriting notebook linked to each PDF, plus a library.

**Phase gate (all must be true before the next phase):** Moving or renaming a PDF keeps its notes; the notebook works as panel, tab and side by side.

## Tasks (in order)

### F4.1 · Notes database linked by file hash
- Done when: Notes follow a PDF across rename/move; one SQLite file in the app data folder.
- Status: done

### F4.2 · Side-notes panel
- Done when: Typed notes tied to page/selection; click a note to jump to its place.
- Status: planned

### F4.3 · Handwritten notes
- Done when: Pen notes in the notebook with the same brushes as page ink.
- Status: planned

### F4.4 · LaTeX in notes
- Done when: $...$ renders inline in notes; source stays editable.
- Status: planned

### F4.5 · Notes filters
- Done when: Filter notes by colour/tag/page; filters persist per file.
- Status: planned

### F4.6 · Library
- Done when: Folders and tags, recent files, search across titles and notes.
- Status: planned

### F4.7 · Big notebook: resizable panel, own tab, side by side
- Done when: Panel drags from slim to >50% width; opens as a tab; splits 50/50 or to a 2nd monitor; equations dragged in keep a link to their page.
- Status: planned

## Notes for Claude

- Hash = SHA-256 of the file's first and last MB plus size (fast), with a full-hash fallback on collision.
- Notebook pages are vector strokes + typed blocks, stored per PDF; paper styles: ruled, grid, dotted, blank.
- Tabs and split use one docking model (consider `egui_dock`).

## Plan (approved 2026-12-23)

**Owner's decisions**
- Identical copies share notes and ink until one is changed, then each keeps its own.
- A file at the same path with new content (another program saved it): ask once whether to bring its notes along.
- An equation dragged into the notebook is a picture with a page link; LaTeX waits for F5.7.

**Before the features**
1. Spike S4: `egui_dock` 0.14 and a second window that takes the pen and draws our ink. Spike S5: offline LaTeX typesetting in pure Rust (RaTeX first).
2. Corpus: `equations.pdf` (numbered equations, document title set). Identical and look-alike files are made in temp folders by the tests.
3. Split `app/flow.rs`, and `library.rs`, `app.rs`, `notes/lib.rs` before they pass 400 lines; `note_editor.rs` only if F4.2 touches it.

**Tasks**
- F4.1 (notes, app; ADR-0012 on file identity): survives rename, move, our saves and a crash mid-save; look-alikes told apart by full hash. Risk: migrating existing ink.
- F4.2 (notes, app, keymap, theme): window test from selection to jumping back, also on turned pages. Risk: typing triggers shortcuts.
- F4.3 (notes, ink, app): strokes return with every sample; none reach the PDF. Risk: ink code assumes PDF pages.
- F4.4 (app or a new module): a set of formulas renders; bad LaTeX shows its source. Depends on S5.
- F4.5 (notes, app): colour, tag and page combine and persist per file.
- F4.6 (notes, engine, app): search finds titles and notes; missing files handled.
- F4.7 (app, engine, notes): past 50%, tab, split, second window; the equation link jumps back. Depends on S4.

**Owner checks:** after S4 pen in a second window; after F4.2 the feel of side notes; after F4.3 half a page of handwriting (release build); after F4.6 real folders; after F4.7 resizing, dragging, splitting.

Not planned: lasso (in the mockup, not in the criteria), notebook export.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
