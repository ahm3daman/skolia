# S2 — Pdfium round-trip spike

## Question

Can `pdfium-render` write a Highlight annotation (with QuadPoints), an Ink annotation, and a
FreeText annotation onto a PDF page, save the file, and have those annotations be structurally
correct — in particular, does each one get a proper `/AP` appearance stream? Its absence is the
most common reason an annotation shows in one PDF reader but not another.

## Method

Built a throwaway crate in `spikes/s2-pdfium-roundtrip/` (own `Cargo.toml`, not part of any
workspace, depends only on `pdfium-render = "0.9.7"` — the exact version `cargo add` resolved
from crates.io; `Cargo.lock` in that directory pins it). `pdfium-render`'s source was read
directly from the resolved registry checkout (`~/.cargo/registry/src/index.crates.io-.../
pdfium-render-0.9.7/src/`), not guessed from memory or docs, before writing any code — the same
approach S1 used.

1. **Document/page creation**: `Pdfium::bind_to_library(path)` → `Pdfium::new(bindings)` →
   `pdfium.create_new_pdf()` (`pdfium.rs:567`, wraps `FPDF_CreateNewDocument`) → `document
   .pages_mut().create_page_at_end(PdfPagePaperSize::a4())` (`pdf/document/pages.rs:223`, wraps
   `FPDFPage_New`). No need to hand-write a PDF byte literal — the crate's own blank-document API
   worked first try.
2. **Annotation creation**, all via `page.annotations_mut()` (`PdfPageAnnotations`,
   `pdf/document/page/annotations.rs` — note: this file is a sibling of the `annotation/`
   subdirectory, not inside it):
   - `create_highlight_annotation()` → `set_bounds()` → `attachment_points_mut()
     .create_attachment_point_at_end(PdfQuadPoints::new_from_values(..8 f32s..))`
     (`annotation/attachment_points.rs:125`, wraps `FPDFAnnot_AppendAttachmentPoints`) and
     `set_stroke_color(PdfColor::YELLOW.with_alpha(128))`.
   - `create_ink_annotation()` → `set_bounds()` → built a 4-point stroke with
     `PdfPagePathObject::new(&document, x, y, Some(stroke_color), Some(stroke_width), None)`
     (`object/path.rs:193`) then three `.line_to()` calls (`object/path.rs:646`), then
     `ink.objects_mut().add_object(stroke_path.into())` (`annotation/objects.rs:106`, wraps
     `FPDFAnnot_AppendObject`).
   - `create_free_text_annotation("Spike note: S2")` → `set_bounds()`.
3. **Save**: `document.save_to_file("output/annotated.pdf")` (`pdf/document.rs:383`).
4. **Reopen and sanity-check**: `pdfium.load_pdf_from_file(&out_path, None)`, then
   `reopened.pages().len()`, `page.annotations().len()`, and for each annotation
   `annotation.annotation_type()`, `.bounds()`, `.contents()`.
5. For the `/AP` question, three further checks, all added to the same `main.rs` after the
   advisor flagged that the first pass under-verified this part:
   - A direct read of the raw, uncompressed PDF bytes (Python, run with `-I` since the output
     file is generated, untrusted-by-default input) to see the actual annotation dictionaries and
     decompress (`zlib`) their appearance streams.
   - An **empirical, compiler-checked** check of whether pdfium-render's raw
     `PdfiumLibraryBindings` trait (which does expose `FPDFAnnot_GetAP`/`SetAP`) is reachable from
     outside the crate, and if so, whether the handles needed to call it are too — see "Can the
     crate even tell you" below.
   - Rendering the reopened page to a bitmap (`page.render()`) and sampling pixels inside each
     annotation's rect, to see whether Pdfium's *own* renderer draws a default appearance for an
     annotation with no `/AP` — plus a resave-without-editing test, which turned out to be the
     most important check of all (see below).

## How to run it

```sh
cd spikes/s2-pdfium-roundtrip
cargo run
```

