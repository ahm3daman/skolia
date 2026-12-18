# Phase 4 — Notes and library

**Goal:** Side notes and a handwriting notebook linked to each PDF, plus a library.

**Phase gate (all must be true before the next phase):** Moving or renaming a PDF keeps its notes; the notebook works as panel, tab and side by side.

## Tasks (in order)

### F4.1 · Notes database linked by file hash
- Done when: Notes follow a PDF across rename/move; one SQLite file in the app data folder.
- Status: planned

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

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
