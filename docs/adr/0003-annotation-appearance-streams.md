# ADR-0003: Annotation writing — go with pdfium-render, generate /AP and /InkList explicitly

Status: superseded by 0004 (crate placement) and by 0005 (the appearance stream of highlights); the other technical findings below still stand

## Context
Phase 0 spike S2 tested whether `pdfium-render` can write Highlight, Ink and FreeText annotations
that round-trip correctly and render in a second reader. Full method, source citations and
independent verification are in `docs/spikes/s2-pdfium-roundtrip.md`.

## Options considered
- **Go with `pdfium-render`, add a thin raw-FFI layer** for the three gaps found (appearance
  streams, QuadPoints order, InkList): pro — proven on the real vendored `pdfium.dll` (build
  161.0.8206.0), all three annotation types render correctly in a second viewer; con — needs
  hand-written FFI calls for what the high-level API doesn't cover.
- **Change plan** (a different PDF engine, or hand-rolling PDF annotation bytes without Pdfium):
  rejected — the gaps found are narrow, well-understood, and solvable with the same crate; nothing
  about them points to Pdfium or `pdfium-render` being the wrong choice.

## Decision
**Go.** Use `pdfium-render` for `crates/annot` (Phase 2), with three required deviations from the
naive high-level API:
1. Generate `/AP` appearance streams explicitly at write time for every annotation type (the
   high-level `objects_mut()` only works for Ink/Stamp; Highlight/FreeText/Underline/StrikeOut/
   Squiggly/Square/Text/Popup need a raw-FFI-built Form XObject, not Pdfium's undocumented lazy
   generation, which only triggers on a full page render (a plain load+save does nothing) and is
   unverified across Pdfium versions).
2. Use the ISO 32000-1 Table 179 `QuadPoints` order (top-left, top-right, bottom-left,
   bottom-right) for Highlight/Underline/StrikeOut/Squiggly — not the order `pdfium-render`'s own
   doc comment describes, which produces a degenerate, invisible appearance in Pdfium itself.
3. Write `/InkList` directly via the raw `FPDFAnnot_AddInkStroke` binding for Ink annotations, not
   just an `/AP` content stream — `pdfium-render` has no high-level wrapper for this.

`crates/annot`'s round-trip tests (required by `.claude/rules/pdf-engine.md`) must check `/AP` and
`/InkList` presence by reading the saved PDF bytes directly (or via a small raw-bindings wrapper),
since `pdfium-render`'s public API cannot assert either itself (`FPDFAnnot_GetAP` is reachable on
the bindings trait but every handle it needs is crate-private).

## Consequences
- ADR-0001's stack choice stands.
- `crates/annot` needs a small raw-FFI helper module (appearance-stream construction, InkList
  writing, `/AP` presence checks for tests) alongside the high-level `pdfium-render` calls.
- Round-trip tests assert on saved bytes for `/AP`/`/InkList`, not on `pdfium-render`'s typed API.
- Not yet confirmed, flagged for later if it matters: whether missing `/InkList` actually breaks
  stroke-reshaping in a real third-party editor, and why FreeText's Pdfium-generated appearance
  only fires on save, not on render (both in `docs/spikes/s2-pdfium-roundtrip.md`, "Pending").