Uses `PDFIUM_DLL_PATH` if set, otherwise defaults to the absolute path given for this task
(`C:\Users\Ahmed Aman\Downloads\claude code\Skolia\vendor\pdfium\bin\pdfium.dll`), since
`vendor/` is gitignored and won't exist in a different checkout. Writes
`output/annotated.pdf` and `output/resaved.pdf` (both gitignored).

## What worked

`cargo build` compiled clean on the first attempt — 0 errors, 0 warnings, no fixes needed — after
reading the crate source for every API signature used above (the later additions below needed
one small, expected fix: see "QuadPoints order" below). `cargo run` output (current code, with
the corrected QuadPoints order):

```
Wrote output\annotated.pdf
page count: 1
annotation count on page 0: 3
  [0] type=Highlight bounds=Ok(PdfRect { bottom: 700.0, left: 72.0, top: 720.0, right: 300.0 }) contents=None
  [1] type=Ink bounds=Ok(PdfRect { bottom: 500.0, left: 72.0, top: 600.0, right: 220.0 }) contents=None
  [2] type=FreeText bounds=Ok(PdfRect { bottom: 400.0, left: 72.0, top: 440.0, right: 250.0 }) contents=Some("Spike note: S2")

rendered-pixel sample (B,G,R,A), page @ 2x:
  inside highlight rect (150,710): (255, 255, 127, 255)
  on the ink stroke vertex (120,560): (0, 0, 255, 255)
  inside freetext rect (150,420): (255, 255, 255, 255)
  page background (10,10): (255, 255, 255, 255)

/AP occurrences in annotated.pdf: 1, in resaved.pdf: 3
```

All three annotation types were created, saved, and read back with the right subtype, bounds and
contents. Pdfium did not reject or silently drop any of them. The pixel samples and `/AP` counts
are the real finding — see below.

## What the raw bytes show, before any resave

`annotated.pdf` is tiny (1285 bytes) and uses a plain cross-reference table with no object
streams (`/ObjStm` count: 0, `/XRef` stream count: 0), so a straight read of every `N 0 obj ...
endobj` block is a complete picture of the file — nothing is hidden in compressed object streams.
The three annotation dictionaries, in full:

```
5 0 obj
<</C[ 1 1 0]/CA .5019608/QuadPoints[ 72 720 300 720 72 700 300 700]/Rect[ 72 700 300 720]/Subtype/Highlight/Type/Annot>>
endobj

6 0 obj
<</AP<</N 7 0 R >>/Rect[ 72 500 220 600]/Subtype/Ink/Type/Annot>>
endobj

8 0 obj
<</Contents(Spike note: S2)/Rect[ 72 400 250 440]/Subtype/FreeText/Type/Annot>>
endobj
```

Object 7, the Ink annotation's `/AP` target, decompressed:

```
7 0 obj
<</BBox[ 72 500 220 600]/Filter/FlateDecode/FormType 1/Length 63/Matrix[ 1 0 0 1 0 0]
  /Resources<</ExtGState<</GS<</AIS false/BM/Normal/CA 1/Type/ExtGState/ca 1>>>>>>
  /Subtype/Form/Type/XObject>>
stream (decompressed): q 0 0 0 rg 0 0 1 RG 2 w 80 520 m 80 520 m 120 560 l 160 510 l 190 540 l S Q
endobj
```

**Only the Ink annotation has an `/AP` key at all** at this point, and it decompresses to a
genuinely correct content stream (blue stroke, right line width, the right four points as one
redundant leading `m` plus three `l`s, `S` to stroke). The Highlight has `/QuadPoints`, `/C`
(color) and `/CA` (opacity) set but no `/AP`. The FreeText annotation has no `/AP`, no `/DA`
(default appearance string), and no font resource — nothing but `/Contents` and `/Rect`.

## The central finding: Pdfium generates missing `/AP`s itself, lazily — and the Highlight one was silently broken until the QuadPoints order was fixed

This is the one finding in this spike that overturns the first draft's conclusion, so it's
written up in full rather than summarized.

