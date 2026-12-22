# ADR-0006: Text-box lettering is drawn as glyph outlines

Status: accepted (2026-12-22, owner agreed)

## Context
A `FreeText` annotation needs an `/AP` stream (ADR-0003). Tried on the vendored `pdfium.dll`,
Pdfium's own drawing does not wrap, loses line breaks, drops non-Latin letters and lies sideways
on rotated pages, so the ADR-0005 route does not work here. `FPDFAnnot_SetAP` attaches a stream of
our own but gives it no `/Resources`, so the stream cannot name a font, and `pdfium-render` does
not expose the annotation handle the call needs. Sticky comments are unaffected: Pdfium draws
their icon, as for highlights.

## Options considered
- **Outlines in the stream**: pro, no font resource, wraps as laid out, looks the same in every
  reader; con, raw FFI, and no shaping.
- **Let Pdfium generate it**: pro, no code; con, unusable (above).
- **Embed a font and write the PDF objects ourselves**: pro, real text in the appearance; con, a
  PDF writer of our own, against ADR-0004.

## Decision
`annot` lays the text out and draws it as filled paths, using the outlines of Windows' Arial
(read at save time, not shipped; `ttf-parser`). `engine/src/ffi/appearance.rs` attaches the stream
and `/DA` in a second pass over the saved bytes, before the temp file of the usual save.

## Consequences
- The text is stored in `/Contents`; the drawing itself cannot be selected or searched.
- Right-to-left and joined scripts (Arabic), CJK and emoji show as blank or missing glyphs in a
  text box. Sticky comments show any language.
- A reader that redraws the box from `/DA` will use its own Helvetica. The file has no
  `/AcroForm /DR` entry naming `/Helv`; check that Acrobat can still edit the box.
- A text box Skolia did not make can be moved and removed, not re-typed.
- A new `pdfium.dll` must pass the text-box tests in `crates/annot/tests/roundtrip/notes.rs`.
