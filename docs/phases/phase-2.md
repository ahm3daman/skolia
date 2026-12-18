# Phase 2 — Annotations

**Goal:** Select, highlight, comment, and save it all inside the PDF.

**Phase gate (all must be true before the next phase):** Highlights, comments and text boxes made here open correctly in Acrobat or SumatraPDF, and survive a save/close/reopen.

## Tasks (in order)

### F2.1 · Selection with + handle and Shift-click
- Done when: Drag selects text by character boxes; a + handle at the end extends it; Shift-click extends too.
- Status: planned

### F2.2 · Floating selection bar
- Done when: Bar appears above a selection: colours, comment, copy, LaTeX, search.
- Status: planned

### F2.3 · Named highlight palette
- Done when: User-named colours (definition, result, doubt...), keys 1-9 apply them.
- Status: planned

### F2.4 · Comments and text boxes
- Done when: Sticky comments and free text boxes placed anywhere; editable and movable.
- Status: planned

### F2.5 · Save as standard PDF annotations
- Done when: All marks are standard annotations; verified in two other readers by the round-trip test.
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
