---
paths:
  - "crates/**/*.rs"
---
# Rust style
- Edition 2021, stable toolchain. `cargo fmt` defaults; clippy must pass with `-D warnings`.
- Errors: `thiserror` for library crates, `anyhow` only in `crates/app`. No `unwrap()`/`expect()` outside tests and `main` setup.
- Public items get a one-line doc comment saying what, not how.
- Prefer plain functions and structs; add a trait only when there are two real implementations (e.g. OCR backends, LaTeX models).
- No `unsafe` outside `crates/ink/src/win/` and `crates/engine/src/ffi/`; every `unsafe` block gets a `// SAFETY:` comment.
- Keep modules under ~400 lines; split by responsibility, not by type.