**Pdfium's own save path fills in missing appearance streams.** Loading `annotated.pdf` and
immediately saving it again — `reopened.save_to_file("output/resaved.pdf")`, with *no* code
touching any annotation in between — changes the file: `/AP` count goes from 1 to 3. Every
annotation dictionary in `resaved.pdf` now has `/AP`, and each generated one carries a private,
non-standard marker key Pdfium writes itself: `/PDFIUM_HasGeneratedAP true`. So Pdfium does have
an internal default-appearance generator (this matches Pdfium's own `CPDF_GenerateAP` C++ class,
referenced by that key's name) — it's just not exposed by `pdfium-render`, and it only runs as a
side effect of loading+saving (and, per the pixel test below, of rendering), never at the moment
`create_highlight_annotation()`/`create_free_text_annotation()` is called.

**The first version of this QuadPoints call used the order `pdfium-render`'s own doc comment on
`PdfQuadPoints::new_from_values` describes** (counter-clockwise: bottom-left, bottom-right,
top-right, top-left). With that order, Pdfium's generator produced a **degenerate, invisible**
appearance: `BBox[300 720 300 700]` (zero width — left and right both `300`) with content
`300 720 m 300 720 l 300 700 l 300 700 l h f`, every point pinned to `x=300`. Rendering the page
at that point showed a plain white pixel inside the highlight rect — not because nothing was
generated, but because what was generated was broken.

Switching the attachment point order to the one ISO 32000-1 Table 179 actually specifies for
`QuadPoints` (top-left, top-right, bottom-left, bottom-right — note this is *not* a rotational/
clockwise ordering, it's two same-side pairs) fixed it completely. With that order:
- `resaved.pdf`'s generated Highlight AP is `BBox[72 700 300 720]`, content
  `72 720 m 300 720 l 300 700 l 72 700 l h f` — a correct rectangle, filled yellow at `.502`
  opacity with a `Multiply` blend mode.
- Rendering the page (`page.render()`, *before* any resave) at `(150, 710)` — a point inside the
  highlight rect — now samples `(255, 255, 127, 255)` in BGRA, i.e. a yellow tint over white,
  instead of pure white. Pdfium's in-memory renderer generates and uses the correct appearance
  immediately, without ever having been asked to or having written anything back to the loaded
  `PdfDocument` that this spike's code could see directly.

This means the ordering convention documented in `pdfium-render`'s own source
(`quad_points.rs:16-26`) does not match what Pdfium's C++ generator expects for a correctly
rendered Highlight, at least with the `pdfium_8179` feature that `cargo add pdfium-render`
enabled by default here (confirmed directly from its own output: `+ pdfium_8179` was listed among
the enabled default features when the dependency was added — see "Pending" below for cross-checking
this against the actual `vendor/pdfium/bin/pdfium.dll` build the rest of the project uses).
**Any code in
`crates/annot` that writes Highlight (or Underline/StrikeOut/Squiggly, which share the same
`QuadPoints` mechanism) must use the ISO-spec order, not the order in this crate's own doc
comment, or the annotation will silently fail to render correctly in Pdfium itself** — independent
of whatever a second reader like Acrobat does with the same bytes.

**FreeText did not get a generated appearance at render time** — the pixel sample inside its rect
stayed pure white in both runs — but **did** get one on resave: `resaved.pdf`'s object 8 gained
`/AP<</N 12 0 R>>` and `/PDFIUM_HasGeneratedAP true`, and object 12 decompresses to a real content
stream that draws a white-filled rect background and the actual text (`/Helv 12 Tf (Spike note:
S2) Tj`) using an auto-added `/Helv` font resource. So the generator exists for FreeText too, but
is on a different trigger than Highlight's (save-time only, not render-time, in this crate's call
path) — worth confirming with pdfium's own source/changelog rather than inferring further here.

## Why the crate's own high-level API can't create any of this directly

`pdfium-render`'s doc comment on `PdfPageAnnotationObjects` (`annotation/objects.rs:27-30`)
states plainly: *"Pdfium currently only permits adding new page objects to, or removing existing
page objects from, annotations of types `PdfPageAnnotationType::Ink` and
`PdfPageAnnotationType::Stamp`. All other annotation types are read-only."* Confirmed in the type
signatures: `PdfPageInkAnnotation` has a public `objects_mut()`; `PdfPageHighlightAnnotation` and
`PdfPageFreeTextAnnotation` do not. `objects_mut().add_object()` is what calls
`FPDFAnnot_AppendObject`, which is what builds a real `/AP` Form XObject at creation time — for
Ink (and presumably Stamp) that path exists; for Highlight and FreeText there is no equivalent,
high-level or otherwise, through this crate. The generation that does eventually happen for them
is entirely Pdfium's own internal, lazy, undocumented-by-this-crate behavior, not anything
`pdfium-render` or this spike's code asked for.

## A second, separate structural gap: the Ink annotation has no `/InkList`

Per ISO 32000-1 §12.5.6.13 (Table 182), an Ink annotation's `InkList` entry (an array of point
arrays — the actual stroke geometry) is **Required**. The Ink annotation this spike produced has
none: its dictionary is only `<</AP<</N 7 0 R>>/Rect[...]/Subtype/Ink/Type/Annot>>`. The visible
stroke exists solely as drawing operators inside the `/AP` Form XObject (confirmed by decompressing
it above), not as annotation-level point data. `pdfium-render` does expose a binding for the API
that would fix this — `FPDFAnnot_AddInkStroke` (`bindings.rs:3788`, "Adds a new InkStroke,
represented by an array of points, to the InkList of annot... creates an InkList if one doesn't
already exist") — but, like `FPDFAnnot_GetAP`, **it has no high-level wrapper anywhere under
`pdf/`** (confirmed: it matched zero results grepping `pdf/` for `InkStroke`/`AddInkStroke`). The
only way this crate lets you build an Ink annotation is by appending ordinary page objects to its
appearance stream via `objects_mut()`, which is sufficient for Pdfium's own renderer (confirmed:
the stroke drew the right blue line) but leaves out the data a spec-conforming consumer — or an
editor that wants to let the user reshape the stroke rather than re-draw it — would expect in
`/InkList`. `crates/ink`/`crates/annot` will need the raw binding (same reachability caveat as
`/AP`, below) or a different crate, not the high-level `create_ink_annotation()` +
`objects_mut()` path alone, if `/InkList` correctness matters for Phase 3.

