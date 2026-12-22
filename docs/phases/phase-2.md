# Phase 2 — Annotations

**Goal:** Select, highlight, comment, and save it all inside the PDF.

**Phase gate (all must be true before the next phase):** Highlights, comments and text boxes made here open correctly in Acrobat or SumatraPDF, and survive a save/close/reopen.

## Tasks (in order)

### F2.1 · Selection with + handle and Shift-click
- Done when: Drag selects text by character boxes; a + handle at the end extends it; Shift-click extends too.
- Status: done

### F2.2 · Floating selection bar
- Done when: Bar appears above a selection: colours, comment, copy, LaTeX, search. Copy and search
  work now. Colours, comment and LaTeX are shown disabled until F2.3, F2.4 and Phase 5.
- Status: done

### F2.3 · Named highlight palette, saved
- Done when: User-named colours (definition, result, doubt...), keys 1-9 apply them, and a
  highlight survives save/close/reopen as a standard annotation (temp file, fsync, atomic rename,
  `.bak`, per `.claude/rules/pdf-engine.md` and ADR-0004). Saving changes the document's content
  hash; the app moves that file's reading position and rotations to the new key after a
  successful save.
- Status: done

### F2.4 · Comments and text boxes
- Done when: Comments attached to selected text; free text boxes placed anywhere, editable and
  movable; saved the same way as F2.3. (Changed 2026-12-22 by the owner: sticky comments placed
  anywhere covered the text and drifted from it.)
- Status: done

### F2.5 · Save as standard PDF annotations
- Done when: Every annotation type (highlight, underline, strike, text note, free text, ink,
  square) round-trips; verified in two other readers.
- Status: planned

### F2.6 · Area highlight
- Done when: Drag a rectangle to highlight regions (figures, scans) with no text layer.
- Status: planned

## Notes for Claude

- Text selection uses Pdfium per-character boxes; write unit tests for word/line snapping.
- Every annotation write goes through one module (`crates/annot`) and is covered by the round-trip test from spike S2.
- Never overwrite the user's file without a backup until save has been proven safe (write to temp, fsync, rename).

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
