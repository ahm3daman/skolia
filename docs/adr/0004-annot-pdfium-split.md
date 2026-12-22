# ADR-0004: Annotation writing — `annot` builds the bytes, `engine` owns the Pdfium calls

Status: accepted

## Context
ADR-0003 put the `pdfium-render` calls for annotation writing in `crates/annot`. That conflicts
with `docs/ARCHITECTURE.md`'s rule that `engine` is the only crate that touches Pdfium, over one
channel to one owner thread. ADR-0003's three technical findings (explicit `/AP` generation,
ISO 32000-1 Table 179 QuadPoints order, raw `FPDFAnnot_AddInkStroke` for `/InkList`) stand; only
which crate issues the Pdfium calls changes.

## Options considered
- **Split by data, not by call site**: `annot` holds the annotation model and pure functions that
  build QuadPoints and `/AP` appearance-stream bytes from it; `engine` takes that as plain data,
  makes every Pdfium/raw-FFI call (including `FPDFAnnot_AddInkStroke`) and saves — pro: keeps
  ARCHITECTURE.md's single-owner-thread rule, `annot`'s byte-building functions are unit-testable
  with no Pdfium handle; con: `engine` gains an annotation-writing request type and grows its
  request enum.
- **Keep ADR-0003 as written** (annot calls pdfium-render directly): rejected — breaks the
  one-thread-owns-Pdfium invariant the rest of the app relies on for thread safety.
- **Move the whole annotation model into `engine`**: rejected — mixes PDF-write plumbing with the
  annotation domain model; `annot` depends on `engine` types only through plain data per
  ARCHITECTURE.md, so the model belongs on the `annot` side of that boundary.

## Decision
**Split by data.** `crates/annot` owns the annotation model and the pure, Pdfium-free functions
that compute QuadPoints and build `/AP` appearance-stream bytes. `crates/engine` adds a save
request that takes those as plain data, issues all `pdfium-render` and raw-FFI calls on its owner
thread (including `FPDFAnnot_AddInkStroke` for `/InkList`), and does the save (temp file, fsync,
atomic rename, `.bak`) per `.claude/rules/pdf-engine.md`.

## Consequences
- Supersedes ADR-0003's crate placement; ADR-0003's three technical findings are unchanged and
  still required.
- `crates/annot`'s round-trip tests build the expected bytes directly (no Pdfium handle needed)
  and compare against what `engine` saved.
- `engine`'s request enum (`crates/engine/src/lib.rs`) gains a save-annotations request; keep it
  behind the same channel/reply pattern as `Open`, `RenderPage` and `Search`.
