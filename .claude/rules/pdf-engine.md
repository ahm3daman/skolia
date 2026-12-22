---
paths:
  - "crates/engine/**/*.rs"
  - "crates/annot/**/*.rs"
---
# PDF engine and annotations
- All Pdfium access goes through `crates/engine`. Pdfium is not thread-safe: one owner thread, requests over a channel.
- Coordinates: store annotations in PDF user space (points, origin bottom-left); convert at the UI edge only. Handle page rotation and CropBox.
- Write only standard annotation types: Highlight (QuadPoints), Underline, StrikeOut, Text (sticky), FreeText, Ink, Square. An area highlight is a Highlight (ADR-0008).
- Saving: write to a temp file next to the original, flush, then atomic rename; keep one `.bak` until the next successful open.
- Every new annotation type gets a round-trip test in `crates/annot/tests/roundtrip.rs` (write, save, reopen, compare).
- Encrypted, broken or huge PDFs must fail gracefully with a message, never panic.
