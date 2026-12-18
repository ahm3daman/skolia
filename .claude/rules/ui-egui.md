---
paths:
  - "crates/app/**/*.rs"
  - "crates/theme/**/*.rs"
---
# UI (egui)
- The UI thread only lays out and paints. Rendering, search, OCR, inference, hashing and disk I/O go to workers; results come back through channels and `ctx.request_repaint()`.
- Never block on a mutex held by a worker inside `update()`.
- All colours, radii, shadows and fonts come from theme tokens in `crates/theme`; no hard-coded colours in widgets.
- Every user action is a named action in `crates/keymap` (id like `annot.highlight.definition`); buttons and menus call actions, never logic directly.
- Layouts (Paper Desk, Night Lab, Sketchbook, Focus) only arrange panes. They must not change behaviour.
- Match the mockups in the "PDF App Looks" design canvas; when unsure about spacing or hierarchy, ask the `ui-critic` agent.
