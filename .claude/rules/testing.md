---
paths:
  - "crates/**/tests/**"
  - "tests/**"
---
# Testing
- Test PDFs live in `tests/corpus/` with a `README.md` saying what each file is for. Never point tests at the user's own papers.
- Tests that write PDFs work in a temp dir (`tempfile`), never in the corpus.
- Prefer small, fast unit tests; slow ones (OCR, model inference, big PDFs) are `#[ignore]` and run with `cargo test -- --ignored` before a phase review.
- Visual checks: snapshot rendered pages to PNG and compare with a tolerance (`tests/snapshots/`).
