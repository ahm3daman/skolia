---
paths:
  - "crates/ink/**/*.rs"
---
# Ink and pen input
- Input comes from Windows pointer messages (pen type, pressure 0-1024, tilt, barrel button). Mouse and touch keep selection behaviour.
- Store raw samples (x, y, pressure, tilt, time) at full rate; smoothing is a render-time step and must not add visible lag.
- Brush = (kind, colour, width, opacity, pressure curve). Marker renders below text (multiply), pen above.
- Latency budget: < 16 ms from pointer event to pixels. Add a replay test using recorded pointer data in `crates/ink/tests/data/`.
