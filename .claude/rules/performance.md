---
paths:
  - "crates/engine/**/*.rs"
  - "crates/app/src/render/**/*.rs"
---
# Performance budgets
- Open a 500-page PDF: first page visible < 1 s.
- Scroll: 60 fps; never render more than visible pages plus one screen ahead.
- Memory: tile cache capped (default 512 MB), LRU eviction.
- Search: results stream in; the UI never freezes.
- Measure before optimising: add a `criterion` bench or a timed test, and record numbers in the commit message.
