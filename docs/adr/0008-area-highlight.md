# ADR-0008: An area highlight is a Highlight annotation

Status: accepted (2026-12-22, owner agreed)

## Context
F2.6 highlights a dragged rectangle on pages with or without text. The PDF rules named `Square`
for it, but Pdfium draws a Square's fill with `Normal` blending, which fades what is under it.

## Options considered
- **Highlight with one quad over the rectangle**: pro, `Multiply` (ADR-0005), and listing, removal
  and comments already work; con, a text mark with no text under it, so a reader that copies a
  highlight's words finds none.
- **Square with a see-through fill**: pro, says "shape" to other readers; con, washed-out figures
  unless we write the PDF objects ourselves, and new engine code for fill, removal and comments.

## Decision
`annot::highlight` with the rectangle as its only quad. Nothing marks it apart from a text
highlight, and nothing needs to.

## Consequences
- No new code in `engine` or `annot`; `crates/annot/tests/roundtrip/area.rs` checks it.
- `Square` stays written by the engine (ADR-0007) and unused by the app.
