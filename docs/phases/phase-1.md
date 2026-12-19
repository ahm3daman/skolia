# Phase 1 — Core viewer

**Goal:** Open, render and move around PDFs fast.

**Phase gate (all must be true before the next phase):** A 500-page paper opens in under 1 s, scrolls smoothly at 60 fps on your laptop, and reopens where you left it.

## Tasks (in order)

### F1.1 · Workspace and app shell
- Done when: Cargo workspace with crates from ARCHITECTURE.md; `cargo run -p app -- file.pdf` opens a window; CI-style check script passes.
- Status: done

### F1.2 · Fast page rendering (visible pages only, cache)
- Done when: Only visible pages render; tiles cached; 500-page PDF scrolls at 60 fps; memory stays bounded.
- Status: planned

### F1.3 · Zoom and fit-to-width
- Done when: Ctrl +/-, Ctrl 0, fit width, fit page; zoom keeps the point under the cursor fixed.
- Status: planned

### F1.4 · Search
- Done when: Ctrl F finds all hits with highlights and next/prev; runs off the UI thread.
- Status: planned

### F1.5 · Outline and thumbnails
- Done when: Bookmarks tree and page thumbnails; clicking jumps; current section highlighted.
- Status: planned

### F1.6 · Back/forward and 'Back to page N'
- Done when: Every jump is recorded; Alt Left/Right work; a floating 'Back to page N' appears after a link jump.
- Status: planned

### F1.7 · Reopen position and quick open
- Done when: Files reopen at last page and zoom; Ctrl P fuzzy-finds previously opened files.
- Status: planned
- Note: brings in a minimal `notes` crate early (one migration, a `positions` table keyed by content hash); "library" here means files opened before, not the full Phase 4 library.

### F1.8 · Page modes: paper, sepia, dark, dim
- Done when: Modes switch live without re-rendering stalls; images keep sensible colours in dark mode.
- Status: planned

### F1.9 · Rotate a single page
- Done when: Rotate one page in the view, others untouched; the rotation is remembered per document (reading-position style, not a saved PDF edit).
- Status: planned
- Note: saved rotation (writing the edit into the PDF) is Phase 2 (`annot`) work, not this task.

## Notes for Claude

- Use `phase-kickoff 1` first: it confirms the crate layout and makes the task order.
- Rendering must happen off the UI thread; cache rendered tiles by (page, zoom bucket).
- Add `tests/corpus/` PDFs early (see `pdf-corpus` skill): long paper, scanned book, rotated pages, encrypted, broken xref.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
