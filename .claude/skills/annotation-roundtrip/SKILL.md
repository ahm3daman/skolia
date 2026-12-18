---
name: annotation-roundtrip
description: Write, save, reopen and verify a PDF annotation type end to end. Use when adding or changing any annotation or ink feature.
paths: ["crates/annot/**", "crates/ink/**"]
---
For the annotation type being added:
1. Create it through the public API on a corpus copy in a temp dir.
2. Save with the atomic-save path; reopen with a fresh Pdfium instance.
3. Assert subtype, rect/QuadPoints, colour, opacity, flags, contents, author, modification date.
4. Render the page before and after; the annotation pixels must differ from the plain page.
5. Run the `pdf-compat-tester` subagent for an outside-reader check.
6. Add the test to `crates/annot/tests/roundtrip.rs`; one test per type.
Edge cases to include: rotated page, CropBox offset, multi-line selection, two annotations overlapping, 1000 annotations on one page.
