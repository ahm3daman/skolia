# ADR-0009: Ink is drawn as filled outlines appended to the annotation

Status: accepted (2026-12-22, owner agreed)

## Context
Pen strokes must follow pressure, and a marker must keep the text under it dark. Pdfium's ink
drawing (ADR-0007) has one width and a `Normal` blend. Tried in `docs/spikes/s3-ink-appearance.md`.

## Options considered
- **Pdfium's drawing from `/InkList`**: pro, built already; con, one width, washes out text.
- **Our stream through `FPDFAnnot_SetAP`** (ADR-0006): pro, every byte ours; con, no blend mode
  but `Normal` in its `/Resources`: the marker washes out text.
- **Path objects appended to the annotation** (`FPDFAnnot_AppendObject`): pro, any width, alpha
  and `Multiply`, shown right in Acrobat and Poppler; con, Pdfium serialises the stream, more FFI.
- **Write the PDF objects ourselves**: pro, full control; con, a PDF writer of our own, against
  ADR-0004.

## Decision
`annot` turns each stroke's points and widths into its outline; `engine/src/ffi/` appends it as one
filled path (non-zero) per stroke, in the second pass over the saved bytes, after `/InkList` and
the border. The marker's path is blended `Multiply`; pen and pencil are `Normal`.

## Consequences
- On acceptance this replaces ADR-0007's "ink keeps Pdfium's drawing"; squares and sticky comments
  stay as they are.
- `/InkList` holds the centre line and `/BS` or `/Border` one width. A reader that redraws the ink
  (perhaps Acrobat, once it is moved or recoloured) loses the pressure and the blend; not tried.
- About 80 bytes of file per sample drawn. F3.3 thins samples before drawing (about 60 % smaller
  at a 0.1 pt limit on a made-up stroke, S3); SQLite keeps them all.
- A new `pdfium.dll` must be checked for the blend mode and widths; F3.3's round-trip tests do it.
