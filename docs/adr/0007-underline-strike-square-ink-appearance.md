# ADR-0007: Appearances of underline, strike-out, square and ink

Status: accepted (2026-12-22, owner agreed); how ink is drawn is superseded by 0009

## Context
ADR-0003 asks for an explicit `/AP` on every annotation; ADR-0005 lets Pdfium draw highlights.
F2.5 writes the remaining types. Pdfium draws an underline or strike-out along the page's own
bottom edge, whatever way the page is turned: on a landscape page whose text reads upright (as
LaTeX writes it) the underline became a short upright bar beside the word.

## Options considered
- **Let Pdfium draw all of them**: pro, no code; con, wrong lines on landscape pages.
- **Draw the two lines ourselves**: pro, follows the page as displayed; con, about 30 lines and
  the raw FFI route text boxes already use (ADR-0006).

## Decision
`annot` draws the underline and strike-out lines as content-stream operators; `engine` attaches
them with `FPDFAnnot_SetAP` in the second pass over the saved bytes. Square, ink and the sticky
comment keep Pdfium's drawing, as highlights do (ADR-0005). Ink strokes are written to `/InkList`
with `FPDFAnnot_AddInkStroke` (ADR-0003), and line widths with `FPDFAnnot_SetBorder`, in that
same pass, before the page is drawn.

## Consequences
- The lines are level on the page as displayed. Where text itself shows sideways, the underline
  falls at its end, not along it; getting that right needs the text's direction from the engine.
- A save that adds any of these writes the file twice in memory, once in each pass.
- A new `pdfium.dll` must pass `crates/annot/tests/roundtrip/shapes.rs`.
- Nothing in the app makes these four yet: area highlight is F2.6, ink is Phase 3, and no phase
  plans a button for underline or strike-out.
