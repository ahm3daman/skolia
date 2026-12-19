# Status

- Current phase: 0 — Spikes
- Next task: Phase 0 gate is met (both spikes have a written finding + go ADR). `/phase-review 0` is the owner's call to run; this session has not started Phase 1.
- Blocked on: nothing
- Last updated: 2026-12-19

## Recent log (newest first, one line each)
- 2026-12-19: S2 done — go, with caveats (ADR-0003). pdfium-render creates/saves/reopens Highlight+Ink+FreeText correctly on the vendored pdfium.dll (161.0.8206.0); confirmed in a second browser-based renderer too. crates/annot must generate /AP explicitly (high-level API only covers Ink/Stamp), use ISO QuadPoints order (not pdfium-render's own doc-comment order, which is wrong), and write /InkList via raw FFI.
- 2026-12-19: S1 done — go, with caveats (ADR-0002). Real hardware session: pressure full range, latency p50=3.3ms/p95=6.7ms (budget 16ms), mouse/trackpad fall back free. Tilt and barrel button not usable on this Huion HS64/driver; design around it (listen for the driver's own keyboard shortcuts instead of barrel detection).
- 2026-12-19: S1 spike code written and verified building (MSVC Build Tools 2022 installed; was missing entirely). egui exposes pen pressure only (as Event::Touch), no tilt/barrel/device-type; WM_POINTER fallback built for those.
- 2026-12-18: Kit created: CLAUDE.md, rules, skills, agents, hooks, phase files, feature map.