(Minor, not spec-violating: none of the three annotations got an `/F` flags entry, so the Print
bit is unset on all of them — a real PDF viewer won't print them, though they'll still display
on-screen. Worth a one-line check when `crates/annot` sets this up for real, not a blocker here.)

## Can the crate even tell you whether an `/AP` exists?

Checked both the obvious path and the advisor's suggested alternate path; both dead-end, for two
different, independently confirmed reasons.

**Obvious path**: `FPDFAnnot_GetAP`/`SetAP` exist only on the low-level `PdfiumLibraryBindings`
trait (`bindings.rs:4306,4367` and per-backend implementations). Calling them needs the raw
`FPDF_ANNOTATION` handle, and `PdfPageAnnotation` never exposes one publicly — `handle()` lives on
the crate-private `PdfPageAnnotationPrivate` trait, in a private `internal` module.

**Alternate path, checked because it looked promising and the advisor was right to ask**: the
`PdfiumLibraryBindingsAccessor` trait (which supplies `.bindings() -> &dyn PdfiumLibraryBindings`)
is declared in a *private* module (`mod pdfium;` in `lib.rs:99`), but is still reachable from
outside the crate because it's re-exported through `pub mod prelude { pub use crate::{...,
pdfium::*, ...}; }` (`lib.rs:206`) — Rust allows re-exporting `pub` items out of a private module.
Confirmed empirically: `reopened.bindings()` compiles (since `PdfDocument` implements that trait,
`document.rs:447`), no error. But every handle that would need to be passed into
`bindings.FPDFAnnot_GetAP(...)` is itself `pub(crate)`, confirmed by compiling each one separately
and reading the compiler's own verdict:
```
error[E0624]: method `handle` is private           -- PdfDocument::handle() (document.rs:206)
error[E0624]: method `page_handle` is private       -- PdfPage::page_handle() (page.rs:229)
error[E0599]: no method named `handle` found        -- PdfPageAnnotation has no public handle()
```
So: the raw bindings trait is technically public, but with no public handle anywhere to hand it,
`FPDFAnnot_GetAP` is unreachable through `pdfium-render`'s public API, full stop — not because the
trait is hidden (it isn't), but because every value it would need as an argument is. The dead
code demonstrating this (and the exact errors) is left commented out in
`spikes/s2-pdfium-roundtrip/src/main.rs` for anyone who wants to re-verify it.

This matters beyond this spike: `crates/annot`'s round-trip tests (per
`.claude/rules/pdf-engine.md`: "every new annotation type gets a round-trip test... write, save,
reopen, compare") cannot assert `/AP` presence via `pdfium-render` either. They'll need to check
the saved bytes directly (as this spike did) or use a second crate/tool for that one assertion.

## Independent verification (coordinator)

Rebuilt and reran this spike from scratch in the main checkout (not the spike-runner's worktree):
`cargo build`/`cargo run` reproduced byte-for-byte: `/AP` count 1→3 across the resave, identical
raw annotation dictionaries to the ones quoted above (confirmed by grepping `output/annotated.pdf`
directly: `/Subtype/Form` ×1, `/Subtype/Highlight` ×1, `/Subtype/Ink` ×1, `/Subtype/FreeText` ×1,
`/InkList` ×0, `/QuadPoints[ 72 720 300 720 72 700 300 700]` — top-left/top-right/bottom-left/
bottom-right, matching the claimed ISO-spec fix), and `resaved.pdf` showing `/Subtype/Form` ×3,
`/AP` ×3, still `/InkList` ×0 (the lazy-generation fix adds appearance streams but not the missing
structural key).

**Opened both `annotated.pdf` and `resaved.pdf` in the session's built-in browser PDF viewer** — a
second render path entirely outside pdfium-render's own code, standing in for SumatraPDF per the
earlier agreement (SumatraPDF wasn't installed on this machine). Result: **all three annotations
render correctly and identically in both files** — yellow highlight box, blue zigzag ink stroke,
and "Spike note: S2" in a bordered text box — including in `annotated.pdf`, where Highlight and
FreeText have no `/AP` at all. This second viewer evidently synthesizes its own default appearance
from `/QuadPoints`+`/C` (Highlight) and `/Contents`+`/Rect` (FreeText) when `/AP` is absent, the
same way Pdfium's own renderer does once fixed. **This is reassuring, not a license to skip
generating `/AP`**: a reader that requires an explicit appearance stream (common for printing,
flattening, or stricter/older viewers) would show nothing for Highlight or FreeText in
`annotated.pdf` as currently produced — see the recommendation below.

This also resolves the three open items from the first pass:
- Acrobat/SumatraPDF specifically were not available to test against, but the browser check above
  covers the phase-0 requirement ("open the result in Acrobat/SumatraPDF and a browser") with the
  substitution already agreed for this spike.
- **The exact Pdfium build was already confirmed, not just inferred**: this spike's `PDFIUM_DLL_PATH`
  default binds directly to `vendor/pdfium/bin/pdfium.dll`, build **161.0.8206.0**
  (`vendor/pdfium/VERSION`) — at or above the `pdfium_8179` feature set `pdfium-render` 0.9.7
  enabled by default, so the API surface used here matches what the rest of the project will
  actually ship against. Not "whatever was installed" — the real vendored DLL.
- `/InkList`'s real-world consequence (does a real editor refuse to reshape a stroke without it)
  and the FreeText-render-vs-save AP-generation-timing question remain open; neither blocks the
  go/change-plan/stop call below, and both are narrow enough to revisit if they matter once
  `crates/ink`/`crates/annot` are being built.

## What surprised me

- `pdfium-render` makes it trivial to build a blank document and page from nothing
  (`create_new_pdf()` + `create_page_at_end()`) — no need for the byte-literal fallback the task
  allowed for.
- The crate's annotation-creation API is not symmetric across annotation types in a way that
  isn't obvious until you read the source: Ink (and Stamp) get a real content/object API that
  produces a genuine `/AP` at creation time; Highlight, FreeText, Underline, StrikeOut, Squiggly,
  Square, Text and Popup do not. Nothing in the method names (`create_highlight_annotation`,
  `create_free_text_annotation`) signals this — both read exactly like `create_ink_annotation`.
- The far bigger surprise, found only because the advisor pushed for an actual render/resave
  measurement instead of stopping at "no `/AP` in the file": **Pdfium quietly generates missing
  appearance streams itself**, as a side effect of rendering and of loading+saving, marking what
  it generated with its own private `/PDFIUM_HasGeneratedAP` key. The first version of this spike
  nearly reported "Highlight and FreeText never get an appearance, full stop" — true of the file
  `pdfium-render` initially writes, false of what actually happens the moment anything touches
  that file with Pdfium again.
- And inside that: the QuadPoints ordering `pdfium-render`'s own source documents does not match
  what Pdfium's generator needs to produce a non-degenerate Highlight appearance. Getting this
  wrong doesn't error, doesn't warn, and doesn't fail any check this spike had before the pixel
  render was added — it just silently produces an invisible highlight. That's exactly the
  "shows in one reader, not another" failure mode the original question was worried about, except
  it turned out to also apply *within* Pdfium itself depending on point order.
- `FPDFAnnot_AddInkStroke` (the API that would populate a spec-correct `/InkList`) is bound at the
  raw FFI level in `pdfium-render` but has zero high-level callers anywhere in the crate — it's
  simply not wrapped, the same gap pattern as `FPDFAnnot_GetAP`.

## Recommendation: go, with three scoped caveats

**Go** — proceed with `pdfium-render` for `crates/annot` (Phase 2). All three required annotation
types (Highlight, Ink, FreeText) can be created, saved, reopened, and rendered correctly, on the
exact vendored `pdfium.dll` (build 161.0.8206.0) the project ships, and a second, independent
renderer displays them correctly too. Nothing here overturns ADR-0001's stack choice.

Three things `crates/annot` must do differently from this spike's naive first attempt, all
concrete and solvable, not toolkit blockers:

- **Generate `/AP` explicitly at write time for every annotation type**, not just rely on
  `pdfium-render`'s `objects_mut()` (which only exists for Ink/Stamp) or on Pdfium's undocumented
  lazy generation (confirmed real, but untested across Pdfium versions, and it never fires for
  FreeText until a save — see above). Likely path: use `pdfium-render`'s low-level raw FFI bindings
  (`FPDFAnnot_SetAP` or by constructing the Form XObject content stream directly and attaching it),
  since the high-level API has no public way to do this for Highlight/FreeText/Underline/
  StrikeOut/Squiggly/Square/Text/Popup. This also means `crates/annot`'s round-trip tests (required
  by `.claude/rules/pdf-engine.md`) must check `/AP` presence by reading the saved bytes directly
  (or via the raw bindings/handles, which need their own small wrapper) — `pdfium-render`'s public
  API cannot assert this itself (confirmed: `FPDFAnnot_GetAP` is reachable but every handle it
  needs is crate-private).
- **Use the ISO 32000-1 Table 179 `QuadPoints` order** (top-left, top-right, bottom-left,
  bottom-right) for every `QuadPoints`-based annotation (Highlight, Underline, StrikeOut,
  Squiggly) — not the order `pdfium-render`'s own doc comment recommends, which silently produces
  a degenerate, invisible appearance in Pdfium itself.
- **Write `/InkList` directly for Ink annotations**, not just an `/AP` content stream — via the raw
  `FPDFAnnot_AddInkStroke` binding (present at the FFI level, unwrapped at the high level), since a
  stroke that exists only as drawing operators inside `/AP` is not spec-conforming and may not be
  reshapeable by another editor.

None of these need a different crate or engine — `pdfium-render` plus a thin layer of raw-FFI
calls for the three gaps above covers Phase 2 fully.
