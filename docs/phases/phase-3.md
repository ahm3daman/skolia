# Phase 3 — Pen

**Goal:** Write and draw with pressure from the Huion pen.

**Phase gate (all must be true before the next phase):** Strokes follow pressure with no visible lag, the barrel button erases, and ink shows in other readers.

## Tasks (in order)

### F3.1 · Brushes: pen, pencil, marker, eraser; colour, size, opacity
- Done when: Brush panel sets type, colour, size and opacity; marker is translucent and stays under text.
- Status: planned

### F3.2 · Pen/mouse auto-switch and barrel-button eraser
- Done when: Pen draws, mouse selects, no mode switching; barrel button erases while held.
- Status: planned

### F3.3 · Ink saving (PDF ink + raw strokes in SQLite)
- Done when: Ink appears in other readers; raw points and pressure kept for re-editing.
- Status: planned

## Notes for Claude

- Smooth strokes (e.g. Catmull-Rom or one-euro filter) but never add lag; measure with a test that replays recorded pointer data.
- Pressure curve is configurable; store raw points and pressure, render from them.
- Ink annots saved to the PDF are the 'export'; SQLite keeps the editable source.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
